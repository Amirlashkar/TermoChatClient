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
        let host = env::var("TERMO_HOST")
            .ok()
            .or_else(|| env::var("HOST").ok().filter(|s| s.contains("://")))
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
        let profile = profile.map(|p| format!(".termo-session-{p}.json"));
        let mut token = None;
        let mut username = String::new();
        if let Some(path) = &profile {
            if let Ok(bytes) = fs::read(path) {
                if let Ok(data) = serde_json::from_slice::<Value>(&bytes) {
                    if data["host"] == host {
                        token = data["token"].as_str().map(String::from);
                        username = data["name"].as_str().unwrap_or_default().into();
                    }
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
            profile,
        })
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.profile else {
            return Ok(());
        };
        let Some(token) = &self.token else {
            return match fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                other => other,
            };
        };
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let tmp = format!("{path}.{}.tmp", std::process::id());
        let mut file = opts.open(&tmp)?;
        let data = json!({"host":self.host,"name":self.username,"token":token});
        let result = file
            .write_all(data.to_string().as_bytes())
            .and_then(|_| fs::rename(&tmp, path));
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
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
            expired: false,
        })?;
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
