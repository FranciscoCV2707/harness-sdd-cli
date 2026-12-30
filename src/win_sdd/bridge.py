"""Bind the Windows services to the trusted project's actual SDD modules."""
import ctypes as c
import importlib.util
import os
from pathlib import Path
import re
import runpy
import subprocess
import sys

sys.dont_write_bytecode = True
sys.stdout.reconfigure(newline="\n")
HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from native import (BASH, PTR, _SIDS, advapi, check, free, function, native, owner,
                    regular, require, run, w)
from guard import guard, locked


class SecurityAttributes(c.Structure):
    _fields_ = [("length", w.DWORD), ("descriptor", PTR), ("inherit", w.BOOL)]


def make_private(path):
    """Explicit DACL even on Python versions that ignore mode=0o700."""
    path.parent.mkdir(parents=True, exist_ok=True)
    sid, descriptor = w.LPWSTR(), PTR()
    check(function("ConvertSidToStringSidW", [PTR, PTR], w.BOOL, advapi)(
        PTR.from_buffer(_SIDS[0]), c.byref(sid)))
    try:
        acl = f"D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{sid.value})"
        check(function("ConvertStringSecurityDescriptorToSecurityDescriptorW",
                       [w.LPCWSTR, w.DWORD, PTR, PTR], w.BOOL, advapi)(
                           acl, 1, c.byref(descriptor), None))
        attributes = SecurityAttributes(c.sizeof(SecurityAttributes), descriptor, False)
        result = function("CreateDirectoryW", [w.LPCWSTR, PTR])(str(path), c.byref(attributes))
        if not result and c.get_last_error() != 183:  # ERROR_ALREADY_EXISTS
            raise c.WinError(c.get_last_error())
    finally:
        free(sid)
        if descriptor.value:
            free(descriptor)


def private(path, folder=False):
    regular(path, folder)
    owner(path, private=True)
    return True


def location(client, create=False):
    module = sys.modules["subscriptions"]
    name = module.family(client)
    require(name in module.CLIENTS, "Cliente desconocido")
    base = Path.home() / ".local/state/harness/subscriptions"
    require(base.is_absolute() and base.resolve() == base, "Ruta de cuotas no canónica")
    require(Path.cwd().resolve() not in (base, *base.parents), "Registro dentro del proyecto")
    if create:
        make_private(base)
    private(base, True)
    return base / (name + ".json")


def load(path, name, *, adapt=None, main=False):
    """Execute the installed module without ever editing the checkout.

    Imports and entry points keep using the project's own parsers and policy.
    Incompatible upstream checks are errors, never silently granted.
    """
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    source = path.read_text(encoding="utf-8")
    if adapt:
        source = adapt(source)
    if main:
        module.__name__ = "__main__"
    module._win_private = private
    exec(compile(source, str(path), "exec"), module.__dict__)
    return module


def quota_modules(folder, script):
    # Only change filesystem checks. Expiry, extra_usage, auto_recharge, blocked
    # windows and provider identity are still evaluated by the upstream module.
    def quota(source):
        source, matches = re.subn(
            r"meta\.st_uid != os\.getuid\(\)\s+or meta\.st_mode & 0o077",
            "not _win_private(path)", source)
        require(matches == 2, "Versión desconocida de la política de suscripciones")
        return source

    def gateway(source):
        return source.replace("meta.st_uid != os.getuid() or meta.st_mode & 0o077",
                              "not _win_private(Path.home()/KEY)")

    def providers(source):
        return source.replace("inbox.stat().st_uid == os.getuid() and not inbox.stat().st_mode & 0o077",
                              "_win_private(inbox, True)")

    load(folder / "gateway.py", "gateway", adapt=gateway, main=script == "gateway")
    if script == "gateway":
        return
    subscriptions = load(folder / "subscriptions.py", "subscriptions", adapt=quota)
    subscriptions.location = location
    if script == "subscriptions":
        subscriptions.main(*sys.argv[1:])
    elif script in ("providers", "dashboard"):
        load(folder / "providers.py", "providers", adapt=providers, main=script == "providers")
    if script in ("dashboard", "routing"):
        runpy.run_path(sys.argv[0], run_name="__main__")


def portable_import(source):
    # Only the lock and cleanup functions using fcntl are replaced. If a future
    # entry point calls an unported operation it must fail closed.
    return source.replace("\nimport fcntl\n", "\n")


def monitor(path):
    import contextlib
    module = load(path, "monitor", adapt=portable_import)

    @contextlib.contextmanager
    def queue():
        root = Path(module.git("rev-parse", "--git-common-dir")).resolve() / "harness-monitor"
        make_private(root)
        private(root, True)
        with locked(root / "monitor.lock"):
            for entry in root.iterdir():
                if re.fullmatch(r"[0-9a-f]{40,64}", entry.name):
                    regular(entry, True)
                    for file in entry.iterdir():
                        regular(file)
            yield root

    def bounded(argv, cwd, prompt, seconds, diagnostic=None):
        import shutil
        keys = ("HOME", "USERPROFILE", "PATH", "SYSTEMROOT", "LANG", "CODEX_HOME",
                "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "COMSPEC", "PATHEXT")
        env = {k: os.environ[k] for k in keys if k in os.environ}
        env.update(GIT_TERMINAL_PROMPT="0", GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        if diagnostic:
            env["HARNESS_MONITOR_CASE"] = str(diagnostic)
        executable = shutil.which(argv[0])
        require(executable, "No se encontró el ejecutable del monitor")
        # Input always travels through a pipe, never via cmd.exe arguments.
        with job([executable, *argv[1:]], cwd=cwd, env=env, stdin=subprocess.PIPE,
                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as proc:
            proc.communicate(prompt.encode(), timeout=seconds)
            return proc.returncode

    from native import job
    module.queue = queue
    module.bounded = bounded
    module.main()


def target(command):
    # The subprocess receives an argument vector, never a reconstructed shell
    # string. In particular a bare bash.exe must not launch the WSL shim.
    if command[0] == "bash":
        return [BASH, "--noprofile", "--norc", *command[1:]]
    if command[0] == "python3":
        return [BASH, "--noprofile", "--norc", "-c", 'exec python3 "$@"',
                "supervisor", *command[1:]]
    if command[0] == "true":
        return [BASH, "--noprofile", "--norc", "-c", "true"]
    return command


def supervisor(path):
    from files import install, allocated
    install(load(path.with_name("artifacts.py"), "artifacts", adapt=portable_import))
    # Preserve the validation and diagnostic messages of the upstream hook
    # monitor. Windows reports logical sizes rather than POSIX disk blocks.
    module = load(path, "supervisor",
                  adapt=lambda source: source.replace("info.st_blocks * 512", "info.st_size")
                  .replace("owned(patch).st_blocks * 512", "owned(patch).st_size"))
    module.allocated = lambda p: allocated(p, set(), set())
    args = sys.argv[1:]
    if args[0] == "forecast":
        require(len(args) in (1, 2), "Previsión no válida")
        print(module.forecast(native(args[1]), module.amount("HARNESS_FORECAST_FLOOR"))
              if len(args) == 2 else module.forecast())
        return
    if args[0] == "--hook":
        hook = module.HookMonitor(native(args[1]))
        if len(args) == 2:
            hook.sample()
            return
        sys.exit(run(target(args[2:]), hook.sample))
    if args[0] == "--adapter":
        sys.exit(run(target(args[1:])))
    os.environ["HARNESS_RUN_DIR"] = str(native(os.environ["HARNESS_RUN_DIR"]))
    os.environ["TMPDIR"] = os.environ["HARNESS_CLI_TEMP"]
    caches = os.getenv("HARNESS_GUARD_CACHES", "").splitlines()
    os.environ["HARNESS_GUARD_CACHES"] = "\n".join(str(native(p)) for p in caches if p)
    monitor = module.Monitor(args)
    command = target(args)
    env = dict(os.environ, HARNESS_SUPERVISED="1")
    if not os.getenv("HARNESS_CLI_LEASE"):
        os.environ["HARNESS_SUPERVISED"] = "1"
        sys.exit(guard(command, monitor.sample))
    sys.exit(run(command, monitor.sample, env=env))


def main():
    sys.argv.pop(0)
    path = Path(sys.argv[0]).resolve(strict=True)
    name = path.stem
    if name == "monitor":
        monitor(path)
    elif name == "supervisor":
        supervisor(path)
    elif name == "artifacts":
        from files import install
        install(load(path, "artifacts", adapt=portable_import)).main()
    elif name == "reports":
        from junit import execute
        execute(path)
    else:
        quota_modules(path.parent, name)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        sys.exit(130)
    except (OSError, ValueError, KeyError, IndexError, subprocess.SubprocessError) as error:
        print("No se completó la operación de Windows.",
              str(error) if isinstance(error, (ValueError, OSError)) else type(error).__name__,
              file=sys.stderr)
        sys.exit(75)
