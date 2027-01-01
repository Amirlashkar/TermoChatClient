use crossbeam_channel::{bounded, Receiver, Sender, TryRecvError};
use reqwest::Url;
use std::{io::ErrorKind, net::TcpStream, thread, time::Duration};
use tungstenite::{
    client::IntoClientRequest, client_tls_with_config, protocol::WebSocketConfig, Message,
};

pub enum Event {
    Ready,
    Incoming(String),
    Media(super::media::Item),
    Sent(String),
    Closed(String),
}

pub struct Socket {
    pub events: Receiver<Event>,
    pub outgoing: Sender<String>,
    pub ready: bool,
}

impl Socket {
    pub fn start(host: String, token: String, hash: String, password: Option<String>) -> Self {
        let (tx, events) = bounded(128);
        let (outgoing, rx) = bounded(16);
        thread::spawn(move || {
            if let Err(e) = pump(host, token, hash, password, rx, &tx) {
                let _ = tx.send(Event::Closed(format!("Disconnected · {e}")));
            }
        });
        Self {
            events,
            outgoing,
            ready: false,
        }
    }
}

// Each connection owns both channel endpoints on its side. Dropping Socket
// disconnects the worker, including when a join is cancelled mid-handshake.
fn pump(
    host: String,
    token: String,
    hash: String,
    password: Option<String>,
    rx: Receiver<String>,
    tx: &Sender<Event>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut url = Url::parse(&format!("{host}/chat/manage"))?;
    url.set_scheme(if url.scheme() == "https" { "wss" } else { "ws" })
        .map_err(|_| "Invalid host")?;
    let mut request = url.as_str().into_client_request()?;
    request
        .headers_mut()
        .insert("Authorization", format!("Bearer {token}").parse()?);
    request.headers_mut().insert("X-Room-Hash", hash.parse()?);
    if let Some(pw) = password {
        request
            .headers_mut()
            .insert("X-Room-Password", pw.parse()?);
    }
    let stream = url
        .socket_addrs(|| None)?
        .iter()
        .find_map(|addr| TcpStream::connect_timeout(addr, Duration::from_secs(4)).ok())
        .ok_or("Cannot reach chat server")?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(4)))?;
    let control = stream.try_clone()?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(65536))
        .max_frame_size(Some(65536));
    let (mut socket, _) = match client_tls_with_config(request, stream, Some(config), None) {
        Ok(pair) => pair,
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(res))) => {
            return Err(match res.status().as_u16() {
                401 => "Session expired. Press r to refresh.",
                403 => "Room password required. Press Enter on the room to enter it.",
                400 => "Check the room ID or refresh with r.",
                _ => "Server refused the chat connection.",
            }
            .into());
        }
        Err(e) => return Err(e.into()),
    };
    control.set_read_timeout(Some(Duration::from_millis(40)))?;
    tx.send(Event::Ready)?;
    loop {
        match rx.try_recv() {
            Ok(text) => {
                socket.send(Message::Text(text.clone().into()))?;
                tx.send(Event::Sent(text))?;
            }
            Err(TryRecvError::Disconnected) => {
                let _ = socket.close(None);
                return Ok(());
            }
            Err(TryRecvError::Empty) => {}
        }
        match socket.read() {
            Ok(Message::Text(text)) => tx.send(Event::Incoming(text.to_string()))?,
            Ok(Message::Binary(data)) => {
                if let Some(m) = super::media::Item::from_event(&data) {
                    tx.send(Event::Media(m))?;
                }
            }
            Ok(Message::Close(_)) => {
                let _ = socket.flush();
                tx.send(Event::Closed("Room closed by server".into()))?;
                return Ok(());
            }
            Ok(Message::Ping(_)) => socket.flush()?,
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) => return Err(e.into()),
        }
    }
}
