"""Exercise the real terminal on a simulated project with no installed agent."""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import struct
import sys
import tempfile
import termios
import time


def main():
    exe = str(Path(sys.argv[1]).resolve(strict=True))
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder) / "app"
        root.mkdir()
        state = Path(folder) / "state"
        (root / "scripts").mkdir()
        (root / "feature_list.json").write_text('[{"name":"faro","status":"pending"}]')
        (root / "init.config.sh").touch()
        (root / "scripts/harness").write_text(
            'if [ "$*" = "status --json" ]; then\n'
            '  echo read >> reads\n'
            """  echo '{"schema":1,"tasks":[],"resources":{},"warnings":["REVISION-PENDIENTE"]}'
"""
            'else touch unexpected; fi\n')
        second = root / "otro"
        (second / "tools/rbx").mkdir(parents=True)
        (second / "harness.py").write_text("open('unexpected', 'w')")
        (second / "feature_list.json").write_text('[{"name":"coches","status":"done"}]')
        pid, master = pty.fork()
        if pid == 0:
            fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", 26, 100, 0, 0))
            os.chdir(root)
            os.environ["TERM"] = "xterm-256color"
            os.environ["HARNESS_STATE_DIR"] = str(state)
            os.execv(exe, [exe, "tui", "--also", str(second)])

        def expect(part):
            stop = time.monotonic() + 6
            output = b""
            while time.monotonic() < stop:
                ready, _, _ = select.select([master], [], [], 0.2)
                if ready:
                    output += os.read(master, 16384)
                    if part in output:
                        return
            raise AssertionError((part, output[-500:]))

        done = False
        try:
            expect(b"faro")
            os.write(master, b"n")
            expect(b"coches")
            os.write(master, b"n")
            expect(b"faro")
            os.write(master, b"\t")
            expect(b"Acciones")
            os.write(master, b"\x1b[B")
            os.write(master, b"\r")
            expect(b"onfirm")
            os.write(master, b"n")
            time.sleep(0.15)
            assert not (root / "reads").exists()
            # Ctrl+K is a filter, never a shell.
            os.write(master, b"\x0b")
            expect(b"filtrar")
            os.write(master, b"roles\r")
            expect(b"onfirm")
            os.write(master, b"n")
            os.write(master, b"m]o")
            expect(b"A-Z")
            # Click the second item in the alphabetical project list, then return.
            os.write(master, b"\x1b[<0;5;5M\x1b[<0;5;5m")
            expect(b"coches")
            os.write(master, b"n")
            expect(b"faro")
            os.write(master, b"l")
            expect(b"REVISION-PENDIENTE")
            os.write(master, b"i")
            expect(b"REVISION-PENDIENTE")
            os.write(master, b"p")
            expect(b"plazas")
            os.write(master, b"y")
            expect(b"inciertos")
            # A local board change in the other project reaches the inbox.
            (second / "feature_list.json").write_text('[{"name":"bloqueo","status":"blocked"}]')
            os.write(master, b"i")
            expect(b"bloqueo")
            assert (root / "reads").read_text().splitlines() == ["read"]
            prefs = json.loads(next(state.rglob("tui.json")).read_text())
            assert prefs["split"] == 46 and prefs["theme"] == 1 and prefs["alphabetical"]
            assert "live" not in prefs
            os.write(master, b"q")
            expect(b"\x1b[?1049l")
            for _ in range(100):
                child, status = os.waitpid(pid, os.WNOHANG)
                if child:
                    done = True
                    assert os.waitstatus_to_exitcode(status) == 0
                    break
                time.sleep(0.02)
            assert done
            assert not (root / "unexpected").exists()
            assert not (second / "unexpected").exists()
            print("Ratatui PTY OK")
        finally:
            os.close(master)
            if not done:
                try:
                    os.kill(pid, 9)
                except ProcessLookupError:
                    pass
                os.waitpid(pid, 0)


if __name__ == "__main__":
    main()
