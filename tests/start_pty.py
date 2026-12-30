"""A user plans, reviews, then opens one task. Offline fake client in a real PTY."""
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import struct
import subprocess
import sys
import tempfile
import termios
import time


exe = Path(sys.argv[1]).resolve(strict=True)
with tempfile.TemporaryDirectory() as tmp:
    home = Path(tmp)
    root = home / "Mi proyecto"
    (root / "scripts").mkdir(parents=True)
    (root / "scripts/harness").write_text("exit 99\n")
    (root / "init.config.sh").touch()
    board = root / "feature_list.json"
    board.write_text("[]")
    example = subprocess.check_output([exe, "roadmap", "--example"], cwd=root)
    (home / "example.json").write_bytes(example)
    tools = home / "bin"
    tools.mkdir()
    client = tools / "codex"
    client.write_text(f"#!{sys.executable}\n" + r'''
from pathlib import Path
import os, sys
home = Path.home()
assert "OPENAI_API_KEY" not in os.environ
if sys.argv[1:] == ["login", "status"]:
    print("Logged in using ChatGPT")
    sys.exit()
assert '--sandbox' in sys.argv and 'workspace-write' in sys.argv
assert 'forced_login_method="chatgpt"' in sys.argv
assert 'mi agenda' not in str(sys.argv)
root = home / 'Mi proyecto'
if Path.cwd() != root:
    assert 'ENCARGO.md' in sys.argv[-1]
    text = Path('ENCARGO.md').read_text()
    assert 'mi agenda' in text and 'PLAN.harness.json' in text
    Path("PLAN.harness.json").write_bytes((home/'example.json').read_bytes())
    (home/'planned').write_text(str(Path.cwd()))
else:
    assert 'crear-tarea' in sys.argv[-1] and 'No implementes' in sys.argv[-1]
    (home/'worked').touch()
''')
    client.chmod(0o700)
    pid, fd = pty.fork()
    if not pid:
        os.chdir(root)
        os.environ.update(TERM="xterm-256color", HOME=tmp, PATH=str(tools),
                          OPENAI_API_KEY="dummy", HARNESS_STATE_DIR=str(home / "state"))
        fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 128, 0, 0))
        os.execv(exe, [str(exe), "start"])
    buf = b""

    def step(marker, reply="\r"):
        global buf
        until = time.monotonic() + 12
        marker = marker.encode()
        while marker not in buf:
            if time.monotonic() > until:
                raise AssertionError((marker, buf[-750:]))
            if select.select([fd], [], [], 0.2)[0]:
                try:
                    buf += os.read(fd, 16384)
                except OSError as err:
                    raise AssertionError((marker, buf[-750:])) from err
        buf = buf.split(marker, 1)[1]
        if reply:
            os.write(fd, reply.encode())

    try:
        step("Planear con IA")
        step("Codex")
        step("crear o cambiar?", "Quiero mi agenda\r")
        step("incluido en tu plan", "s\r")
        step("estas tareas como pendientes", None)
        assert json.loads(board.read_bytes()) == []
        assert (root / "PLAN.harness.json").read_bytes() == example
        assert not Path((home / "planned").read_text()).exists()
        os.write(fd, b"s\r")
        step("Pulsa Intro para continuar")
        step("Continuar el proyecto")
        step("Definir")
        step("con una sesión de tarea", "s\r")
        step("incluido en tu plan", "s\r")
        step("Pulsa Intro para continuar")
        step("Continuar el proyecto", "q")
        step("\x1b[?1049l", None)
        _, code = os.waitpid(pid, 0)
        pid = None
        assert os.waitstatus_to_exitcode(code) == 0
        assert (home / "worked").is_file()
        assert json.loads(board.read_bytes())[0]["status"] == "pending"
        print("Plan, review, consent and first task PTY OK")
    finally:
        os.close(fd)
        if pid:
            try:
                os.kill(pid, 9)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)
