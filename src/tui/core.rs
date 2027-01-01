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

const BASE: Color = Color::Rgb(14, 8, 6);
const PANEL: Color = Color::Rgb(28, 16, 12);
const LINE: Color = Color::Rgb(120, 62, 30);
const DIM: Color = Color::Rgb(190, 140, 110);
const TEXT: Color = Color::Rgb(255, 232, 196);
const WARN: Color = Color::Rgb(255, 70, 60);
#[derive(Clone, Copy)]
struct Theme {
    key: Color,
    alt: Color,
    name: &'static str,
}
// Fire and heat: TermoChat is "termo" from temperature
const THEMES: [Theme; 3] = [
    Theme {
        key: Color::Rgb(255, 120, 20),
        alt: Color::Rgb(255, 200, 40),
        name: "Ember",
    },
    Theme {
        key: Color::Rgb(255, 60, 30),
        alt: Color::Rgb(255, 150, 30),
        name: "Flame",
    },
    Theme {
        key: Color::Rgb(255, 200, 40),
        alt: Color::Rgb(255, 90, 20),
        name: "Heat",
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
            if matches!(app.form.kind, Kind::Login) {
                draw_fire(f, body, tick / 4, t);
            }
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
            middle(
                f,
                a,
                3,
                if room.direct {
                    "Direct chat · Enter to open"
                } else {
                    "Join with j and this room ID"
                },
                DIM,
            );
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
    let fire = fire_grid(tick / 4);
    for (i, rowv) in fire.iter().enumerate() {
        let spans: Vec<Span> = rowv
            .iter()
            .map(|(ch, heat)| Span::styled(ch.to_string(), Style::new().fg(fire_color(*heat)).bold()))
            .collect();
        f.render_widget(
            Line::from(spans).centered(),
            row(a, offset.saturating_sub(5) + i as u16),
        );
    }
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
        } else if (form.kind == Kind::RoomOptions && i < 2)
            || (form.kind == Kind::Create && (2..=3).contains(&i))
        {
            let idx = form.toggle_index();
            let on = form.flags.get(idx).copied().unwrap_or(false);
            let mode = if on { "● On" } else { "○ Off" };
            f.render_widget(Line::from(mode).fg(t.key).bold(), input);
        } else {
            editor(f, input, field, form.hidden(i), selected, app.rtl);
        }
    }
    let hint = match form.kind {
        Kind::SignUp | Kind::Password => match crate::components::forms::password_score(form.value(1)) { 5 => "Strength: high · requirements met", 3..=4 => "Strength: medium · add missing character types", _ => "Strength: low · 8–72 bytes, upper/lower/digit/symbol" },
        Kind::Join => "Paste all 64 characters of the ID.",

        Kind::Rename => "Renaming preserves the invite ID.",
        Kind::RoomOptions => "Space toggles · password '-' clears · last field kicks a hash.",
        Kind::Create => "Space toggles history / members · password optional.",
        Kind::RoomPassword => "Password is checked by the server.",
        Kind::Direct => "Ask for the other user's hash first.",
        Kind::Block => "Hash already blocked = unblock. Blocks both directions.",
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
        ("m / f  b", "Direct chat by user hash / block"),
        ("g", "Room options (owner)"),
        ("o  q", "Log out / quit"),
    ];
    let a = center(body, 52, 17);
    f.render_widget(panel("Keyboard".into(), t.alt), a);
    for (i, (key, text)) in lines.iter().enumerate() {
        let line = Line::from(vec![format!("{key:14}").fg(t.key).bold(), (*text).fg(TEXT)]);
        f.render_widget(line, inset(row(a, (a.height - 13) / 2 + i as u16), 2));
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
                } else if r.direct {
                    "@"
                } else if r.public {
                    "#"
                } else {
                    "◆"
                };
                let unread = if r.unread > 0 {
                    format!(" ({})", r.unread)
                } else {
                    String::new()
                };
                ListItem::new(format!(" {mark} {}{unread}", app.rtl.text(&r.name)))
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

// Pixel fire: 7 rows x 13 columns, heat 0..=3 per cell
const FIRE_W: usize = 13;
const FIRE_H: usize = 7;

fn fire_levels(tick: usize) -> [[u8; FIRE_W]; FIRE_H] {
    // Base silhouette; each frame jitters the tips for a live burn
    const BASE: [[u8; FIRE_W]; FIRE_H] = [
        [0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0],
        [0, 0, 0, 1, 2, 1, 0, 1, 2, 1, 0, 0, 0],
        [0, 0, 1, 2, 3, 2, 1, 2, 3, 2, 1, 0, 0],
        [0, 1, 2, 3, 3, 3, 2, 3, 3, 3, 2, 1, 0],
        [0, 1, 2, 3, 3, 3, 3, 3, 3, 3, 2, 1, 0],
        [0, 0, 1, 2, 3, 3, 3, 3, 3, 2, 1, 0, 0],
        [0, 0, 0, 1, 2, 2, 2, 2, 2, 1, 0, 0, 0],
    ];
    let mut out = BASE;
    let phase = tick % 8;
    // Flicker the top tips and the side edges
    let tips = [
        (0usize, 4usize),
        (0, 8),
        (1, 3),
        (1, 5),
        (1, 7),
        (1, 9),
        (2, 2),
        (2, 10),
    ];
    for (i, (r, c)) in tips.iter().enumerate() {
        let bump = ((phase + i) % 3) as u8;
        let v = BASE[*r][*c];
        out[*r][*c] = if v == 0 {
            if bump == 1 { 1 } else { 0 }
        } else {
            v.saturating_sub(1).max(1)
        };
        if bump == 2 && out[*r][*c] == 0 {
            out[*r][*c] = 0;
        }
    }
    // Embers rising along the edges in later frames
    if phase % 2 == 0 {
        let c = 2 + (tick / 2) % 9;
        out[0][c] = 1;
    }
    if phase % 3 == 0 {
        let c = 3 + (tick / 3) % 7;
        if out[0][c] == 0 {
            out[0][c] = 2;
        }
    }
    out
}

fn fire_grid(tick: usize) -> [[(char, u8); FIRE_W]; FIRE_H] {
    let levels = fire_levels(tick);
    let mut grid = [[(' ', 0u8); FIRE_W]; FIRE_H];
    for (r, row) in grid.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            let lv = levels[r][c];
            let ch = match lv {
                0 => ' ',
                1 => '░',
                2 => '▒',
                _ => '█',
            };
            *cell = (ch, lv);
        }
    }
    grid
}

fn fire_color(heat: u8) -> Color {
    match heat {
        0 => LINE,
        1 => Color::Rgb(190, 40, 20),
        2 => Color::Rgb(255, 110, 20),
        _ => Color::Rgb(255, 215, 60),
    }
}

fn draw_fire(f: &mut Frame, body: Rect, tick: usize, _t: Theme) {
    let grid = fire_grid(tick);
    let w = 44u16.min(body.width);
    let x = body.x + body.width.saturating_sub(FIRE_W as u16) / 2;
    let y = body.y;
    for (r, rowv) in grid.iter().enumerate() {
        let spans: Vec<Span> = rowv
            .iter()
            .map(|(ch, heat)| Span::styled(ch.to_string(), Style::new().fg(fire_color(*heat)).bold()))
            .collect();
        let rect = Rect::new(x, y + r as u16, FIRE_W as u16, 1);
        if rect.bottom() <= body.bottom() && w > 0 {
            f.render_widget(Line::from(spans), rect);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn welcome_has_fire_and_fire_colors() {
        let mut app = crate::components::app::App::new().unwrap();
        app.pending = None;
        let mut term = Terminal::new(TestBackend::new(90, 24)).unwrap();
        term.draw(|f| draw_ui(f, &mut app)).unwrap();
        let buf = term.backend().buffer();
        let text: String = buf.content.iter().map(|c| c.symbol()).collect();
        assert!(text.contains('█') || text.contains('▒'), "no fire cells drawn: {text}");
        let heats: Vec<Color> = buf.content.iter().map(|c| c.fg).collect();
        assert!(heats.contains(&Color::Rgb(255, 215, 60)));
        assert!(heats.contains(&Color::Rgb(255, 110, 20)));
    }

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
