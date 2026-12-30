"""Admisión de pasos de validación en Windows. La reserva dura toda la orden de Bash.

En POSIX el shell retiene flock en los descriptores 8 y 9. MSYS no puede
pasarlos a Python Win32 como descriptores POSIX. El proceso que espera a
Bash bloquea las dos plazas en su lugar. No se modifica el proyecto.
"""
import contextlib
import msvcrt
import os
from pathlib import Path
import re
import secrets
import shutil
import stat
import subprocess
import sys
import time
import ctypes

sys.stdout.reconfigure(newline="\n")
ROOT = Path(os.environ["HARNESS_CLI_HOME"]) / ".harness-workloads"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def number(name, default, maximum=999999999):
    key = "HARNESS_RESOURCE_" + name
    value = os.getenv(key) or str(default)
    require(re.fullmatch(r"0|[1-9][0-9]{0,8}", value) and int(value) <= maximum,
            f"Revisa {key} (0 a {maximum})")
    return int(value)


def regular(path, directory=False):
    info = path.lstat()
    kind = stat.S_ISDIR if directory else stat.S_ISREG
    require(kind(info.st_mode) and not info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT
            and (directory or info.st_nlink == 1), f"Registro de recursos inseguro en {path}")
    return info


def guard(command):
    require(ROOT.is_absolute(), "HOME debe ser absoluto")
    ROOT.mkdir(mode=0o700, exist_ok=True)
    regular(ROOT, directory=True)
    with contextlib.ExitStack() as stack:
        for name in ("slot-1", "slot-2"):
            path = ROOT / name
            try:
                stream = path.open("x+b")
            except FileExistsError:
                regular(path)
                stream = path.open("r+b")
            stack.enter_context(stream)
            fd = stream.fileno()
            require(os.path.samestat(regular(path), os.fstat(fd)), "Cambió el registro de recursos")
            # A Windows byte-range lock may extend beyond EOF. No need to
            # overwrite existing slot contents or store project information.
            msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
        env = dict(os.environ, HARNESS_CLI_LEASE=secrets.token_hex(16))
        return subprocess.run(command, env=env).returncode


def available_ram():
    # MEMORYSTATUSEX starts with two DWORDs, then total/available physical bytes.
    state = ctypes.create_string_buffer(64)
    ctypes.c_ulong.from_buffer(state).value = ctypes.sizeof(state)
    if not ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(state)):
        raise ctypes.WinError()
    return ctypes.c_uint64.from_buffer(state, 16).value // 1048576


def pressure():
    minimum = number("RAM_MIB", 1024)
    if minimum and available_ram() < minimum:
        return f"Se necesitan {minimum} MiB de RAM libre"
    growth = number("GROWTH_MIB", 1024 if profile == "auto" else 0)
    disk = number("DISK_MIB", 2048) + growth
    paths = [os.getcwd(), os.environ["HARNESS_CLI_TEMP"], os.getenv("HARNESS_RUN_DIR")]
    for name in ("TEAM_CACHE_DIRS", "HARNESS_GUARD_CACHES"):
        paths.extend(os.getenv(name, "").splitlines())
    if os.getenv("HARNESS_SCCACHE") == "1":
        paths.append(os.getenv("HARNESS_SCCACHE_DIR"))
    for path in filter(None, paths):
        if shutil.disk_usage(path).free // 1048576 < disk:
            return f"Se necesitan {disk} MiB libres en {path}"
    return ""


def policy(action):
    lease = os.getenv("HARNESS_CLI_LEASE")
    require(lease, "Esta operación necesita el supervisor POSIX de SDD")
    require(not os.getenv("HARNESS_WORKER"), "Los límites de agentes necesitan el supervisor POSIX")
    require(profile in ("auto", "eco", "balanced", "performance"), "Revisa HARNESS_RESOURCE_PROFILE")
    if action == "prepare":
        return
    require(action in ("enter", "key"), "Modo de recursos no compatible con Windows")
    require(not number("LOAD_PERCENT", 0, 100),
            "Windows no ofrece la carga media de un minuto que exige HARNESS_RESOURCE_LOAD_PERCENT")
    deadline = time.monotonic() + number("WAIT_SECONDS", 60, 86400)
    while action == "enter":
        reason = pressure()
        if not reason:
            break
        require(time.monotonic() < deadline, reason)
        time.sleep(0.25)
    # One job conservatively respects all positive build/thread limits.
    if action == "enter":
        print(1, lease, 1)
    else:
        print(profile, 1, 1)


profile = os.getenv("HARNESS_RESOURCE_PROFILE") or "auto"
try:
    if sys.argv[1] == "guard":
        sys.exit(guard(sys.argv[2:]))
    policy(sys.argv[1])
except (ValueError, OSError) as error:
    print(f"Pausa por recursos en Windows. {error}", file=sys.stderr)
    sys.exit(75)
