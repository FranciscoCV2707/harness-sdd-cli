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

# Only the automatic workers receive these controls. A stopped coordinator
# must not leave a billable client consuming its subscription in the background.
control = os.environ.pop("HARNESS_AUTO_STOP", "")
owner_pid = int(os.environ.pop("HARNESS_AUTO_OWNER", "0")) if control else 0
if control:
    transcript = os.environ.pop("HARNESS_AUTO_OUTPUT")
    idle = int(os.environ.pop("HARNESS_AUTO_IDLE"))
    last, size = started, 0
    if os.name == "nt":
        owner = check(function("OpenProcess", [DWORD, w.BOOL, DWORD], HANDLE)(0x100000, False, owner_pid))
        wait = function("WaitForSingleObject", [HANDLE, DWORD], DWORD)

def sample():
    global size, last
    if control:
        if (wait(owner, 0) != 258 if os.name == "nt" else os.getppid() != owner_pid):
            sys.exit(130)
        if os.path.exists(control):
            sys.exit(130)
        n = os.path.getsize(transcript)
        if n > 8 * 1024 * 1024:
            sys.exit(74)
        if n != size:
            size, last = n, time.monotonic()
        if time.monotonic() - last >= idle:
            sys.exit(124)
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
    print("Supervisor detenido." if code == 130 else
          "Salida excesiva." if code == 74 else
          "Tiempo de supervisión agotado." if code == 124 else
          "Espacio libre insuficiente. Se detuvo el trabajo.", file=sys.stderr)
except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
    print("Error de supervisión:", exc, file=sys.stderr)
    code = 1
sys.exit(code)
