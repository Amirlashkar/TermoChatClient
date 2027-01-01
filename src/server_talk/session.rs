use crossbeam_channel::{bounded, Receiver};
use reqwest::{blocking::Client, Method, Url};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, Write},
    thread,
    time::Duration,
};

#[derive(Clone)]
pub struct Session {
    pub host: String,
    pub token: Option<String>,
    pub username: String,
    profile: Option<String>,
    is_env_file: bool,
    insecure: bool,
    pub(super) client: Client,
}

#[derive(Debug)]
pub struct Failure {
    pub message: String,
    pub expired: bool,
}
pub type Reply = Result<Value, Failure>;

impl Session {
    pub fn new() -> io::Result<Self> {
        dotenv::from_filename(".env").ok();
        let own = read_user_env();
        let from_env = env::var("TERMO_HOST")
            .ok()
            .or_else(|| env::var("HOST").ok().filter(|s| s.contains("://")));
        let from_file = own
            .get("TERMO_HOST")
            .or_else(|| own.get("HOST"))
            .cloned();
        let host = from_env
            .or(from_file)
            .unwrap_or_else(|| "http://127.0.0.1:8000".into());
        let host = host.trim().trim_end_matches('/').to_owned();
        let url = Url::parse(&host).map_err(io::Error::other)?;
        if !matches!(url.scheme(), "http" | "https")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(io::Error::other(
                "Set TERMO_HOST to an HTTP or HTTPS base URL",
            ));
        }
        // Refuse cleartext to anything that is not loopback. TLS has to be
        // terminated on the server (or a reverse proxy); a client URL alone
        // cannot make an insecure server secure.
        let loopback = match url.host_str() {
            Some(h) => {
                h.eq_ignore_ascii_case("localhost")
                    || h.trim_matches(|c| c == '[' || c == ']')
                        .parse::<std::net::IpAddr>()
                        .is_ok_and(|ip| ip.is_loopback())
            }
            None => false,
        };
        let insecure = url.scheme() == "http" && !loopback;
        if insecure { return Err(io::Error::other("Refusing plain HTTP to non-loopback host; use HTTPS")); }
        let profile = env::var("TERMO_PROFILE").ok().filter(|s| !s.is_empty());
        if profile.as_ref().is_some_and(|s| {
            s.len() > 40
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        }) {
            return Err(io::Error::other(
                "Use 1–40 letters, digits, - or _ in TERMO_PROFILE",
            ));
        }
        // Named profile keeps its own .termo-session-<name>.json; the default
        // store is the spec's user.env (KEY=value, mode 0600).
        let (session_file, is_env_file) = match &profile {
            Some(p) => (format!(".termo-session-{p}.json"), false),
            None => ("user.env".to_string(), true),
        };
        let mut token = None;
        let mut username = String::new();
        if is_env_file {
            if own.get("TERMO_HOST").or_else(|| own.get("HOST")).map(|h| h == &host).unwrap_or(false) {
                token = own.get("TERMO_TOKEN").filter(|s| !s.is_empty()).cloned();
                username = own.get("TERMO_USER").cloned().unwrap_or_default();
            }
        } else if let Ok(bytes) = fs::read(&session_file) {
            if let Ok(data) = serde_json::from_slice::<Value>(&bytes) {
                if data["host"] == host {
                    token = data["token"].as_str().map(String::from);
                    username = data["name"].as_str().unwrap_or_default().into();
                }
            }
        }
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(4))
            .timeout(Duration::from_secs(9))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(io::Error::other)?;
        Ok(Self {
            host,
            token,
            username,
            client,
            profile: Some(session_file),
            is_env_file,
            insecure,
        })
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.profile else {
            return Ok(());
        };
        if self.is_env_file {
            let mut map = read_user_env();
            map.remove("TERMO_HOST");
            map.insert("HOST".into(), self.host.clone());
            if let Some(token) = &self.token {
                map.insert("TERMO_TOKEN".into(), token.clone());
                map.insert("TERMO_USER".into(), self.username.clone());
            } else {
                map.remove("TERMO_TOKEN");
                map.remove("TERMO_USER");
            }
            return write_mode_0600(path, &render_user_env(&map));
        }
        let Some(token) = &self.token else {
            return match fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                other => other,
            };
        };
        let data = json!({"host":self.host,"name":self.username,"token":token});
        write_mode_0600(path, &data.to_string())
    }

    // Only the UI owns session state. The worker returns data, never UI mutations.
    pub fn request(&self, method: Method, path: &'static str, body: Value) -> Receiver<Reply> {
        let (tx, rx) = bounded(1);
        let session = self.clone();
        thread::spawn(move || {
            let _ = tx.send(session.perform(method, path, body));
        });
        rx
    }

    fn perform(&self, method: Method, path: &str, body: Value) -> Reply {
        let mut req = self
            .client
            .request(method, format!("{}{path}", self.host))
            .header("Content-Type", "application/json");
        if !path.starts_with("/auth/") {
            if let Some(t) = &self.token {
                req = req.bearer_auth(t);
            }
        }
        if !body.is_null() {
            req = req.json(&body);
        }
        let response = req.send().map_err(|e| Failure {
            message: if e.is_timeout() {
                "Server timed out".into()
            } else {
                format!(
                    "Cannot reach {}. Check the server and TERMO_HOST.",
                    self.host
                )
            },
            expired: false,
        })?;
        let status = response.status();
        let data = response.json::<Value>().map_err(|_| Failure {
            message: format!("Invalid response ({status})"),
            expired: status.as_u16() == 401,
        })?;
        if data["status"] == "ok" && self.insecure {
            return Err(Failure {
                message: "Refusing plain http:// to a non-loopback host; use https:// (TLS on the server) or set TERMO_ALLOW_INSECURE=1".into(),
                expired: false,
            });
        }
        if status.is_success() && data["status"] == "ok" {
            return Ok(data["data"].clone());
        }
        let message = data["error"]
            .as_str()
            .unwrap_or("Request failed")
            .to_owned();
        // The API also uses 401 for a wrong current password.
        let expired = message == "Log in first"
            || (status.as_u16() == 401 && message.to_lowercase().contains("token"));
        Err(Failure { message, expired })
    }
}

/// Reads KEY=value lines (user.env). Missing file is an empty map.
pub fn read_user_env() -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    let Ok(text) = fs::read_to_string("user.env") else {
        return map;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim();
            let v = v
                .strip_prefix('"')
                .and_then(|x| x.strip_suffix('"'))
                .unwrap_or(v);
            map.insert(k.trim().to_string(), v.to_string());
        }
    }
    map
}

fn render_user_env(map: &std::collections::BTreeMap<String, String>) -> String {
    let mut out = String::from("# TermoChat client settings (keep private, mode 0600)\n");
    for (k, v) in map {
        out.push_str(&format!("{k}={v}\n"));
    }
    out
}

fn write_mode_0600(path: &str, content: &str) -> io::Result<()> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let tmp = format!("{path}.{}.tmp", std::process::id());
    let mut file = opts.open(&tmp)?;
    let result = file
        .write_all(content.as_bytes())
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_env_roundtrip_stays_private() {
        let dir = std::env::temp_dir().join(format!("termo-env-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let cwd = std::env::current_dir().unwrap();
        std::env::set_current_dir(&dir).unwrap();
        let mut map = read_user_env();
        map.insert("TERMO_HOST".into(), "http://127.0.0.1:8000".into());
        map.insert("TERMO_TOKEN".into(), "abc".into());
        map.insert("TERMO_USER".into(), "alice".into());
        write_mode_0600("user.env", &render_user_env(&map)).unwrap();
        let back = read_user_env();
        std::env::set_current_dir(cwd).unwrap();
        assert_eq!(back.get("TERMO_TOKEN").map(String::as_str), Some("abc"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.join("user.env")).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
