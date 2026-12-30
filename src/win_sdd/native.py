"""Win32 helpers for the private, per-invocation Python bridge."""
import contextlib
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import subprocess
import time

kernel = c.WinDLL("kernel32", use_last_error=True)
advapi = c.WinDLL("advapi32", use_last_error=True)
PTR = c.c_void_p
DWORD = w.DWORD
HANDLE = w.HANDLE
MIB = 1024 * 1024
BASH = os.environ["HARNESS_CLI_BASH"]
BIN = Path(BASH).parent


def function(name, args, result=w.BOOL, library=kernel):
    f = getattr(library, name)
    f.argtypes, f.restype = args, result
    return f


def check(result):
    if not result:
        raise c.WinError(c.get_last_error())
    return result


def require(condition, message):
    if not condition:
        raise ValueError(message)


close = function("CloseHandle", [HANDLE])
open_file = function("CreateFileW", [w.LPCWSTR, DWORD, DWORD, PTR, DWORD, DWORD, HANDLE], HANDLE)
set_info = function("SetFileInformationByHandle", [HANDLE, c.c_int, PTR, DWORD])
INVALID = PTR(-1).value
get_owner = function("GetNamedSecurityInfoW", [w.LPWSTR, DWORD, DWORD, PTR, PTR, PTR, PTR, PTR],
                     DWORD, advapi)
equal_sid = function("EqualSid", [PTR, PTR], w.BOOL, advapi)
free = function("LocalFree", [PTR], PTR)
token_info = function("GetTokenInformation", [HANDLE, DWORD, PTR, DWORD, PTR], w.BOOL, advapi)
open_token = function("OpenProcessToken", [HANDLE, DWORD, PTR], w.BOOL, advapi)
well_known = function("IsWellKnownSid", [PTR, DWORD], w.BOOL, advapi)


def account_sids():
    token = HANDLE()
    check(open_token(INVALID, 8, c.byref(token)))  # CurrentProcess, TOKEN_QUERY
    try:
        for kind in (1, 4):  # TokenUser, TokenOwner (administrator when elevated)
            size = DWORD()
            token_info(token, kind, None, 0, c.byref(size))
            buf = c.create_string_buffer(size.value)
            check(token_info(token, kind, buf, size, c.byref(size)))
            yield buf
    finally:
        close(token)


_SIDS = list(account_sids())


def ours(sid):
    return any(equal_sid(sid, PTR.from_buffer(buf)) for buf in _SIDS)


def owner(path, private=False):
    """Validate ownership, and restrict private files to this user, SYSTEM and admins."""
    sid, acl, desc = PTR(), PTR(), PTR()
    code = get_owner(str(path), 1, 1 | (4 if private else 0), c.byref(sid),
                     None, c.byref(acl) if private else None, None, c.byref(desc))
    if code:
        raise c.WinError(code)
    try:
        require(sid.value and ours(sid), "Propietario distinto")
        if not private:
            return
        require(acl.value, "Falta una DACL privada")
        ace = PTR()
        get_ace = function("GetAce", [PTR, DWORD, PTR], w.BOOL, advapi)
        count = c.c_ushort.from_address(acl.value + 4).value
        for n in range(count):
            check(get_ace(acl, n, c.byref(ace)))
            kind = c.c_ubyte.from_address(ace.value).value
            if kind == 1:  # ACCESS_DENIED_ACE
                continue
            require(kind == 0, "DACL no reconocida")
            user = ace.value + 8  # ACCESS_ALLOWED_ACE.SidStart
            require(ours(user) or well_known(user, 22) or well_known(user, 26),
                    "El registro de cuota permite otras cuentas")
    finally:
        free(desc)


def regular(path, directory=False):
    import stat
    info = path.lstat()
    kind = stat.S_ISDIR if directory else stat.S_ISREG
    require(kind(info.st_mode) and not info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT
            and (directory or info.st_nlink == 1), f"Ruta insegura o compartida: {path}")
    owner(path)
    return info


def native(value):
    """Windows path or an absolute path returned by Git Bash's pwd -P."""
    if value.startswith("/"):
        return Path(subprocess.check_output([BIN / "cygpath.exe", "-w", value],
                                            timeout=5, encoding="utf-8").strip())
    return Path(value)


def ram_mib():
    state = c.create_string_buffer(64)
    DWORD.from_buffer(state).value = c.sizeof(state)
    check(kernel.GlobalMemoryStatusEx(c.byref(state)))
    return c.c_uint64.from_buffer(state, 16).value // MIB


def times():
    idle, system, user = c.c_ulonglong(), c.c_ulonglong(), c.c_ulonglong()
    check(kernel.GetSystemTimes(c.byref(idle), c.byref(system), c.byref(user)))
    return idle.value, system.value + user.value


def cpu_pct():
    idle, total = times()
    time.sleep(0.2)
    i, t = times()
    require(t > total and 0 <= i - idle <= t - total, "Sin lectura válida de CPU")
    return 100 * (1 - (i - idle) / (t - total))


class Limits(c.Structure):
    # JOBOBJECT_BASIC_LIMIT_INFORMATION, followed by IO_COUNTERS and four SIZE_Ts
    _fields_ = [("process_time", c.c_longlong), ("job_time", c.c_longlong),
                ("flags", DWORD), ("minimum", c.c_size_t), ("maximum", c.c_size_t),
                ("active", DWORD), ("affinity", c.c_size_t), ("priority", DWORD),
                ("scheduling", DWORD), ("io", c.c_ulonglong * 6),
                ("process_memory", c.c_size_t), ("job_memory", c.c_size_t),
                ("peak_process", c.c_size_t), ("peak_job", c.c_size_t)]


class ThreadEntry(c.Structure):
    _fields_ = [("size", DWORD), ("usage", DWORD), ("thread", DWORD), ("pid", DWORD),
                ("base", w.LONG), ("delta", w.LONG), ("flags", DWORD)]


def resume(process):
    """Resume only the initial thread of our still-suspended child."""
    snapshot = function("CreateToolhelp32Snapshot", [DWORD, DWORD], HANDLE)(4, 0)
    if snapshot == INVALID:
        raise c.WinError(c.get_last_error())
    try:
        item = ThreadEntry(c.sizeof(ThreadEntry))
        first = function("Thread32First", [HANDLE, PTR])
        more = function("Thread32Next", [HANDLE, PTR])
        check(first(snapshot, c.byref(item)))
        while item.pid != process.pid:
            item.size = c.sizeof(ThreadEntry)
            check(more(snapshot, c.byref(item)))
        thread = check(function("OpenThread", [DWORD, w.BOOL, DWORD], HANDLE)(2, False, item.thread))
        try:
            require(process.poll() is None, "El lanzador terminó antes de tiempo")
            require(function("ResumeThread", [HANDLE], DWORD)(thread) == 1,
                    "No se pudo reanudar el trabajo")
        finally:
            close(thread)
    finally:
        close(snapshot)


@contextlib.contextmanager
def job(command, *, cpu=0, memory=0, **kwargs):
    """Assign before the first instruction. Job handles are never inherited.

    Windows kills the entire subtree on cancellation, a monitor failure, a
    successful parent leaving helpers behind or abrupt supervisor termination.
    No other process group, PID or session is signalled.
    """
    handle = check(function("CreateJobObjectW", [PTR, w.LPCWSTR], HANDLE)(None, None))
    process = None
    try:
        limits = Limits()
        limits.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        if cpu:
            limits.flags |= 4  # JOB_OBJECT_LIMIT_JOB_TIME
            limits.job_time = cpu * 10_000_000
        if memory:
            limits.flags |= 0x200  # JOB_OBJECT_LIMIT_JOB_MEMORY
            limits.job_memory = memory * MIB
        check(function("SetInformationJobObject", [HANDLE, c.c_int, PTR, DWORD])(
            handle, 9, c.byref(limits), c.sizeof(limits)))
        process = subprocess.Popen(command, creationflags=4, **kwargs)  # CREATE_SUSPENDED
        check(function("AssignProcessToJobObject", [HANDLE, HANDLE])(handle, int(process._handle)))
        resume(process)
        yield process
    finally:
        close(handle)
        if process is not None:
            try:
                process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                process.kill()  # Assignment itself may have failed.
                process.wait(timeout=2)
            for stream in (process.stdin, process.stdout, process.stderr):
                if stream:
                    stream.close()


def run(command, sample=None, **kwargs):
    if sample:
        sample()
    with job(command, **kwargs) as child:
        while True:
            try:
                code = child.wait(timeout=0.4)
                break
            except subprocess.TimeoutExpired:
                if sample:
                    sample()
    if sample:
        sample()
    return code if 0 <= code <= 255 else 1
