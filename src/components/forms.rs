use super::states::{clean, Kind};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Default)]
pub struct Editor {
    pub text: String,
    // Always a UTF-8 byte boundary.
    pub cursor: usize,
}

impl Editor {
    pub fn insert(&mut self, text: &str, multiline: bool) {
        let s = if multiline {
            text.split('\n').map(clean).collect::<Vec<_>>().join("\n")
        } else {
            clean(text)
        };
        if s.len() + self.text.len() > 16384 {
            return;
        }
        self.text.insert_str(self.cursor, &s);
        self.cursor += s.len();
    }
    fn left(&self, word: bool) -> usize {
        let before = &self.text[..self.cursor];
        if word {
            before
                .trim_end()
                .char_indices()
                .rev()
                .find(|(_, c)| c.is_whitespace())
                .map_or(0, |(i, c)| i + c.len_utf8())
        } else {
            before
                .grapheme_indices(true)
                .next_back()
                .map_or(0, |(i, _)| i)
        }
    }
    fn right(&self, word: bool) -> usize {
        let rest = &self.text[self.cursor..];
        if word {
            let tail = rest.trim_start();
            self.text.len() - tail.len() + tail.find(char::is_whitespace).unwrap_or(tail.len())
        } else {
            self.cursor + rest.graphemes(true).next().map_or(0, str::len)
        }
    }
    fn vertical(&mut self, down: bool) {
        let before = &self.text[..self.cursor];
        let start = before.rfind('\n').map_or(0, |i| i + 1);
        let col = before[start..].graphemes(true).count();
        let other = if down {
            let Some(i) = self.text[self.cursor..].find('\n') else {
                return;
            };
            self.cursor + i + 1
        } else {
            if start == 0 {
                return;
            }
            self.text[..start - 1].rfind('\n').map_or(0, |i| i + 1)
        };
        self.cursor = other
            + self.text[other..]
                .split('\n')
                .next()
                .unwrap_or("")
                .graphemes(true)
                .take(col)
                .map(str::len)
                .sum::<usize>();
    }
    pub fn key(&mut self, key: KeyEvent, mode: crate::rtl::Mode) {
        if key.modifiers.is_empty() && matches!(key.code, KeyCode::Left | KeyCode::Right) {
            let start = self.text[..self.cursor]
                .rfind(char::from(10))
                .map_or(0, |i| i + 1);
            let line = self.text[start..]
                .split(char::from(10))
                .next()
                .unwrap_or_default();
            if let Some(v) = mode.visual(line) {
                self.cursor = start + v.step(self.cursor - start, key.code == KeyCode::Right);
                return;
            }
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let word = ctrl
            || key
                .modifiers
                .intersects(KeyModifiers::ALT | KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Left => self.cursor = self.left(word),
            KeyCode::Right => self.cursor = self.right(word),
            KeyCode::Up => self.vertical(false),
            KeyCode::Down => self.vertical(true),
            KeyCode::Home => {
                self.cursor = self.text[..self.cursor].rfind('\n').map_or(0, |i| i + 1)
            }
            KeyCode::End => {
                self.cursor += self.text[self.cursor..]
                    .find('\n')
                    .unwrap_or(self.text.len() - self.cursor)
            }
            KeyCode::Backspace | KeyCode::Char('w') if ctrl || key.code == KeyCode::Backspace => {
                let start = self.left(ctrl);
                self.text.replace_range(start..self.cursor, "");
                self.cursor = start;
            }
            KeyCode::Delete => self.text.replace_range(self.cursor..self.right(ctrl), ""),
            KeyCode::Char('u') if ctrl => *self = Self::default(),
            KeyCode::Char(c) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                self.insert(&c.to_string(), false)
            }
            _ => {}
        }
    }
}

pub struct Form {
    pub kind: Kind,
    pub title: &'static str,
    pub labels: &'static [&'static str],
    pub fields: Vec<Editor>,
    pub index: usize,
    pub public: bool,
    /// Extra boolean toggles (room options, create password switch)
    pub flags: Vec<bool>,
}

impl Form {
    pub fn new(kind: Kind) -> Self {
        use Kind::*;
        let (title, labels): (&str, &[&str]) = match kind {
            SignUp => (
                "Create account",
                &["Username", "Password", "Question", "Answer"],
            ),
            Login => ("Log in", &["Username", "Password"]),
            Create => (
                "New room",
                &["Room name", "Visibility", "History", "Members", "Password"],
            ),
            Rename => ("Rename room", &["New name"]),
            Username => ("Change username", &["New username"]),
            Password => ("Change password", &["Current", "New password"]),
            Join => ("Join by invite", &["Room ID"]),
            Find => ("Find a room", &["Name contains"]),
            Direct => ("Direct chat", &["User hash"]),
            Block => ("Block / unblock user", &["User hash"]),
            RoomPassword => ("Room password", &["Password"]),
            RoomOptions => (
                "Room options",
                &["History", "Members", "Room password", "Kick user hash"],
            ),
        };
        Self {
            kind,
            title,
            labels,
            fields: (0..labels.len()).map(|_| Editor::default()).collect(),
            index: 0,
            public: true,
            flags: vec![true, true, false],
        }
    }
    /// Index of the toggles for this form (Create: 1..=3, RoomOptions: 0..=1)
    pub fn toggle(&self) -> bool {
        matches!(self.kind, Kind::Create) && (1..=3).contains(&self.index)
            || (self.kind == Kind::RoomOptions && self.index < 2)
    }
    pub fn toggle_index(&self) -> usize {
        match self.kind {
            Kind::Create => self.index.saturating_sub(2),
            _ => self.index,
        }
    }
    pub fn hidden(&self, i: usize) -> bool {
        matches!(
            (self.kind, i),
            (Kind::Login, 1)
                | (Kind::SignUp, 1 | 3)
                | (Kind::Password, _)
                | (Kind::RoomPassword, _)
                | (Kind::Create, 4)
                | (Kind::RoomOptions, 2)
        )
    }
    pub fn value(&self, i: usize) -> &str {
        let text = &self.fields[i].text;
        if self.hidden(i) {
            text
        } else {
            text.trim()
        }
    }
}

pub fn password_score(p: &str) -> usize { [p.len() >= 8 && p.len() <= 72, p.chars().any(char::is_uppercase), p.chars().any(char::is_lowercase), p.chars().any(|c| c.is_numeric()), p.chars().any(|c| !c.is_alphanumeric() && !c.is_whitespace() && !c.is_control())].into_iter().filter(|x| *x).count() }
pub fn strong_password(p: &str) -> bool { password_score(p)==5 }
