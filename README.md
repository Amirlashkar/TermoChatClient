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
| Rooms | c / e / d | Create, rename or delete. Deletion requires **y** to confirm |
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
