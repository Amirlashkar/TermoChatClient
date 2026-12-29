use crate::components::{
    app::App,
    forms::Editor,
    states::{Kind, Screen},
};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style, Stylize},
    text::{Line, Span},
    widgets::{Block, BorderType, List, ListItem, ListState, Paragraph, Wrap},
    Frame,
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

const BASE: Color = Color::Rgb(13, 17, 30);
const PANEL: Color = Color::Rgb(21, 27, 45);
const LINE: Color = Color::Rgb(60, 77, 105);
const DIM: Color = Color::Rgb(153, 170, 196);
const TEXT: Color = Color::Rgb(232, 239, 250);
const WARN: Color = Color::Rgb(255, 136, 135);
#[derive(Clone, Copy)]
struct Theme {
    key: Color,
    alt: Color,
    name: &'static str,
}
const THEMES: [Theme; 3] = [
    Theme {
        key: Color::Rgb(87, 235, 203),
        alt: Color::Rgb(192, 163, 255),
        name: "Aurora",
    },
    Theme {
        key: Color::Rgb(255, 183, 99),
        alt: Color::Rgb(255, 140, 183),
        name: "Sorbet",
    },
    Theme {
        key: Color::Rgb(153, 246, 117),
        alt: Color::Rgb(129, 206, 255),
        name: "Arcade",
    },
];

fn center(area: Rect, w: u16, h: u16) -> Rect {
    let (w, h) = (w.min(area.width), h.min(area.height));
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}
fn row(area: Rect, y: u16) -> Rect {
    Rect::new(area.x, area.y + y, area.width, 1)
}
fn inset(a: Rect, n: u16) -> Rect {
    Rect::new(a.x + n, a.y, a.width.saturating_sub(2 * n), a.height)
}
fn panel(title: String, color: Color) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .bg(PANEL)
        .border_style(color)
        .title(
            Line::from(format!(" {title} "))
                .fg(if color == LINE { DIM } else { color })
                .bold(),
        )
}
fn middle(f: &mut Frame, a: Rect, y: u16, s: &str, c: Color) {
    f.render_widget(Line::from(s).fg(c).centered(), row(a, y));
}
fn badge(text: &str, c: Color) -> Span<'_> {
    Span::styled(text, Style::new().bg(c).fg(BASE).bold())
}

pub fn draw_ui(f: &mut Frame, app: &mut App) {
    let area = f.area();
    let t = THEMES[app.theme];
    let tick = app.clock.elapsed().as_millis() as usize / 180;
    f.render_widget(Block::new().bg(BASE).fg(TEXT), area);
    if area.width < 44 || area.height < 16 {
        f.render_widget(
            Paragraph::new("TermoChat · Resize to 44×16 or larger\nCtrl+C to quit")
                .fg(t.key)
                .wrap(Wrap { trim: false }),
            area,
        );
        return;
    }
    let [top, body, status, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(area);
    f.render_widget(Block::new().bg(PANEL), top);
    let mut brand = vec![badge(" ◈ TERMO ", t.key), badge(" CHAT ", t.alt)];
    if top.width >= 65 && !app.session.username.is_empty() {
        brand.push(format!("  @{}", app.rtl.text(&app.session.username)).fg(TEXT));
    }
    f.render_widget(
        Line::from(brand),
        Rect::new(top.x, top.y, top.width - 25, 1),
    );
    let state = match &app.socket {
        Some(s) if s.ready => "● LIVE",
        Some(_) => ["◐ LINK", "◓ LINK", "◑ LINK", "◒ LINK"][tick % 4],
        None if app.active.is_some() => "○ OFFLINE",
        None if app.session.token.is_some() => "◆ LOBBY",
        None => "◌ HELLO",
    };
    f.render_widget(
        Line::from(vec![
            format!("{}  ", t.name).fg(t.alt),
            format!("{state}  ").fg(t.key).bold(),
        ])
        .right_aligned(),
        top,
    );
    let hints = match app.screen {
        Screen::Welcome => {
            welcome(f, body, app, t, tick);
            "↑↓ Choose   Enter Open   F2 Theme   q Quit"
        }
        Screen::Form => {
            form(f, body, app, t);
            if app.form.toggle() {
                "Space Toggle   Enter Create   Esc Cancel"
            } else {
                "Tab Next   Enter Continue   Esc Cancel"
            }
        }
        Screen::Main => {
            main_screen(f, body, app, t);
            match (app.typing, area.width >= 70) {
                (true, true) => "Enter Send   Ctrl+N New line   /send File   /help   Esc Rooms",
                (true, false) => "Enter Send  /help  /send File  Esc Rooms",
                (false, true) => {
                    "↑↓ Select    Enter Join    c Create    j Invite    ? Help    q Quit"
                }
                (false, false) => "↑↓ Move  Enter Join  c New  ? Help  q Quit",
            }
        }
        Screen::Help => {
            help(f, body, t);
            "Esc Back    F2 Switch theme"
        }
        Screen::Confirm => {
            let a = center(body, 54, 7);
            f.render_widget(panel("Delete room?".into(), WARN), a);
            middle(
                f,
                inset(a, 2),
                2,
                &app.rtl.text(&app.rooms[app.selected].name),
                TEXT,
            );
            middle(f, a, 4, "Everyone in this room will disconnect.", DIM);
            "y Delete    n / Esc Cancel"
        }
        Screen::Invite => {
            let a = center(body, 74, 10);
            f.render_widget(panel("Room invite".into(), t.key), a);
            let room = &app.rooms[app.selected];
            middle(f, inset(a, 2), 1, &app.rtl.text(&room.name), t.alt);
            middle(f, a, 3, "Join with j and this room ID", DIM);
            let id = inset(a, 2);
            for (i, chunk) in room.hash.as_bytes().chunks(id.width as usize).enumerate() {
                middle(
                    f,
                    id,
                    4 + i as u16,
                    std::str::from_utf8(chunk).unwrap_or_default(),
                    TEXT,
                );
            }
            middle(f, a, 7, "Save the ID before leaving the app.", DIM);
            "Esc / Enter Back"
        }
    };
    if app.pending.is_some() {
        let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        middle(
            f,
            status,
            0,
            &format!("{}  Contacting server", spinner[tick % 10]),
            t.alt,
        );
    } else if let Some(job) = &app.transfer {
        middle(f, status, 0, &job.status(), t.alt);
    } else if app.status.is_empty() && app.screen == Screen::Welcome {
        middle(f, status, 0, &app.session.host, DIM);
    } else {
        middle(
            f,
            inset(status, 1),
            0,
            &app.rtl.text(&app.status),
            if app.error { WARN } else { t.key },
        );
    }
    f.render_widget(Block::new().bg(PANEL), keys);
    middle(f, keys, 0, hints, TEXT);
}

fn welcome(f: &mut Frame, body: Rect, app: &App, t: Theme, tick: usize) {
    let a = center(body, 62, 17);
    let offset = (a.height - 13) / 2;
    let logo = [
        "▀▀█▀▀ █▀▀▀ █▀▀█ █▀▄▀█ █▀▀█",
        "  █   █▀▀  █▀█▀ █ ▀ █ █  █",
        "  ▀   ▀▀▀▀ ▀  ▀ ▀   ▀ ▀▀▀▀",
    ];
    for (i, s) in logo.iter().enumerate() {
        middle(
            f,
            a,
            offset + i as u16,
            s,
            if i == 2 { t.alt } else { t.key },
        );
    }
    let stars = if (tick / 6) % 2 == 0 {
        "✦    C H A T    ·"
    } else {
        "·    C H A T    ✦"
    };
    middle(f, a, offset + 3, stars, t.alt);
    let box_area = center(Rect::new(a.x, a.y + offset + 5, a.width, 8), 40, 8);
    f.render_widget(panel("Welcome".into(), LINE), box_area);
    let eyes = if tick % 22 == 0 {
        "[ – ‿ – ]"
    } else {
        "[ • ‿ • ]"
    };
    middle(f, box_area, 1, eyes, t.alt);
    for (i, title) in ["L    Log in", "S    Create account"].iter().enumerate() {
        let line = inset(row(box_area, 3 + 2 * i as u16), 3);
        if app.welcome == i {
            f.render_widget(
                Paragraph::new(format!("  ▸  {title}"))
                    .bg(t.key)
                    .fg(BASE)
                    .bold(),
                line,
            );
        } else {
            f.render_widget(Line::from(format!("     {title}")).fg(DIM), line);
        }
    }
}

fn form(f: &mut Frame, body: Rect, app: &App, t: Theme) {
    let form = &app.form;
    let n = form.fields.len() as u16;
    let a = center(body, 60, 5 + 2 * n);
    f.render_widget(panel(form.title.into(), t.key), a);
    for (i, (field, label)) in form.fields.iter().zip(form.labels).enumerate() {
        let selected = i == form.index;
        let r = inset(row(a, 2 + i as u16 * 2), 2);
        let [label_area, value] =
            Layout::horizontal([Constraint::Length(16), Constraint::Min(0)]).areas(r);
        f.render_widget(
            Line::from(format!("{} {label}", if selected { "›" } else { " " })).fg(if selected {
                t.key
            } else {
                DIM
            }),
            label_area,
        );
        f.render_widget(Block::new().bg(if selected { LINE } else { BASE }), value);
        let input = inset(value, 1);
        if form.kind == Kind::Create && i == 1 {
            let mode = if form.public {
                "● Public"
            } else {
                "◆ Unlisted"
            };
            f.render_widget(Line::from(mode).fg(t.key).bold(), input);
        } else {
            editor(f, input, field, form.hidden(i), selected, app.rtl);
        }
    }
    let hint = match form.kind {
        Kind::SignUp => "Use a demo password and made-up answer.",
        Kind::Join => "Paste all 64 characters of the ID.",
        Kind::Create => "Unlisted rooms require the ID.",
        Kind::Rename => "Renaming changes the invite ID.",
        _ => "Enter on the last field to submit.",
    };
    middle(f, a, a.height - 2, hint, t.alt);
}

// Scroll the field by display cells, keeping whole grapheme clusters visible.
fn editor(f: &mut Frame, a: Rect, e: &Editor, hidden: bool, focused: bool, mode: crate::rtl::Mode) {
    let before = e.text[..e.cursor].rsplit('\n').next().unwrap_or("");
    let after = e.text[e.cursor..].split('\n').next().unwrap_or("");
    if !hidden {
        if let Some(v) = mode.visual(&format!("{before}{after}")) {
            let (line, x) = v.viewport(before.len(), a.width as usize);
            f.render_widget(Line::from(line).fg(TEXT), a);
            if focused {
                f.set_cursor_position((a.x + x as u16, a.y));
            }
            return;
        }
    }
    let mut col = 0;
    let mut start = before.len();
    for (i, g) in before.grapheme_indices(true).rev() {
        let w = if hidden { 1 } else { g.width() };
        if col + w >= a.width as usize {
            break;
        }
        start = i;
        col += w;
    }
    let text = if hidden {
        "•".repeat(before[start..].graphemes(true).count() + after.graphemes(true).count())
    } else {
        format!("{}{after}", &before[start..])
    };
    f.render_widget(Line::from(text).fg(TEXT), a);
    if focused {
        f.set_cursor_position((a.x + col as u16, a.y));
    }
}

fn help(f: &mut Frame, body: Rect, t: Theme) {
    let lines = [
        ("↑ ↓  Enter", "Select and join"),
        ("c  e  d", "Create / rename / delete"),
        ("i  j", "Show ID / join by ID"),
        ("/  r", "Find / refresh rooms"),
        ("Tab", "Switch rooms and draft"),
        ("Esc", "Rooms, then leave"),
        ("PgUp PgDn", "Scroll messages"),
        ("Ctrl+N", "Insert a new line"),
        ("Ctrl+W / U", "Erase word / clear"),
        ("u  p", "Username / password"),
        ("o  q", "Log out / quit"),
    ];
    let a = center(body, 52, 15);
    f.render_widget(panel("Keyboard".into(), t.alt), a);
    for (i, (key, text)) in lines.iter().enumerate() {
        let line = Line::from(vec![format!("{key:14}").fg(t.key).bold(), (*text).fg(TEXT)]);
        f.render_widget(line, inset(row(a, (a.height - 11) / 2 + i as u16), 2));
    }
}

fn main_screen(f: &mut Frame, body: Rect, app: &mut App, t: Theme) {
    let compact = body.width < 68;
    let (sidebar, right) = if compact {
        if app.typing {
            (None, body)
        } else {
            (Some(body), Rect::default())
        }
    } else {
        let [left, right] = Layout::horizontal([
            Constraint::Length((body.width / 4).clamp(22, 34)),
            Constraint::Min(0),
        ])
        .areas(body);
        (Some(left), right)
    };
    if let Some(left) = sidebar {
        let box_ = panel(
            format!("Rooms · {}", app.rooms.len()),
            if app.typing { LINE } else { t.key },
        );
        let inside = box_.inner(left);
        f.render_widget(box_, left);
        let [list, hints] =
            Layout::vertical([Constraint::Min(2), Constraint::Length(5)]).areas(inside);
        if app.rooms.is_empty() {
            middle(f, list, 1, "No rooms yet", DIM);
        } else {
            let items = app.rooms.iter().map(|r| {
                let live = app
                    .active
                    .as_ref()
                    .is_some_and(|active| active.hash == r.hash)
                    && app.socket.as_ref().is_some_and(|s| s.ready);
                let mark = if live {
                    "●"
                } else if r.public {
                    "#"
                } else {
                    "◆"
                };
                ListItem::new(format!(" {mark} {}", app.rtl.text(&r.name)))
            });
            let style = if app.typing {
                Style::new().bg(LINE).fg(TEXT)
            } else {
                Style::new().bg(t.key).fg(BASE).bold()
            };
            let mut state = ListState::default().with_selected(Some(app.selected));
            f.render_stateful_widget(List::new(items).highlight_style(style), list, &mut state);
        }
        let hints = inset(hints, 1);
        for (i, (k, txt)) in [
            ("c", "Create room"),
            ("j", "Join by ID"),
            ("r", "Refresh"),
            ("?", "All shortcuts"),
        ]
        .iter()
        .enumerate()
        {
            let line = Line::from(vec![format!(" {k}  ").fg(t.alt).bold(), (*txt).fg(DIM)]);
            f.render_widget(line, row(hints, i as u16));
        }
    }
    if right.is_empty() {
        return;
    }
    let lines = app.draft.text.split('\n').collect::<Vec<_>>();
    let [log, draft] = Layout::vertical([
        Constraint::Min(4),
        Constraint::Length(2 + lines.len().min(4) as u16),
    ])
    .areas(right);
    let title = app.active.as_ref().map_or_else(
        || "Lobby".into(),
        |r| format!("# {}", app.rtl.text(&r.name)),
    );
    let block = panel(title, if app.active.is_some() { t.alt } else { LINE });
    let inner = inset(block.inner(log), 1);
    f.render_widget(block, log);
    if app.messages.is_empty() {
        let y = inner.height / 2;
        middle(f, inner, y.saturating_sub(2), "·  ✦  ·", t.alt);
        if app.active.is_none() {
            middle(f, inner, y, "Pick a room to start chatting", TEXT);
            middle(f, inner, y + 1, "or press c to make one.", DIM);
        } else {
            middle(f, inner, y, "No messages yet", TEXT);
            middle(f, inner, y + 1, "Send the first hello.", DIM);
        }
    } else {
        let mut rows = vec![];
        for msg in &app.messages {
            let c = if msg.mine { t.key } else { t.alt };
            rows.push(Line::from(vec![
                format!("{}  ", msg.time).fg(DIM),
                app.rtl.text(&msg.author).fg(c).bold(),
                if msg.mine {
                    "  you".fg(DIM)
                } else {
                    Span::raw("")
                },
            ]));
            if let Some(item) = &msg.attachment {
                let kind = if item.mime.starts_with("video/") {
                    " VIDEO "
                } else {
                    " IMAGE "
                };
                let size = if item.size >= 1048576 {
                    format!("{:.1} MiB", item.size as f64 / 1048576.0)
                } else {
                    format!("{} KiB", item.size.div_ceil(1024))
                };
                let date = item.created.get(..10).unwrap_or("");
                rows.push(Line::from(vec![
                    badge(kind, c),
                    format!(" #{}  {size}  {date}", item.id).fg(TEXT),
                ]));
                let filename = crate::components::states::clean(&item.name);
                for part in wrap(&filename, inner.width as usize - 2) {
                    rows.push(Line::from(vec!["│ ".fg(c), app.rtl.text(part).fg(TEXT)]));
                }
                rows.push(
                    Line::from(format!("  /open {}   /download {}", item.id, item.id)).fg(t.key),
                );
                rows.push(Line::default());
                continue;
            }
            for line in msg.body.split('\n') {
                for part in wrap(line, inner.width as usize - 2) {
                    if let Some(v) = app.rtl.visual(part) {
                        let space = if v.rtl {
                            (inner.width as usize - 2).saturating_sub(v.text.width())
                        } else {
                            0
                        };
                        rows.push(Line::from(vec![
                            "│ ".fg(c),
                            " ".repeat(space).into(),
                            v.text.fg(TEXT),
                        ]));
                    } else {
                        rows.push(Line::from(vec!["│ ".fg(c), part.fg(TEXT)]));
                    }
                }
            }
            rows.push(Line::default());
        }
        rows.pop();
        app.scroll_max = rows.len().saturating_sub(inner.height as usize);
        app.scroll = app.scroll.min(app.scroll_max);
        let start = app.scroll_max - app.scroll;
        let view = rows
            .into_iter()
            .skip(start)
            .take(inner.height as usize)
            .collect::<Vec<_>>();
        f.render_widget(Paragraph::new(view), inner);
        if app.scroll > 0 {
            f.render_widget(
                Line::from(badge(" ↓ PgDn for newer ", t.alt)).right_aligned(),
                row(log, log.height - 1),
            );
        }
    }
    let editing = app.typing && app.screen == Screen::Main;
    let title = if app.typing {
        "Write"
    } else if app.socket.is_some() {
        "Tab to write"
    } else {
        "Message"
    };
    let block = panel(title.into(), if app.typing { t.key } else { LINE });
    let inner = inset(block.inner(draft), 1);
    f.render_widget(block, draft);
    let current = app.draft.text[..app.draft.cursor].matches('\n').count();
    let start = (current + 1).saturating_sub(inner.height as usize);
    for (i, text) in lines
        .iter()
        .enumerate()
        .skip(start)
        .take(inner.height as usize)
    {
        let r = row(inner, (i - start) as u16);
        if i == current {
            if app.draft.text.is_empty() {
                let hint = if app.active.is_none() {
                    "Join a room first"
                } else {
                    "Say hello…  /help for commands"
                };
                f.render_widget(Line::from(hint).fg(DIM), r);
            }
            editor(f, r, &app.draft, false, editing, app.rtl);
        } else {
            f.render_widget(Line::from(app.rtl.text(text)).fg(DIM), r);
        }
    }
}

// Prefer breaking at spaces so letters in Persian words are shaped together.
fn wrap(s: &str, width: usize) -> Vec<&str> {
    let mut parts = vec![];
    let (mut start, mut cells) = (0, 0);
    let mut boundary = None;
    for (i, g) in s.grapheme_indices(true) {
        let size = g.width();
        if cells + size > width && i > start {
            let (split, used) = boundary.take().unwrap_or((i, cells));
            parts.push(&s[start..split]);
            start = split;
            cells -= used;
            if cells + size > width && i > start {
                parts.push(&s[start..i]);
                start = i;
                cells = 0;
            }
        }
        cells += size;
        if g.chars().all(char::is_whitespace) {
            boundary = Some((i + g.len(), cells));
        }
    }
    parts.push(&s[start..]);
    parts
}

#[cfg(test)]
mod tests {
    #[test]
    fn wraps_at_grapheme_boundaries() {
        assert_eq!(
            super::wrap("ab東京e\u{301}", 3),
            vec!["ab", "東", "京e\u{301}"]
        );
        assert_eq!(super::wrap("", 4), vec![""]);
        assert_eq!(super::wrap("سلام دنیا", 7), vec!["سلام ", "دنیا"]);
    }
}
