use super::{
    app::App,
    forms::Editor,
    states::{clean, Message},
};
use crate::server_talk::media::{self, Action, Done, Item, Job};
use crossbeam_channel::TryRecvError;

fn id(s: &str) -> Option<u64> {
    s.trim_start_matches('#').parse().ok().filter(|&n| n > 0)
}

impl App {
    pub(super) fn command(&mut self) {
        let command = self.draft.text.trim().to_owned();
        if command.contains('\n') {
            return self.fail("Use a single line for commands");
        }
        let (verb, arg) = command
            .split_once(char::is_whitespace)
            .map_or((command.as_str(), ""), |(key, value)| (key, value.trim()));
        match verb {
            "/rtl" => {
                if !arg.is_empty() {
                    match crate::rtl::Mode::parse(arg) {
                        Ok(mode) => self.rtl = mode,
                        Err(err) => return self.fail(err),
                    }
                }
                self.note(format!("RTL · {}", self.rtl.label()));
            }
            "/help" => {
                self.add_message("TermoChat: /send PATH   /media [ID]\n/download ID   /open ID   /cancel\n/rtl auto | software | native\n// sends a literal slash",false);
            }
            "/cancel" => {
                self.transfer = None;
                self.note("Local transfer cancelled");
            }
            _ => {
                if self.transfer.is_some() {
                    return self.fail("Transfer in progress · /cancel to stop");
                }
                if !self.socket.as_ref().is_some_and(|s| s.ready) {
                    return self.fail("Join a live room first");
                }
                let Some(room) = &self.active else {
                    return;
                };
                let action = match verb {
                    "/send" if !arg.is_empty() => Action::Send(media::path(arg)),
                    "/send" => return self.fail("Use /send PATH"),
                    "/open" | "/download" => {
                        let Some(n) = id(arg) else {
                            return self.fail("Enter an attachment ID from /media");
                        };
                        Action::Fetch(n, verb == "/open")
                    }
                    "/media" if arg.is_empty() => Action::History(None),
                    "/media" => {
                        let Some(n) = id(arg) else {
                            return self.fail("Use /media or /media ID");
                        };
                        Action::History(Some(n))
                    }
                    _ => return self.fail("Unknown command · /help or // for text"),
                };
                let hash = room.hash.clone();
                self.note("");
                self.transfer = Some(Job::begin(self.session.clone(), hash, action));
            }
        }
        self.draft = Editor::default();
        self.scroll = 0;
    }

    pub(super) fn attachment(&mut self, item: Item, mine: bool) {
        let time = item.created.get(11..16).unwrap_or("--:--").to_owned();
        self.push_message(Message {
            time: clean(&time),
            author: clean(&item.author),
            mine,
            body: String::new(),
            attachment: Some(item),
        });
    }

    pub(super) fn poll_transfer(&mut self) {
        let Some(job) = &self.transfer else {
            return;
        };
        let result = match job.result.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Transfer interrupted".into()),
        };
        self.transfer = None;
        match result {
            Err(e) => self.fail(e),
            Ok(Done::Posted(m)) => {
                self.note(format!("Sent #{} · /media for history", m.id));
                self.attachment(m, true);
            }
            Ok(Done::Saved(path, viewer)) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.add_message(
                    &format!("TermoChat: Saved {name}\n{}", path.display()),
                    false,
                );
                match viewer {
                    Some(Err(error)) => {
                        self.add_message(
                            &format!("TermoChat: Viewer failed: {error}"),
                            false,
                        );
                        self.fail(format!("Saved {name} · viewer failed"));
                    }
                    Some(Ok(())) => self.note(format!("Saved {name} · viewer requested")),
                    None => self.note(format!("Saved {name}")),
                }
            }
            Ok(Done::History(items)) => {
                let n = items.len();
                if n == 20 {
                    self.note(format!("Older files · /media {}", items[n - 1].id));
                } else {
                    self.note(format!("{n} file(s) in this page"));
                }
                for m in items.into_iter().rev() {
                    self.attachment(m, false);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ids() {
        assert_eq!(super::id("#41"), Some(41));
        assert_eq!(super::id("../2"), None);
        assert_eq!(super::id("0"), None);
    }
}
