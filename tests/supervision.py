"""End-to-end process supervision with a real subprocess tree and no account."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

binary = Path(sys.argv[1])
if os.name == "nt":
    binary = binary.with_suffix(".exe")
binary = binary.resolve(strict=True)
with tempfile.TemporaryDirectory() as folder:
    base = Path(folder)
    root = base / "Roblox & pruebas"
    (root / "tools/rbx").mkdir(parents=True)
    (root / "harness.py").write_text("""
import os, subprocess, sys, time
from pathlib import Path
assert not os.getenv("OPENAI_API_KEY")
if sys.argv[1] == "check":
    subprocess.Popen([sys.executable,"-c","import time; from pathlib import Path; time.sleep(3); Path('orphan').touch()"])
    Path("started").touch()
    time.sleep(10)
if sys.argv[1] == "build":
    Path("built").touch()
    sys.exit(17)
assert sys.argv[1:] == ["verify"]
""", encoding="utf-8")
    def run(*args):
        return subprocess.run([binary, "supervise", *args], cwd=root, timeout=20,
                              env=dict(os.environ, OPENAI_API_KEY="test-only")).returncode
    assert run("verify") == 0
    assert run("build", "--disk-mib", "4000000000") == 75
    assert not (root / "built").exists()
    assert run("build") == 17
    assert (root / "built").exists()
    extra = ["--memory-mib", "1024", "--cpu-seconds", "60"] if os.name == "nt" else []
    assert run("check", "--timeout", "2", *extra) == 124
    assert (root / "started").is_file()
    time.sleep(2.5)
    assert not (root / "orphan").exists(), "El supervisor dejó un descendiente activo"
print("Supervision of process tree OK")
