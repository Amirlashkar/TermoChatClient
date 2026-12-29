"""Optional end-to-end test against a disposable localhost database.

Run after cargo build --locked. Leaves two demo accounts on the local server.
"""
import os
from pathlib import Path
import re
import secrets
import time

import pexpect
import pyte


ROOT = Path(__file__).resolve().parents[1]
BINARY = ROOT / "target/debug/TermoChatClient"


class Client:
    def __init__(self, profile="", downloads=""):
        self.screen = pyte.Screen(90, 25)
        self.stream = pyte.Stream(self.screen)
        self.proc = pexpect.spawn(
            str(BINARY), cwd=str(ROOT), encoding="utf-8", dimensions=(25, 90),
            env={**os.environ, "TERM": "xterm-256color", "TERMO_PROFILE": profile, "TERMO_DOWNLOAD_DIR": downloads,
                 "TERMO_HOST": "http://127.0.0.1:8000", "NO_PROXY": "127.0.0.1"},
        )

    def send(self, keys):
        self.proc.send(keys)

    def wait(self, text):
        deadline = time.monotonic() + 12
        while time.monotonic() < deadline:
            try:
                self.stream.feed(self.proc.read_nonblocking(65536, 0.2))
            except pexpect.TIMEOUT:
                continue
            view = "\n".join(self.screen.display)
            if text in view:
                return view
        raise AssertionError(f"Timed out waiting for {text!r}")

    def signup(self, name, password):
        self.wait("Create account")
        self.send(f"s{name}\t{password}\tquestion\tanswer\r")
        assert password not in self.wait("Account created")
        self.send(password + "\r")
        self.wait("Room list updated")

    def quit(self):
        self.send("\x03")
        self.proc.expect(pexpect.EOF)
        self.proc.close()
        assert self.proc.exitstatus == 0


def main():
    tag = secrets.token_hex(5)
    room = "orbit" + tag
    a = Client("test" + tag)
    b = Client()
    try:
        a.signup("Nova" + tag, "one" + tag)
        b.signup("Echo" + tag, "two" + tag)
        a.send(f"c{room}\r\r")
        a.wait("Room ready")
        b.send("r")
        b.wait(room)
        for client in (a, b):
            client.send(f"/{room}\r\r")
            client.wait("LIVE")

        a.send("draft")
        b.send("hello world\r")
        a.wait("hello world")
        a.send(" continued\x0enext line\r")
        assert "draft continued" in b.wait("next line")

        a.send("\td")
        a.wait("Delete room?")
        a.send("n")
        a.wait("Tab to write")
        a.send(f"e\x15night{tag}\r")
        a.wait("Room ready")
        b.wait("OFFLINE")
        a.send("dy")
        a.wait("Closed #")

        a.send(f"chidden{tag}\t \r")
        invite = re.search("[a-f0-9]{64}", a.wait("Save the ID"))[0]
        a.send("\r\r")
        a.wait("LIVE")
        b.send(f"j\x1b[200~{invite}\x1b[201~\r")
        b.wait("LIVE")
        a.send("private ping\r")
        b.wait("private ping")
        a.send("\tdy")
        a.wait("Closed #hidden")
        b.wait("OFFLINE")

        a.send(f"uEcho{tag}\r")
        a.wait("Username is already taken")
        a.send(f"\x15Pixel{tag}\r")
        a.wait("Username updated")
        a.send(f"pone{tag}\tchanged{tag}\r")
        a.wait("Password changed")
        a.quit()
        a = Client("test" + tag)
        a.wait("Room list updated")
        a.send("o")
        a.wait("Logged out")
        a.send(f"lPixel{tag}\tchanged{tag}\r")
        a.wait("Room list updated")
        for client in (a, b):
            client.send("o")
            client.wait("Logged out")
            client.quit()
        print("Two-client terminal test passed")
    finally:
        for client in (a, b):
            client.proc.close(force=True)


if __name__ == "__main__":
    main()
