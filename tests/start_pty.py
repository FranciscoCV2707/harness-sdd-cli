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
def run_session(tmp, tool, version=""):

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
    client = tools / tool
    client.write_text(f"#!{sys.executable}\n" + r'''
from pathlib import Path
import os, sys
home = Path.home()
assert "OPENAI_API_KEY" not in os.environ
args = sys.argv[1:]
tool = Path(sys.argv[0]).name
if tool == "codex" and args == ["login", "status"]:
    print("Logged in using ChatGPT")
    sys.exit()
if tool == "claude" and args == ["auth", "status", "--json"]:
    print('{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty"}')
    sys.exit()
if tool == "agy" and args == ["login", "--status"]:
    sys.exit()
if tool == "opencode":
    if args == ["auth", "list"]:
        print("OpenCode Go api")
        sys.exit()
    if args == ["--version"]:
        print(os.environ["TEST_VERSION"])
        sys.exit()
    if args == ["models","opencode-go"]:
        print("opencode/paid")
        print("opencode-go/mock")
        sys.exit()
    prefix = ["mini","--standalone"] if os.environ["TEST_VERSION"].startswith("2.") else []
    assert args[:-1] == prefix + ["--model","opencode-go/mock","--prompt"]
    assert '"enabled_providers":["opencode-go"]' in os.environ["OPENCODE_CONFIG_CONTENT"]
if tool == "codex":
    assert '--sandbox' in sys.argv and 'workspace-write' in sys.argv
    assert 'forced_login_method="chatgpt"' in sys.argv
if tool == "claude":
    assert args[:-1] == ["--permission-mode","default"]
if tool == "agy":
    assert args[:-1] == ["-i"]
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
                          TEST_VERSION=version, OPENAI_API_KEY="dummy", HARNESS_STATE_DIR=str(home / "state"))
        fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 128, 0, 0))
        os.execv(exe, [str(exe), "start"])
    buf = b""

    def step(marker, reply="\r"):
        nonlocal buf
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
        step("Elige una IA")
        step("crear o cambiar?", "Quiero mi agenda\r")
        if tool == "opencode":
            step("opencode-go/mock")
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
        if tool == "opencode":
            step("opencode-go/mock")
        step("incluido en tu plan", "s\r")
        step("Pulsa Intro para continuar")
        step("Continuar el proyecto", "q")
        step("\x1b[?1049l", None)
        _, code = os.waitpid(pid, 0)
        pid = None
        assert os.waitstatus_to_exitcode(code) == 0
        assert (home / "worked").is_file()
        assert json.loads(board.read_bytes())[0]["status"] == "pending"
        print(tool, version, "plan, review, consent and first task PTY OK", flush=True)
    finally:
        os.close(fd)
        if pid:
            try:
                os.kill(pid, 9)
            except ProcessLookupError:
                pass
            os.waitpid(pid, 0)


for tool, version in [("codex", ""), ("claude", ""), ("agy", ""), ("opencode", "1.0.0"), ("opencode", "2.7.0")]:
    with tempfile.TemporaryDirectory() as tmp:
        run_session(tmp, tool, version)
