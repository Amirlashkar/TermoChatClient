# TermoChat client

A Rust terminal chat client built with Ratatui and Crossterm. Browse public rooms, join unlisted rooms by ID, and chat over WebSockets. Press **F2** to switch between Aurora, Sorbet and Arcade.

## Run

Install Rust with Cargo. Rust 1.88 was used for testing. Linux builds with native TLS also need a compiler, pkg-config and OpenSSL development headers. On Debian or Ubuntu these are available through `build-essential pkg-config libssl-dev`.

Start the [Go server](../TermoChat/README.md) in a separate terminal. From the directory containing both projects, run

```bash
cd TermoChatClient
cargo run --locked
```

No client configuration is required for `http://127.0.0.1:8000`. Use a UTF-8 terminal with at least 44 columns and 16 rows. At 68 columns or more, the room list and chat appear side by side. At smaller sizes, use **Tab** to switch between them.

## Termux on Android

Keep the source in your Termux home directory. Install the Rust toolchain, build dependencies and FriBidi. Run `termux-setup-storage` once and grant access to Android shared storage before sending or downloading attachments.

```bash
pkg install rust clang make pkg-config openssl fribidi termux-tools
termux-setup-storage
cd ~/TermoChatClient
export TERMO_HOST="http://100.85.42.17:8000"
cargo run --locked
```

Replace the example address with your Mac's Tailscale IP. Use the complete URL including scheme and port. The client chooses WS or WSS from the scheme. Use a trusted network. The server's default HTTP listener also accepts connections outside Tailscale if the firewall permits them.

### Persian and Arabic

The default `TERMO_RTL_MODE=auto` chooses software rendering for Termux and native rendering on macOS. Software mode loads the FriBidi shared library in the client process. It shapes and orders the displayed text, including drafts, usernames and room names. Messages and edits stay in logical Unicode order. The client wraps message text before applying the visual transformation to each line. Arrow keys move between visual positions, while Backspace removes the preceding logical grapheme. Mixed-direction boundaries and ligatures may share a cursor cell.

Inside a live room, type `/rtl` to see the active mode. Use `/rtl software`, `/rtl native` or `/rtl auto` to switch for the current run. If Termux reports that FriBidi is unavailable, install `fribidi` and restart the client. On Mac, use `brew install fribidi` only if you want to try software mode. To make a choice persistent, put `TERMO_RTL_MODE=software` or `TERMO_RTL_MODE=native` in the client's own `.env`.

### Send photos and videos

Update the server first, join a room and wait for **LIVE**. Type commands in the message field and press Enter. Paths can include spaces. The client expands a leading `~/`. On Termux, grant storage access before using `~/storage`.

| Command | Action |
| --- | --- |
| `/send ~/storage/downloads/photo.jpg` | Upload an Android image |
| `/send ~/Movies/Short clip.mp4` | Upload a video from a Mac |
| `/media` | Show up to 20 recent attachments, including ones sent while you were away |
| `/media 42` | Show files older than ID 42 |
| `/download 42` | Save a copy locally; on Android, also request the viewer |
| `/open 42` | Download a new copy and ask the device viewer to open it |
| `/cancel` | Stop the local transfer. A completed server upload remains available. |
| `/help` | Show commands |
| `//example` | Send a literal message starting with a slash |

Attachment cards show the server ID, name, size, date and commands. The status bar shows progress while you continue typing. One transfer can run at a time. Leaving a room stops the local transfer. Only open media from people you trust.

The supported formats are JPEG, PNG, GIF, WebP, MP4, QuickTime MOV and WebM. Limits are **32 MiB per file** and **256 MiB per room**. All connected participants can browse previous uploads. Files remain on the server after a room rename and are removed when the room is deleted.

On Android/Termux, both `/download ID` and `/open ID` save a new copy to `~/storage/downloads/TermoChat/` (File Manager → Internal Storage → Download → TermoChat) and request the media viewer through `/system/bin/am start` with an encoded file URI and the appropriate MIME type. No `termux-open` is used. Grant storage access with `termux-setup-storage` first. The Android destination is always shared Downloads, even if `TERMO_DOWNLOAD_DIR` is set. The client prints the actual saved path in chat and preserves the file if the viewer fails. Android may still refuse the viewer intent; open the saved copy from File Manager in that case.

On macOS and Linux, downloads go to `~/TermoChatDownloads` by default (override with `TERMO_DOWNLOAD_DIR`). Only `/open` requests the desktop viewer, using `open` on macOS and `xdg-open` on Linux. On every platform, saved names use the ID and detected type, with a suffix for duplicates. Incoming files never open automatically.

## First conversation

1. Press **s** to create an account. Use a throwaway password and a made-up question and answer. Press **Enter** to move through fields and submit. Enter your password again on the login screen.
2. Press **c**, type a room name, and press **Enter**. Keep Public selected and press **Enter** again. Press **Enter** on the selected room to join.
3. Start another client in a new terminal with the same command. Sign up as a different user **with a different password**. The server rejects duplicate signup passwords.
4. Press **r** to refresh, select the room, and press **Enter**. When both clients show **LIVE**, send a message. The server only forwards messages to users connected at send time.

## Controls

| Where | Keys | Action |
| --- | --- | --- |
| Welcome | ↑ / ↓, Enter | Choose an action. **l** opens login and **s** opens signup |
| Forms | Tab / Shift+Tab, ↑ / ↓ | Move between fields |
| Forms | Enter / Esc | Advance or submit on the last field / cancel |
| New room | Space or ← / → | Toggle Public and Unlisted on the visibility field |
| Rooms | ↑ / ↓, Home / End | Select a room or jump to the first or last |
| Rooms | Enter | Join or retry the selected room |
| Rooms | c / e / d | Create, rename or delete. Deletion removes stored attachments and requires **y** to confirm |
| Rooms | i / j | Show the selected room ID / join by ID |
| Rooms | / or r | Find by name or refresh |
| Rooms | u / p / o | Change username, change password or log out |
| Rooms | ? or F1 | Show keyboard help |
| Chat | Enter / Ctrl+N | Send / insert a new line |
| Chat | PgUp / PgDn | Scroll older or newer messages |
| Chat | Tab / Esc | Return to the room list and keep the draft. Press Tab to resume |
| Rooms | Esc | Leave the active room and clear its local messages and draft |
| Editing | ← / →, Home / End | Move within the draft or field |
| Editing | Ctrl+W / Ctrl+U | Delete the previous word / clear the field |
| Anywhere | F2 / Ctrl+C | Switch theme / quit |
| Welcome or rooms | q | Quit without logging out |

Messages show the local client's receipt or send time in UTC. The client keeps up to 300 messages for the active room. Switching to another room clears this history. A local message appears after the socket writes it. There are no recipient delivery receipts.

### Unlisted rooms

Select Unlisted with **Space** during creation. Save the **64-character room ID** from the invite screen. Press **Enter** to dismiss the invite, then **Enter** to join. Another logged-in user can press **j**, paste the ID and press **Enter**. You can reopen an invite with **i**. A terminal at least 68 columns wide shows the full ID on one line.

The public list never includes unlisted rooms. Their shortcuts last for the current client session. Keep the ID if you want to rejoin later. Renaming generates a different ID and disconnects everyone. Share the updated ID. Anyone with an account and the ID can join, so avoid sensitive conversations.

## Configuration and sessions

Copy `.env.example` to `.env` in this folder if you want to change the defaults. The legacy `HOST` setting also works when it contains a URL and `TERMO_HOST` is unset. HTTP uses WS. HTTPS uses WSS and requires an appropriate TLS endpoint.

The default client keeps its token in memory. To remember a login between runs, choose a profile. For example, in a Unix shell run

```bash
TERMO_PROFILE=desk cargo run --locked
```

Use the same profile to resume. Each named profile writes a plaintext token and username to a local `.termo-session-*.json` file, restricted to the owner on Unix. Keep this file private. Use separate profile names for simultaneous accounts. The client checks the token with the server on startup. Press **o** in the room list to log out and remove the saved token. Old `TOKEN` and `SHOW_NAME` entries are no longer read or rewritten. Log in once after upgrading.

## Troubleshooting

- If the server is unreachable, check `TERMO_HOST` and make sure the Go process is running. Start the server from its own directory.
- If a room goes offline, press **r** to refresh and **Enter** to reconnect. If the owner renamed an unlisted room, ask for the new ID. If the session expired, log in again.
- If you see a room ID error after creation, use the bundled server. The earlier API did not return this field.
- If a terminal closes unexpectedly in raw mode, run `reset` in that terminal.

## Checks

```bash
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

The optional Unix integration test runs two real terminal clients against a running server at `127.0.0.1:8000`. Use a disposable development database. The test creates two accounts that remain after the run. It exercises public and unlisted chat, room rename and deletion, input masking, draft editing, profile resume and account changes.

```bash
cargo build --locked
python3 -m venv .venv
.venv/bin/python -m pip install pexpect pyte
.venv/bin/python tests/two_clients.py
```


To test the media workflow, install FFmpeg and the FriBidi shared library on the test machine. After the steps above, run `.venv/bin/python tests/media_clients.py`. It uses generated test media, compares downloaded bytes, verifies Persian rendering and checks room history after rename. A stand-in Android activity manager records the file URI and MIME arguments for both commands, checks shared storage and simulates a viewer error without opening a GUI. This test simulates Termux detection on a Unix terminal.
