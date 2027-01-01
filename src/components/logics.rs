use super::{
    app::App,
    states::{Kind, Screen},
};
use crossterm::event::{KeyCode::*, KeyEvent, KeyModifiers};

pub fn paste(app: &mut App, text: &str) {
    if app.pending.is_some() {
        return;
    }
    match app.screen {
        Screen::Main if app.typing => app.draft.insert(text, true),
        Screen::Form if !app.form.toggle() => app.form.fields[app.form.index].insert(text, false),
        _ => {}
    }
}

pub fn key_bindings(app: &mut App, key: KeyEvent) {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    if ctrl && key.code == Char('c') {
        app.exit = true;
        return;
    }
    if key.code == F(2) {
        app.theme = (app.theme + 1) % 3;
        return;
    }
    if app.pending.is_some() {
        return;
    }
    match app.screen {
        Screen::Welcome => match key.code {
            Up | Down | Tab | BackTab => app.welcome = 1 - app.welcome,
            Enter => app.open(if app.welcome == 0 {
                Kind::Login
            } else {
                Kind::SignUp
            }),
            Char('l') => app.open(Kind::Login),
            Char('s') => app.open(Kind::SignUp),
            Esc | Char('q') => app.exit = true,
            _ => {}
        },
        Screen::Confirm => match key.code {
            Char('y') | Char('Y') => app.delete(),
            Esc | Char('n') | Char('N') => app.back(),
            _ => {}
        },
        Screen::Invite | Screen::Help => match key.code {
            Esc | Enter | Char('?') => app.back(),
            _ => {}
        },
        Screen::Form => {
            let count = app.form.fields.len();
            match key.code {
                Esc => app.back(),
                Tab | Down => app.form.index = (app.form.index + 1) % count,
                BackTab | Up => app.form.index = (app.form.index + count - 1) % count,
                Enter if app.form.index + 1 < count => app.form.index += 1,
                Enter => app.submit(),
                Char(' ') | Right | Left if app.form.toggle() => {
                    if app.form.kind == Kind::Create && app.form.index == 1 {
                        app.form.public = !app.form.public;
                    } else {
                        let i = app.form.toggle_index();
                        if i < app.form.flags.len() {
                            app.form.flags[i] = !app.form.flags[i];
                        }
                    }
                }
                _ if !app.form.toggle() => {
                    let mode = if app.form.hidden(app.form.index) {
                        Default::default()
                    } else {
                        app.rtl
                    };
                    app.form.fields[app.form.index].key(key, mode)
                }
                _ => {}
            }
        }
        Screen::Main => {
            let count = app.rooms.len();
            match key.code {
                PageUp => app.scroll = (app.scroll + 5).min(app.scroll_max),
                PageDown => app.scroll = app.scroll.saturating_sub(5),
                Esc | Tab | BackTab if app.typing => app.typing = false,
                Enter if app.typing && key.modifiers.contains(KeyModifiers::ALT) => {
                    app.draft.insert("\n", true)
                }
                Char('n') if app.typing && ctrl => app.draft.insert("\n", true),
                Enter if app.typing => app.send(),
                _ if app.typing => app.draft.key(key, app.rtl),
                Tab | BackTab if app.socket.is_some() => app.typing = true,
                Esc if app.active.is_some() => app.leave(),
                Up if count > 0 => app.selected = (app.selected + count - 1) % count,
                Down if count > 0 => app.selected = (app.selected + 1) % count,
                Home => app.selected = 0,
                End => app.selected = count.saturating_sub(1),
                Enter => app.join(),
                Char('q') => app.exit = true,
                Char('r') => {
                    app.note("");
                    app.refresh();
                }
                Char('c') => app.open(Kind::Create),
                Char('e') if count > 0 => app.open(Kind::Rename),
                Char('d') if count > 0 => app.screen = Screen::Confirm,
                Char('i') if count > 0 => app.screen = Screen::Invite,
                Char('j') => app.open(Kind::Join),
                Char('/') => app.open(Kind::Find),
                Char('u') => app.open(Kind::Username),
                Char('p') => app.open(Kind::Password),
                Char('o') => app.logout(),
                Char('g') if count > 0 => app.open(Kind::RoomOptions),
                Char('f') => app.open(Kind::Direct),
                Char('m') => app.open(Kind::Direct),
                Char('b') => {
                    app.open(Kind::Block);
                    if !app.blocks.is_empty() {
                        app.note(format!("Blocked: {} · enter a hash to toggle", app.blocks.join(" ")));
                    }
                }
                Char('?') | F(1) => app.screen = Screen::Help,
                _ => {}
            }
        }
    }
}
