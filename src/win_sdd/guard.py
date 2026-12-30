"""Per-account reservations and monitored process lifetime for Windows."""
import contextlib
import msvcrt
import os
from pathlib import Path
import re
import secrets
import shutil
import sys
import time

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from native import cpu_pct, native, ram_mib, regular, require, run

ROOT = Path(os.environ["HARNESS_CLI_HOME"]) / ".harness-workloads"


def number(name, default, maximum=999999999):
    value = os.getenv(name) or str(default)
    require(re.fullmatch(r"0|[1-9][0-9]{0,8}", value) and int(value) <= maximum,
            f"Revisa {name} (0 a {maximum})")
    return int(value)


@contextlib.contextmanager
def locked(path):
    try:
        stream = path.open("x+b")
    except FileExistsError:
        regular(path)
        stream = path.open("r+b")
    with stream:
        fd = stream.fileno()
        require(os.path.samestat(regular(path), os.fstat(fd)), "Cambió el registro de recursos")
        try:
            msvcrt.locking(fd, msvcrt.LK_NBLCK, 1)
        except OSError as error:
            raise ValueError("Otra ejecución tiene la reserva de esta cuenta") from error
        yield


@contextlib.contextmanager
def reservation():
    # MSYS does not pass its POSIX fds 8/9 to Win32 Python. Keep both byte
    # locks on the owner of the job until the entire child tree has stopped.
    require(ROOT.is_absolute(), "HOME debe ser absoluto")
    ROOT.mkdir(mode=0o700, exist_ok=True)
    regular(ROOT, True)
    with locked(ROOT / "slot-1"), locked(ROOT / "slot-2"):
        yield secrets.token_hex(16)


def guard(command, sample=None):
    with reservation() as lease:
        env = dict(os.environ, HARNESS_CLI_LEASE=lease)
        return run(command, sample, env=env, cpu=number("WORKER_CPU_SECONDS", 0),
                   memory=number("WORKER_VMEM_MIB", 0))


def pressure(profile):
    minimum = number("HARNESS_RESOURCE_RAM_MIB", 1024)
    if minimum and ram_mib() < minimum:
        return f"Se necesitan {minimum} MiB de RAM libre"
    growth = number("HARNESS_RESOURCE_GROWTH_MIB", 1024 if profile == "auto" else 0)
    disk = number("HARNESS_RESOURCE_DISK_MIB", 2048) + growth
    paths = [os.getcwd(), os.environ["HARNESS_CLI_TEMP"], os.getenv("HARNESS_RUN_DIR")]
    for name in ("TEAM_CACHE_DIRS", "HARNESS_GUARD_CACHES"):
        paths.extend(os.getenv(name, "").splitlines())
    if os.getenv("HARNESS_SCCACHE") == "1":
        paths.append(os.getenv("HARNESS_SCCACHE_DIR"))
    for path in filter(None, paths):
        if shutil.disk_usage(native(path)).free // 1048576 < disk:
            return f"Se necesitan {disk} MiB libres en {path}"
    limit = number("HARNESS_RESOURCE_LOAD_PERCENT", 0, 100)
    if limit and cpu_pct() > limit:
        return f"La CPU de Windows supera el {limit}% configurado"
    return ""


def policy(action):
    profile = os.getenv("HARNESS_RESOURCE_PROFILE") or "auto"
    lease = os.getenv("HARNESS_CLI_LEASE")
    require(lease, "Ejecuta el paso desde harness run o harness check")
    require(profile in ("auto", "eco", "balanced", "performance"), "Revisa HARNESS_RESOURCE_PROFILE")
    if action == "prepare":
        return
    require(action in ("enter", "key"), "Modo de recursos no compatible con Windows")
    deadline = time.monotonic() + number("HARNESS_RESOURCE_WAIT_SECONDS", 60, 86400)
    while action == "enter":
        reason = pressure(profile)
        if not reason:
            break
        require(time.monotonic() < deadline, reason)
        time.sleep(0.25)
    # One job conservatively respects all positive build/thread limits.
    if action == "enter":
        print(1, lease, 1)
    else:
        print(profile, 1, 1)


if __name__ == "__main__":
    sys.stdout.reconfigure(newline="\n")
    try:
        if sys.argv[1] == "guard":
            sys.exit(guard(sys.argv[2:]))
        if sys.argv[1] == "ram":
            print(ram_mib())
            sys.exit(0)
        policy(sys.argv[1])
    except (ValueError, OSError) as error:
        print(f"Pausa por recursos en Windows. {error}", file=sys.stderr)
        sys.exit(75)
