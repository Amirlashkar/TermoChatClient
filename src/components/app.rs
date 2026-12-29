use super::{
    forms::{Editor, Form},
    logics,
    states::*,
};
use crate::{
    server_talk::{
        session::{Reply, Session},
        socket::{Event as Signal, Socket},
    },
    tui::core::draw_ui,
};
use crossbeam_channel::{Receiver, TryRecvError};
use crossterm::event::{self, Event, KeyEventKind};
use ratatui::{backend::Backend, Terminal};
use reqwest::Method;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Task {
    CheckName,
    Resume,
    Refresh,
    Submit(Kind),
    Delete,
    Logout,
}

pub struct App {
    pub exit: bool,
    pub session: Session,
    pub screen: Screen,
    pub welcome: usize,
    pub form: Form,
    pub rooms: Vec<Room>,
    pub selected: usize,
    pub active: Option<Room>,
    pub socket: Option<Socket>,
    pub typing: bool,
    pub draft: Editor,
    pub messages: VecDeque<Message>,
    pub scroll: usize,
    pub scroll_max: usize,
    pub status: String,
    pub error: bool,
    pub theme: usize,
    pub rtl: crate::rtl::Mode,
    pub transfer: Option<crate::server_talk::media::Job>,
    pub clock: Instant,
    pub pending: Option<(Task, Receiver<Reply>)>,
}

impl App {
    pub fn new() -> io::Result<Self> {
        let session = Session::new()?;
        let mut app = Self {
            exit: false,
            session,
            screen: Screen::Welcome,
            welcome: 0,
            form: Form::new(Kind::Login),
            rooms: vec![],
            selected: 0,
            active: None,
            socket: None,
            typing: false,
            draft: Editor::default(),
            messages: VecDeque::new(),
            scroll: 0,
            scroll_max: 0,
            status: String::new(),
            error: false,
            theme: 0,
            rtl: Default::default(),
            transfer: None,
            clock: Instant::now(),
            pending: None,
        };
        match crate::rtl::Mode::parse(
            &std::env::var("TERMO_RTL_MODE").unwrap_or_else(|_| "auto".into()),
        ) {
            Ok(mode) => app.rtl = mode,
            Err(e) => app.fail(e),
        }
        if app.session.token.is_some() {
            app.call(Task::Resume, Method::GET, "/users/ping", Value::Null);
        }
        Ok(app)
    }
    pub fn note(&mut self, s: impl AsRef<str>) {
        self.status = clean(s.as_ref());
        self.error = false;
    }
    pub fn fail(&mut self, s: impl AsRef<str>) {
        self.note(s);
        self.error = true;
    }
    pub fn open(&mut self, kind: Kind) {
        self.note("");
        self.screen = Screen::Form;
        self.form = Form::new(kind);
        if kind == Kind::Rename {
            if let Some(room) = self.rooms.get(self.selected) {
                self.form.fields[0].insert(&room.name, false);
            }
        }
    }
    pub fn back(&mut self) {
        self.form = Form::new(Kind::Login);
        self.screen = if self.session.token.is_some() {
            Screen::Main
        } else {
            Screen::Welcome
        };
        self.note("");
    }
    fn call(&mut self, task: Task, method: Method, path: &'static str, body: Value) {
        self.pending = Some((task, self.session.request(method, path, body)));
    }
    pub fn refresh(&mut self) {
        self.call(Task::Refresh, Method::GET, "/rooms/publist", Value::Null);
    }
    pub fn logout(&mut self) {
        self.call(Task::Logout, Method::GET, "/users/logout", Value::Null);
    }
    pub fn delete(&mut self) {
        if let Some(room) = self.rooms.get(self.selected) {
            self.call(
                Task::Delete,
                Method::DELETE,
                "/rooms/close",
                json!({"hash":room.hash}),
            );
        }
    }
    fn clear(&mut self) {
        self.leave();
        self.rooms.clear();
        self.selected = 0;
        self.session.token = None;
        self.session.username.clear();
        self.back();
    }
    pub fn submit(&mut self) {
        use Kind::*;
        let f = &self.form;
        for i in 0..f.fields.len() {
            if f.kind == Create && i == 1 {
                continue;
            }
            if f.value(i).trim().is_empty() {
                self.form.index = i;
                return self.fail("Fill in the highlighted field");
            }
        }
        let first = f.value(0);
        if matches!(f.kind, SignUp | Username | Create | Rename) && first.chars().count() > 255 {
            return self.fail("Names must be 255 characters or fewer");
        }
        if matches!(f.kind, SignUp | Username) && first.contains(": ") {
            return self.fail("Use a name without a colon followed by a space");
        }
        let (method, path, data) = match f.kind {
            SignUp => (
                Method::POST,
                "/auth/signup",
                json!({"show_name":first,"password":f.value(1),"related_question":f.value(2),"related_answer":f.value(3)}),
            ),
            Login => (
                Method::POST,
                "/auth/login",
                json!({"show_name":first,"password":f.value(1)}),
            ),
            Create => (
                Method::POST,
                "/rooms/build",
                json!({"name":first,"is_public_str":f.public.to_string()}),
            ),
            Rename => {
                let Some(room) = self.rooms.get(self.selected) else {
                    return self.fail("Select a room first");
                };
                (
                    Method::PUT,
                    "/rooms/rename",
                    json!({"hash":room.hash,"new_name":first}),
                )
            }
            Username => {
                if first == self.session.username {
                    return self.back();
                }
                // The original rename endpoint accepts an existing name.
                return self.call(
                    Task::CheckName,
                    Method::POST,
                    "/auth/uexist",
                    json!({"show_name":first}),
                );
            }
            Password => (
                Method::PUT,
                "/users/repass",
                json!({"current_pass":first,"new_pass":f.value(1)}),
            ),
            Find => {
                let query = first.to_lowercase();
                let Some(i) = self
                    .rooms
                    .iter()
                    .position(|r| r.name.to_lowercase().contains(&query))
                else {
                    return self.fail("No matching room");
                };
                self.selected = i;
                return self.back();
            }
            Join => {
                if !valid_id(first) {
                    return self.fail("Paste a 64-character hexadecimal room ID");
                }
                let hash = first.to_lowercase();
                if let Some(i) = self.rooms.iter().position(|r| r.hash == hash) {
                    self.selected = i;
                } else {
                    self.selected = self.rooms.len();
                    self.rooms.push(Room {
                        name: format!("Invite {}", &hash[..8]),
                        hash,
                        public: false,
                    });
                }
                self.back();
                return self.join();
            }
        };
        self.call(Task::Submit(f.kind), method, path, data);
    }

    fn finish(&mut self, task: Task, reply: Reply) {
        use Kind::*;
        let data = match reply {
            Err(e) => {
                if task == Task::CheckName && e.message == "No such user" {
                    return self.call(
                        Task::Submit(Username),
                        Method::PUT,
                        "/users/rename",
                        json!({"new_name":self.form.value(0)}),
                    );
                }
                if task == Task::Logout || e.expired || task == Task::Resume {
                    self.clear();
                    if (e.expired || task == Task::Logout) && self.session.save().is_err() {
                        return self.fail("Could not clear the local session file");
                    }
                }
                return self.fail(e.message);
            }
            Ok(d) => d,
        };
        match task {
            Task::CheckName => self.fail("Username is already taken"),
            Task::Resume => {
                self.back();
                self.refresh();
            }
            Task::Logout => {
                self.clear();
                self.note("Logged out");
            }
            Task::Refresh => {
                let Ok(mut rooms) = parse_rooms(&data) else {
                    return self.fail("Invalid room list");
                };
                let selected = self.rooms.get(self.selected).cloned();
                for room in &self.rooms {
                    if !room.public && !rooms.iter().any(|r| r.hash == room.hash) {
                        rooms.push(room.clone());
                    }
                }
                self.rooms = rooms;
                self.selected = selected
                    .and_then(|s| self.rooms.iter().position(|r| r.hash == s.hash))
                    .unwrap_or_default();
                if self.error || self.status.is_empty() {
                    self.note("Room list updated");
                }
            }
            Task::Delete => {
                let room = self.rooms.remove(self.selected);
                if self.active.as_ref().is_some_and(|r| r.hash == room.hash) {
                    self.leave();
                }
                self.selected = self.selected.min(self.rooms.len().saturating_sub(1));
                self.back();
                self.note(format!("Closed #{}", room.name));
            }
            Task::Submit(kind) => {
                let first = self.form.value(0).to_owned();
                match kind {
                    SignUp => {
                        self.open(Login);
                        self.form.fields[0].insert(&first, false);
                        self.form.index = 1;
                        self.note("Account created. Enter your password to log in.");
                    }
                    Login => {
                        let Some(token) = data["token"].as_str().filter(|s| !s.is_empty()) else {
                            return self.fail("Server returned no token");
                        };
                        self.session.token = Some(token.into());
                        self.session.username = first;
                        self.back();
                        self.refresh();
                    }
                    Create | Rename => {
                        let Some(hash) = data["hash"].as_str().filter(|s| valid_id(s)) else {
                            self.back();
                            self.refresh();
                            return self
                                .fail("Server did not return a room ID. Use the bundled server.");
                        };
                        let public = if kind == Rename {
                            let old = self.rooms.remove(self.selected);
                            if self.active.as_ref().is_some_and(|r| r.hash == old.hash) {
                                self.leave();
                            }
                            old.public
                        } else {
                            self.form.public
                        };
                        self.rooms.retain(|r| r.hash != hash);
                        self.selected = self.rooms.len();
                        self.rooms.push(Room {
                            name: first,
                            hash: hash.into(),
                            public,
                        });
                        self.back();
                        if !public {
                            self.screen = Screen::Invite;
                        }
                        self.note("Room ready · Enter to join");
                    }
                    Username => {
                        self.session.username = first;
                        self.back();
                        self.note("Username updated");
                    }
                    Password => {
                        self.back();
                        self.note("Password changed");
                    }
                    Find | Join => unreachable!(),
                }
            }
        }
        if matches!(task, Task::Logout | Task::Submit(Login | Username))
            && self.session.save().is_err()
        {
            self.fail("Could not update the local session file");
        }
    }

    pub fn join(&mut self) {
        let Some(room) = self.rooms.get(self.selected).cloned() else {
            return self.fail("Create a room with c or use j for an invite");
        };
        let Some(token) = self.session.token.clone() else {
            return;
        };
        if self.active.as_ref().map(|r| &r.hash) != Some(&room.hash) {
            self.leave();
            self.active = Some(room.clone());
        }
        if self.socket.is_none() {
            self.socket = Some(Socket::start(self.session.host.clone(), token, room.hash));
            self.note("Connecting…");
        }
        self.typing = true;
    }
    pub fn leave(&mut self) {
        self.transfer = None;
        self.socket = None;
        self.active = None;
        self.typing = false;
        self.messages.clear();
        self.scroll = 0;
        self.scroll_max = 0;
        self.draft = Editor::default();
        self.note("Left room");
    }
    pub fn send(&mut self) {
        if self.draft.text.trim().is_empty() {
            return;
        }
        if self.draft.text.starts_with('/') && !self.draft.text.starts_with("//") {
            return self.command();
        }
        let Some(socket) = self.socket.as_ref().filter(|s| s.ready) else {
            return self.fail("Wait for a live connection");
        };
        let raw = self
            .draft
            .text
            .strip_prefix('/')
            .unwrap_or(&self.draft.text);
        let text = format!("{}: {}", self.session.username, raw);
        if socket.outgoing.try_send(text).is_err() {
            return self.fail("Could not queue message. Try again.");
        }
        self.draft = Editor::default();
        self.scroll = 0;
    }
    pub(super) fn add_message(&mut self, text: &str, mine: bool) {
        let (name, body) = text.split_once(": ").unwrap_or(("Guest", text));
        let body = body.split('\n').map(clean).collect::<Vec<_>>().join("\n");
        let s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let time = format!("{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60);
        self.push_message(Message {
            attachment: None,
            author: clean(name),
            time,
            body,
            mine,
        });
    }

    pub(super) fn push_message(&mut self, m: Message) {
        if self.messages.len() >= 300 {
            self.messages.pop_front();
        }
        self.messages.push_back(m);
    }

    pub fn poll(&mut self) {
        self.poll_transfer();
        // Keep receiving while the user is in a dialog or editing a draft.
        for _ in 0..64 {
            let Some(ws) = &mut self.socket else {
                break;
            };
            match ws.events.try_recv() {
                Ok(Signal::Ready) => {
                    ws.ready = true;
                    self.note("Connected");
                }
                Ok(Signal::Sent(text)) => self.add_message(&text, true),
                Ok(Signal::Media(m)) => self.attachment(m, false),
                Ok(Signal::Incoming(text)) => self.add_message(&text, false),
                Ok(Signal::Closed(reason)) => {
                    self.transfer = None;
                    self.socket = None;
                    self.typing = false;
                    self.fail(format!("{reason} · Enter to retry"));
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.transfer = None;
                    self.socket = None;
                    self.typing = false;
                    self.fail("Disconnected · Enter to retry");
                }
            }
        }
        if let Some((task, rx)) = &self.pending {
            let task = *task;
            match rx.try_recv() {
                Ok(reply) => {
                    self.pending = None;
                    self.finish(task, reply);
                }
                Err(TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.fail("Request interrupted");
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit())
}
fn parse_rooms(data: &Value) -> Result<Vec<Room>, ()> {
    if data.get("names") == Some(&Value::Null) && data.get("hashes") == Some(&Value::Null) {
        return Ok(vec![]);
    }
    let names = data["names"].as_array().ok_or(())?;
    let hashes = data["hashes"].as_array().ok_or(())?;
    if names.len() != hashes.len() {
        return Err(());
    }
    names
        .iter()
        .zip(hashes)
        .map(|(name, hash)| {
            Ok(Room {
                name: clean(name.as_str().ok_or(())?),
                hash: hash.as_str().filter(|s| valid_id(s)).ok_or(())?.into(),
                public: true,
            })
        })
        .collect()
}

pub fn run_app<B: Backend>(terminal: &mut Terminal<B>, app: &mut App) -> io::Result<()> {
    let mut dirty = true;
    while !app.exit {
        // Idle rooms do not need to re-wrap the message history on every tick.
        if dirty
            || app.transfer.is_some()
            || app.pending.is_some()
            || app.screen == Screen::Welcome
            || app
                .socket
                .as_ref()
                .is_some_and(|s| !s.ready || !s.events.is_empty())
        {
            app.poll();
            terminal.draw(|frame| draw_ui(frame, app))?;
        }
        dirty = event::poll(Duration::from_millis(80))?;
        if dirty {
            match event::read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    logics::key_bindings(app, key)
                }
                Event::Paste(text) => logics::paste(app, &text),
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers};
    use ratatui::backend::TestBackend;

    fn key(app: &mut App, code: crossterm::event::KeyCode) {
        logics::key_bindings(app, KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn view(app: &mut App, w: u16, h: u16) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|frame| draw_ui(frame, app)).unwrap();
        term.backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect()
    }

    fn app() -> App {
        let mut a = App::new().unwrap();
        a.pending = None;
        a.clear();
        a
    }

    #[test]
    fn empty_and_malformed_room_lists() {
        assert_eq!(
            parse_rooms(&json!({"names":null,"hashes":null})).unwrap(),
            vec![]
        );
        assert!(parse_rooms(&json!({"names":["x"],"hashes":[]})).is_err());
        assert!(parse_rooms(&json!({"names":["x"],"hashes":["oops"]})).is_err());
        assert!(parse_rooms(&json!({})).is_err());
    }

    #[test]
    fn credentials_are_hidden_and_shortcuts_do_not_fire_in_fields() {
        let mut a = app();
        key(&mut a, Char('s'));
        key(&mut a, Char('q'));
        assert!(!a.exit);
        key(&mut a, Tab);
        logics::paste(&mut a, "secret123");
        key(&mut a, BackTab);
        assert_eq!(a.form.index, 0);
        key(&mut a, Up);
        logics::paste(&mut a, "privateanswer");
        for (w, h) in [(12, 5), (44, 16), (80, 24), (120, 30)] {
            let text = view(&mut a, w, h);
            assert!(!text.contains("secret123"));
            assert!(!text.contains("privateanswer"));
            if w >= 44 {
                assert!(text.contains("••••"));
            }
        }
        key(&mut a, Esc);
        assert!(a.screen == Screen::Welcome);
    }

    #[test]
    fn unicode_edits_and_incoming_text_preserve_draft() {
        let mut a = app();
        a.screen = Screen::Main;
        a.typing = true;
        logics::paste(&mut a, "東京\ne\u{301}🙂");
        key(&mut a, Backspace);
        key(&mut a, Backspace);
        assert_eq!(a.draft.text, "東京\n");
        key(&mut a, Up);
        key(&mut a, Right);
        a.add_message("Guest: c:\\path\nhello\u{1b}", false);
        assert_eq!(a.draft.cursor, "東".len());
        assert_eq!(a.messages[0].body, "c:\\path\nhello");
        key(&mut a, Char('界'));
        assert_eq!(a.draft.text, "東界京\n");
    }

    #[test]
    fn long_history_and_small_screens() {
        let mut a = app();
        a.session.token = Some("test".into());
        a.screen = Screen::Main;
        a.rooms.push(Room {
            name: "demo".into(),
            hash: "a".repeat(64),
            public: true,
        });
        a.active = Some(a.rooms[0].clone());
        a.typing = true;
        for i in 0..305 {
            a.add_message(&format!("a: line {i}"), false);
        }
        assert_eq!(a.messages.len(), 300);
        a.draft.insert(&"東京".repeat(120), true);
        assert!(view(&mut a, 44, 16).contains("line 304"));
        key(&mut a, PageUp);
        assert!(!view(&mut a, 44, 16).contains("line 304"));
        key(&mut a, Esc);
        key(&mut a, Char('d'));
        assert!(a.screen == Screen::Confirm);
        key(&mut a, Char('n'));
        assert_eq!(a.rooms.len(), 1);
        assert!(a.active.is_some());
        for screen in [Screen::Help, Screen::Invite, Screen::Main, Screen::Confirm] {
            a.screen = screen;
            view(&mut a, 44, 16);
        }
    }

    #[test]
    fn selection_survives_refresh_and_private_ids_stay_local() {
        let mut a = app();
        a.rooms.push(Room {
            name: "secret".into(),
            hash: "a".repeat(64),
            public: false,
        });
        a.finish(
            Task::Refresh,
            Ok(json!({"names":["public"],"hashes":["b".repeat(64)]})),
        );
        assert_eq!(a.selected, 1);
        assert_eq!(a.rooms[1].name, "secret");
        a.open(Kind::Join);
        logics::paste(&mut a, "invalid");
        a.submit();
        assert!(a.error && a.socket.is_none());
    }
}
