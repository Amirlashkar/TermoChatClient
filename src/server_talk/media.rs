use super::session::Session;
use crossbeam_channel::{bounded, Receiver};
use reqwest::blocking::{Body, RequestBuilder, Response};
use serde::Deserialize;
use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

const LIMIT: u64 = 32 * 1024 * 1024;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, Deserialize)]
pub struct Item {
    pub id: u64,
    pub name: String,
    pub author: String,
    pub mime: String,
    pub size: u64,
    pub created: String,
}
impl Item {
    pub fn from_event(bytes: &[u8]) -> Option<Self> {
        let m: Self = serde_json::from_slice(bytes).ok()?;
        (m.id > 0 && m.size <= LIMIT && extension(&m.mime).is_some()).then_some(m)
    }
}

pub enum Action {
    Send(PathBuf),
    Fetch(u64, bool),
    History(Option<u64>),
}
pub enum Done {
    Posted(Item),
    Saved(PathBuf, Option<std::result::Result<(), String>>),
    History(Vec<Item>),
}
pub struct Job {
    pub result: Receiver<std::result::Result<Done, String>>,
    progress: Arc<Progress>,
    label: &'static str,
}

#[derive(Default)]
struct Progress {
    count: AtomicU64,
    total: AtomicU64,
    stopped: AtomicBool,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.progress.stopped.store(true, Ordering::Relaxed);
    }
}
impl Job {
    pub fn begin(session: Session, room: String, action: Action) -> Self {
        let label = match action {
            Action::Send(_) => "Upload",
            Action::Fetch(..) => "Download",
            Action::History(_) => "Media history",
        };
        let progress = Arc::new(Progress::default());
        let state = progress.clone();
        let (tx, result) = bounded(1);
        thread::spawn(move || {
            let reply = transfer(session, room, action, state).map_err(|e| e.to_string());
            let _ = tx.send(reply);
        });
        Self {
            result,
            progress,
            label,
        }
    }
    pub fn status(&self) -> String {
        let total = self.progress.total.load(Ordering::Relaxed);
        if total == 0 {
            return format!("{}…", self.label);
        }
        let pct = (self.progress.count.load(Ordering::Relaxed) * 100 / total).min(100);
        format!(
            "{}  {}{}  {pct}%",
            self.label,
            "━".repeat(pct as usize / 5),
            "·".repeat(20 - pct as usize / 5)
        )
    }
}

struct Meter<R>(R, Arc<Progress>);
impl<R: Read> Read for Meter<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.1.stopped.load(Ordering::Relaxed) {
            return Err(io::Error::other("Transfer cancelled"));
        }
        let n = self.0.read(buf)?;
        self.1.count.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

fn request(req: RequestBuilder, token: &str, room: &str) -> Result<Response> {
    let res = req
        .bearer_auth(token)
        .header("X-Room-Hash", room)
        .timeout(Duration::from_secs(300))
        .send()
        .map_err(|e| e.without_url())?;
    if res.status().is_success() {
        return Ok(res);
    }
    let mut err = String::new();
    let status = res.status();
    res.take(300).read_to_string(&mut err)?;
    Err(format!("{} · {}", status.as_u16(), err.trim()).into())
}

pub fn path(input: &str) -> PathBuf {
    let raw = input
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| input.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(input);
    if let (Some(rest), Some(home)) = (raw.strip_prefix("~/"), env::var_os("HOME")) {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(raw)
}

fn transfer(session: Session, room: String, action: Action, p: Arc<Progress>) -> Result<Done> {
    let token = session.token.as_deref().ok_or("Log in again")?;
    let endpoint = format!("{}/media", session.host);
    let send = |req| request(req, token, &room);
    match action {
        Action::Send(file) => {
            let name = file
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("Invalid filename")?;
            if !fs::metadata(&file)?.is_file() {
                return Err("Choose a regular image or video file".into());
            }
            let input = File::open(&file)?;
            let len = input.metadata()?.len();
            if !(1..=LIMIT).contains(&len) {
                return Err("Select a nonempty file up to 32 MiB".into());
            }
            p.total.store(len, Ordering::Relaxed);
            let req = session
                .client
                .post(endpoint)
                .query(&[("name", name)])
                .body(Body::sized(Meter(input.take(len), p), len));
            let res = send(req)?;
            Ok(Done::Posted(serde_json::from_reader(res.take(8192))?))
        }
        Action::History(before) => {
            let mut req = session.client.get(endpoint);
            if let Some(id) = before {
                req = req.query(&[("before", id)]);
            }
            let res = send(req)?;
            Ok(Done::History(serde_json::from_reader(
                res.take(256 * 1024),
            )?))
        }
        Action::Fetch(id, open) => {
            let res = send(session.client.get(format!("{endpoint}/{id}")))?;
            let ext = res
                .headers()
                .get("Content-Type")
                .and_then(|v| v.to_str().ok())
                .and_then(extension)
                .ok_or("Unsupported media type")?;
            let len = res
                .content_length()
                .filter(|n| (1..=LIMIT).contains(n))
                .ok_or("Invalid attachment size")?;
            p.total.store(len, Ordering::Relaxed);
            let android = is_termux();
            let dir = download_dir(android)?;
            let saved = save(&dir, id, ext, len, Meter(res, p.clone()))?;
            // Both explicit fetch commands open media on Android. Never open
            // unsolicited WebSocket attachments or cancelled transfers.
            let viewer = if (open || android) && !p.stopped.load(Ordering::Relaxed) {
                Some(launch(&saved, android).map_err(|e| e.to_string()))
            } else {
                None
            };
            Ok(Done::Saved(saved, viewer))
        }
    }
}

fn extension(mime: &str) -> Option<&'static str> {
    Some(match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "video/mp4" => "mp4",
        "video/quicktime" => "mov",
        "video/webm" => "webm",
        _ => return None,
    })
}

// Remote filenames are display-only. Exclusive creation also rejects symlinks.
fn save(dir: &Path, id: u64, ext: &str, len: u64, mut reader: impl Read) -> Result<PathBuf> {
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    for i in 0..1000 {
        let suffix = if i == 0 {
            String::new()
        } else {
            format!("-{i}")
        };
        let dest = dir.join(format!("termo-{id}{suffix}.{ext}"));
        let mut file = match opts.open(&dest) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        };
        let result = io::copy(&mut reader.by_ref().take(len + 1), &mut file).and_then(|count| {
            if count == len {
                file.flush()
            } else {
                Err(io::Error::other("Incomplete download"))
            }
        });
        if let Err(e) = result {
            drop(file);
            let _ = fs::remove_file(&dest);
            return Err(e.into());
        }
        return Ok(dest);
    }
    Err("Too many duplicate downloads".into())
}

fn is_termux() -> bool {
    cfg!(target_os = "android")
        || env::var_os("TERMUX_VERSION").is_some()
        || env::var("PREFIX").is_ok_and(|s| s.contains("com.termux"))
}

fn download_dir(android: bool) -> Result<PathBuf> {
    let dir = if android {
        let home = env::var_os("HOME").ok_or("HOME is not set")?;
        let shared = PathBuf::from(home).join("storage/downloads");
        // Do not create a private directory that only looks like shared storage.
        if !fs::metadata(&shared).is_ok_and(|m| m.is_dir()) {
            return Err("Shared Downloads unavailable. Run termux-setup-storage first.".into());
        }
        shared.join("TermoChat")
    } else {
        env::var("TERMO_DOWNLOAD_DIR")
            .ok()
            .filter(|s| !s.is_empty())
            .map(|s| path(&s))
            .unwrap_or_else(|| path("~/TermoChatDownloads"))
    };
    fs::create_dir_all(&dir)?;
    Ok(dir.canonicalize()?)
}

fn mime_for_path(file: &Path) -> &'static str {
    match file.extension().and_then(|s| s.to_str()) {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("mp4") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("webm") => "video/webm",
        _ => "application/octet-stream",
    }
}

fn file_uri(file: &Path) -> String {
    let mut uri = String::from("file://");
    for b in file.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~') {
            uri.push(char::from(b));
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

fn launch(file: &Path, android: bool) -> io::Result<()> {
    if android {
        // Use the canonical shared-storage path, never Termux's private path.
        let uri = file_uri(file);
        let am = "am";
        let output = Command::new(am)
            .args(["start", "-a", "android.intent.action.VIEW", "-d"])
            .arg(uri)
            .args(["-t", mime_for_path(file)])
            .stdin(Stdio::null())
            .output()?;
        let details = format!(
            "{} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let lower = details.to_ascii_lowercase();
        if !output.status.success()
            || lower.contains("error:")
            || lower.contains("exception")
            || lower.contains("permission denial")
            || lower.contains("unable to resolve")
        {
        let message = details
            .lines()
            .map(str::trim)
            .find(|line| {
                line.contains("Exception")
                    || line.starts_with("Error")
                    || line.contains("Permission Denial")
            })
            .unwrap_or("Android could not open the media viewer");

        return Err(io::Error::other(message.chars().take(200).collect::<String>()));
        }
        return Ok(());
    }

    let viewer = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = Command::new(viewer)
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn android_uri_encodes_path_and_mime() {
        let file = Path::new("/sdcard/Download/TermoChat/photo #1.png");
        assert_eq!(
            file_uri(file),
            "file:///sdcard/Download/TermoChat/photo%20%231.png"
        );
        assert_eq!(mime_for_path(file), "image/png");
        assert_eq!(mime_for_path(Path::new("clip.mp4")), "video/mp4");
    }

    #[test]
    fn download_cannot_overwrite_and_cleans_failed_copy() {
        let dir = env::temp_dir().join(format!("termo-{}-test", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let a = save(&dir, 7, "png", 3, &b"abc"[..]).unwrap();
        let b = save(&dir, 7, "png", 3, &b"xyz"[..]).unwrap();
        assert_ne!(a, b);
        assert_eq!(fs::read(a).unwrap(), b"abc");
        assert!(save(&dir, 9, "png", 20, &b"abc"[..]).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }
}
