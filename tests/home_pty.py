"""Launch harness from an empty working directory, then cancel the wizard."""
import fcntl
import os
from pathlib import Path
import pty
import select
import struct
import sys
import tempfile
import termios
import time


def expect(master, marker):
    until = time.monotonic() + 5
    buf = b""
    while time.monotonic() < until:
        if select.select([master], [], [], 0.2)[0]:
            buf += os.read(master, 16384)
            if marker in buf:
                return
    raise AssertionError((marker, buf[-500:]))


with tempfile.TemporaryDirectory() as tmp:
    exe = str(Path(sys.argv[1]).resolve(strict=True))
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(tmp)
        os.environ["TERM"] = "xterm-256color"
        os.environ["HARNESS_STATE_DIR"] = str(Path(tmp) / "state")
        fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", 26, 100, 0, 0))
        os.execv(exe, [exe])
    try:
        expect(fd, b"Empezar con una idea")
        os.write(fd, b"\r")
        expect(fd, b"Seguir sin IA")
        os.write(fd, b"q")
        expect(fd, b"\x1b[?1049l")
        _, code = os.waitpid(pid, 0)
        pid = None
        assert os.waitstatus_to_exitcode(code) == 0
        assert not list(Path(tmp).iterdir())
        print("Home PTY OK")
    finally:
        os.close(fd)
        if pid:
            try:
                os.kill(pid, 9)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)
