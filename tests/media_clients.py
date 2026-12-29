"""Run against the local development server. Requires FFmpeg and FriBidi."""
import os
import re
import secrets
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from two_clients import Client

def paste(client, text):
    client.send(f"\x1b[200~{text}\x1b[201~\r")


def main():
    tag = secrets.token_hex(4)
    room = "testmedia" + tag
    with TemporaryDirectory() as work:
        root = Path(work)
        photo = root / "test photo.png"
        movie = root / "clip.mp4"
        for path, opts in (
            (photo, ["-frames:v", "1", "-threads", "1"]),
            (movie, ["-t", "2", "-c:v", "mpeg4", "-q:v", "3"]),
        ):
            subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                            "testsrc2=size=480x320:rate=30", *opts, str(path)], check=True)
        assert movie.stat().st_size > 256 * 1024
        # Simulate Android shared storage and its activity manager on Unix.
        shared = root / "storage" / "downloads" / "TermoChat"
        shared.parent.mkdir(parents=True)
        opener = root / "am"
        opener.write_text(
            '#!/bin/sh\n'
            'printf "%s\\n" "$@" >> "$HOME/viewer-args"\n'
            'if [ -f "$HOME/viewer-fail" ]; then echo "Error: no viewer"; fi\n'
        )
        opener.chmod(0o700)
        os.environ["PATH"] = work + os.pathsep + os.environ["PATH"]
        os.environ["HOME"] = work
        os.environ["TERMUX_VERSION"] = "test"
        os.environ["TERMO_RTL_MODE"] = "auto"
        # Android must use shared Downloads even with a desktop override.
        a, b = Client(downloads=str(root / "ignored")), Client(downloads=str(root / "ignored"))
        def viewer_calls():
            log = root / "viewer-args"
            return log.read_text().splitlines() if log.exists() else []

        def check_launch(path, mime):
            assert viewer_calls()[-7:] == [
                "start", "-a", "android.intent.action.VIEW", "-d",
                path.resolve().as_uri(), "-t", mime,
            ]

        try:
            a.signup("Sender" + tag, "first" + tag)
            b.signup("Reader" + tag, "second" + tag)
            a.send(f"c{room}\r\r")
            a.wait("Room ready")
            b.send("r")
            b.wait(room)
            for client in (a, b):
                client.send(f"/{room}\r\r")
                client.wait("LIVE")
            a.send("/rtl\r")
            a.wait("RTL · software")
            b.send("/rtl native\r")
            b.wait("RTL · native")
            paste(a, "پژوهش Termo 123")
            b.wait("پژوهش Termo 123")
            a.wait("\ufeb6\ufeeb\ufeed\ufb8b\ufb58")
            for path, mime in ((photo, "image/png"), (movie, "video/mp4")):
                before = viewer_calls()
                paste(a, "/send " + str(path))
                view = b.wait(path.name)
                file_id = re.findall(r"/download (\d+)", view)[-1]
                a.wait("Sent #" + file_id)
                assert viewer_calls() == before  # Incoming media never opens itself.
                b.send(f"/download {file_id}\r")
                name = f"termo-{file_id}{path.suffix}"
                b.wait("Saved " + name)
                assert path.read_bytes() == (shared / name).read_bytes()
                check_launch(shared / name, mime)
            b.send(f"/open {file_id}\r")
            copy = f"termo-{file_id}-1.mp4"
            b.wait("Saved " + copy)
            check_launch(shared / copy, "video/mp4")
            assert movie.read_bytes() == (shared / copy).read_bytes()
            (root / "viewer-fail").touch()
            b.send(f"/open {file_id}\r")
            failed_copy = f"termo-{file_id}-2.mp4"
            b.wait("viewer failed")
            check_launch(shared / failed_copy, "video/mp4")
            assert movie.read_bytes() == (shared / failed_copy).read_bytes()
            assert not (root / "ignored").exists()
            b.send("/media\r")
            b.wait("2 file(s) in this page")
            a.send("\te\x15renamed" + tag + "\r")
            a.wait("Room ready")
            b.wait("OFFLINE")
            a.send("\r")
            a.wait("LIVE")
            a.send("/media\r")
            history = a.wait("2 file(s) in this page")
            assert photo.name in history and movie.name in history
            a.send("\tdy")
            a.wait("Closed #")
            for client in (a,b):
                client.send("o")
                client.wait("Logged out")
                client.quit()
            print("RTL, image, multi-chunk MP4 and rename history passed")
        finally:
            a.proc.close(force=True)
            b.proc.close(force=True)


if __name__ == "__main__":
    main()
