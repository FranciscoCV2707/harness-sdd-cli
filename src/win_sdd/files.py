"""Win32 file identity, accounting and handle-based retirement of sealed outputs."""
from contextlib import ExitStack
import ctypes as c
import hashlib
import json
import msvcrt
import os
from pathlib import Path
import stat
import subprocess
import time

from native import (BIN, DWORD, INVALID, check, close, native, open_file, regular,
                    require, set_info)

READ = 0x80000000
DELETE = 0x10000
ATTRIBUTES = 0x80
OPEN_NO_REPARSE = 0x02200000  # BACKUP_SEMANTICS | OPEN_REPARSE_POINT


def inspect_run(directory):
    require(A.RUN.fullmatch(directory.name), "Ejecución inválida")
    work = directory.parent.parent
    require(work.name == ".agent-team" and directory.parent.name == "runs"
            and directory.resolve(strict=True) == directory, "Ruta de ejecución no canónica")
    for item in (work, directory.parent, directory):
        regular(item, True)
    meta = directory / "metadata"
    regular(meta)
    feature, raw, stamp, _ = meta.read_text(encoding="utf-8").splitlines()
    require(A.LABEL.fullmatch(feature), "Tarea inválida")
    output = directory / "output"
    info = regular(output, True)
    require(native(raw) == output, "Salida ajena")
    # team-inventory records MSYS uid:dev:ino, which is NOT the Win32 file ID.
    current = subprocess.check_output([BIN / "stat.exe", "-c", "%u:%d:%i", output.as_posix()],
                                      timeout=8, encoding="utf-8").strip()
    require(stamp == current and os.path.samestat(info, regular(output, True)), "Identidad alterada")
    return work, feature, output


def allocated(path, seen, shared):
    """Use logical bytes, count hard links once and never follow junctions."""
    path = Path(path)
    root = path.lstat()
    total = 0
    pending = [path]
    while pending:
        item = pending.pop()
        info = item.lstat()
        if info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT or info.st_dev != root.st_dev:
            continue
        if stat.S_ISDIR(info.st_mode):
            pending.extend(item.iterdir())
        else:
            ident = (info.st_dev, info.st_ino)
            if ident not in seen and ident not in shared:
                total += info.st_size
                if info.st_nlink > 1:
                    seen.add(ident)
    return total


def hook_size(self):
    for hook in self.work.glob("hooks.*"):
        regular(hook, True)
        for name in ("indice.patch", "archivos.patch", "informes"):
            path = hook / name
            if os.path.lexists(path):
                regular(path, name == "informes")
                yield path, allocated(path, set(), set())


def marker(path):
    info = regular(path, True)
    birth = getattr(info, "st_birthtime_ns", info.st_ctime_ns)
    return f"win-{info.st_dev}-{info.st_ino}-{birth}"


def verify_build(path, record, cleaning=False):
    regular(record)
    stamp, *marks = record.read_text().splitlines()
    require(A.identity(regular(path, True)) == stamp, "Directorio sustituido")
    require(marks in ([marker(path)], [marker(path), "disposable"]), "Marca inválida")
    return len(marks) == 2


class Handle:
    """No share-delete for directories. Files cannot be open anywhere else."""
    def __init__(self, path, folder, stack, delete=False):
        self.folder = folder
        self.path = path
        self.stream = None
        self.info = regular(path, folder)
        access = (ATTRIBUTES if folder else READ) | (DELETE if delete else 0)
        self.handle = open_file(str(path), access, 3 if folder else 0,
                                None, 3, OPEN_NO_REPARSE, None)
        if self.handle == INVALID:
            raise c.WinError(c.get_last_error())
        stack.callback(self.close)
        if folder:
            current = regular(path, True)
        else:
            fd = msvcrt.open_osfhandle(self.handle, os.O_RDONLY | os.O_BINARY)
            self.stream = os.fdopen(fd, "rb")
            current = os.fstat(fd)
            require(current.st_nlink == 1 and stat.S_ISREG(current.st_mode), "Archivo compartido")
        require(os.path.samestat(current, self.info), "Cambió la identidad de la entrada")

    def signature(self):
        self.stream.seek(0)
        return A.signature(self.stream)

    def close(self):
        if self.handle is not None:
            self.stream.close() if self.stream else close(self.handle)
            self.handle = None

    def remove(self):
        # No deletion by pathname, recursive removal, glob or following links.
        # Windows refuses to delete a directory if unregistered children appear.
        disposition = c.c_ubyte(1)
        check(set_info(self.handle, 4, c.byref(disposition), c.sizeof(disposition)))
        self.close()


def anchor(output, stack):
    for path in (output.parents[2], output.parents[1], output.parent, output):
        Handle(path, True, stack)


def review(directory, args, seen, shared):
    cutoff = time.time() - args.older_hours * 3600
    output = A.closed_run(directory, cutoff)
    with ExitStack() as stack:
        anchor(output, stack)
        builds = A.build_dirs(directory, output, seen, shared)
        names = set(os.listdir(output)) - set(builds)
        if not names:
            return "sin salidas desechables", 0, builds
        records = directory / "records"
        Handle(records, True, stack)
        require(set(os.listdir(records)) == names, "Inventario incompleto")
        files = []
        for name in sorted(names):
            record = records / name
            regular(record)
            saved = json.loads(record.read_bytes())
            item = Handle(output / name, False, stack, args.apply)
            require(item.signature() == saved, "Salida modificada")
            files.append(item)
        size = sum(item.info.st_size for item in files)
        require(size >= args.min_kib * 1024, "Por debajo del tamaño mínimo")
        require(A.closed_run(directory, cutoff) == output
                and set(os.listdir(output)) == names | set(builds), "Cambió la ejecución")
        if args.apply:
            for item in files:
                item.remove()
            return "retirada", size, builds
        return "candidata", size, builds


def tree(output, label, stack, delete):
    digest = hashlib.sha256()
    entries = []
    size = 0

    def visit(item, depth):
        nonlocal size
        require(depth < 128 and item.name.lower() not in (".git", ".ssh", ".env")
                and not item.name.lower().startswith(".env."), "Contenido privado")
        folder = stat.S_ISDIR(item.lstat().st_mode)
        handle = Handle(item, folder, stack, delete)
        record = [item.name, depth, A.identity(handle.info), handle.info.st_mtime_ns]
        if folder:
            for child in sorted(item.iterdir()):
                visit(child, depth + 1)
        else:
            size += handle.info.st_size
            record.append(handle.signature())
        digest.update(json.dumps(record).encode())
        entries.append(handle)

    visit(output / label, 0)
    return digest.hexdigest(), entries, size


def sealed_tree(output, label, stack, lock):
    anchor(output, stack)
    return tree(output, label, stack, lock)


def review_builds(directory, args):
    cutoff = time.time() - args.older_hours * 3600
    output = A.closed_run(directory, cutoff)
    if not os.path.lexists(directory / "seals"):
        return "sin compilaciones selladas", 0
    with ExitStack() as stack:
        anchor(output, stack)
        seals = directory / "seals"
        adapters = directory / "adapters"
        Handle(seals, True, stack)
        Handle(adapters, True, stack)
        labels = set(os.listdir(adapters))
        stored = set(os.listdir(output)) - labels
        if stored:
            Handle(directory / "records", True, stack)
            require(set(os.listdir(directory / "records")) == stored, "Salidas sin registrar")
        verified, records, total = [], [], 0
        for label in sorted(labels):
            require(A.LABEL.fullmatch(label), "Adaptador inválido")
            if not verify_build(output / label, adapters / label, True):
                continue
            regular(seals / label)
            digest, entries, size = tree(output, label, stack, args.apply)
            require(digest == (seals / label).read_text().strip(), "Compilación modificada")
            verified.extend(entries)
            total += size
            records.append(Handle(adapters / label, False, stack, args.apply))
        if not records:
            return "sin compilaciones selladas", 0
        require(total >= args.min_kib * 1024, "Por debajo del tamaño mínimo")
        require(A.closed_run(directory, cutoff) == output
                and set(os.listdir(output)) == labels | stored, "Cambió la ejecución")
        if args.apply:
            for item in verified + records:
                item.remove()
        return ("compilación retirada" if args.apply else "compilación candidata"), total


def install(module):
    global A
    A = module
    if os.getenv("HARNESS_RUN_DIR"):
        os.environ["HARNESS_RUN_DIR"] = str(native(os.environ["HARNESS_RUN_DIR"]))
    module.owned = regular
    for name in ("inspect_run", "allocated", "verify_build", "sealed_tree", "review", "review_builds"):
        setattr(module, name, globals()[name])
    module.mark_build = marker
    return module
