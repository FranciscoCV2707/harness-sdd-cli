"""Verify an installation from the exact release layout, including corruption."""
import hashlib
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile

win = os.name == "nt"
suffix = ".exe" if win else ""
os_name = {"Windows": "windows", "Linux": "linux", "Darwin": "macos"}[platform.system()]
arch = {"amd64": "x86_64", "aarch64": "arm64"}.get(platform.machine().lower(), platform.machine().lower())
name = f"harness-{os_name}-{arch}{suffix}"
src = Path("target") / sys.argv[1] / ("harness" + suffix)
folder = Path(sys.argv[2]).resolve()
folder.mkdir(parents=True, exist_ok=True)
shutil.copyfile(src, folder / name)
checksum = hashlib.sha256(src.read_bytes()).hexdigest()
digest = folder / (name + ".sha256")
digest.write_bytes(f"{checksum}  {name}\n".encode("ascii"))
ver = subprocess.check_output([src, "--version"])
with tempfile.TemporaryDirectory() as tmp:
    dest = Path(tmp) / "bin with spaces"
    env = dict(os.environ, HARNESS_BIN_DIR=str(dest), HARNESS_OFFLINE_DIR=str(folder), HARNESS_SKIP_PATH="1")
    command = ["powershell.exe", "-NoProfile", "-NonInteractive", "-File", "install.ps1"] if win else ["sh", "install.sh"]
    for _ in range(2):
        subprocess.run(command, check=True, env=env)
    installed = dest / ("harness" + suffix)
    assert subprocess.check_output([installed, "--version"]) == ver
    with tempfile.TemporaryDirectory() as bad:
        shutil.copyfile(src, Path(bad) / name)
        (Path(bad) / digest.name).write_bytes(b"unverified")
        env["HARNESS_OFFLINE_DIR"] = bad
        result = subprocess.run(command, env=env, capture_output=True)
        assert result.returncode and b"SHA-256" in result.stderr, result
    assert hashlib.sha256(installed.read_bytes()).hexdigest() == checksum
print(name, checksum)
