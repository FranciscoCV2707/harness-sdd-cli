"""Embedded in the CLI. All commands below are selected by Rust."""
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time

seconds, memory, cpu, disk = map(int, sys.argv[1:5])
started = time.monotonic()
paths = (os.getcwd(), tempfile.gettempdir())

def sample():
    if time.monotonic() - started >= seconds:
        sys.exit(124)
    if any(shutil.disk_usage(p).free < disk * 1048576 for p in paths):
        sys.exit(75)

def unix(command):
    sample()
    proc = subprocess.Popen(command, start_new_session=True)
    try:
        while True:
            sample()
            try:
                status = proc.wait(timeout=0.25)
                return status if status >= 0 else 128 - status
            except subprocess.TimeoutExpired:
                pass
    finally:
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        proc.wait()

try:
    if os.name == "nt":
        # native.run creates a suspended process and assigns it to a Job Object.
        code = run(sys.argv[5:], sample, memory=memory, cpu=cpu)
    else:
        signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
        code = unix(sys.argv[5:])
except KeyboardInterrupt:
    code = 130
except SystemExit as stop:
    code = stop.code
    print("Tiempo de supervisión agotado." if code == 124 else
          "Espacio libre insuficiente. Se detuvo el trabajo.", file=sys.stderr)
except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
    print("Error de supervisión:", exc, file=sys.stderr)
    code = 1
sys.exit(code)
