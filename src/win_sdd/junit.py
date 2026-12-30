"""Keep the upstream JUnit parsers and limits, replacing POSIX-only transports."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

from files import Handle
from native import BASH, job, regular


def execute(path):
    # SIGBREAK is Windows' second user interruption alongside Ctrl+C.
    source = path.read_text(encoding="utf-8").replace("signal.SIGHUP", "signal.SIGBREAK")
    imports, entry = source.split("if __name__ == '__main__':", 1)
    namespace = {"__file__": str(path), "__name__": "__main__"}
    exec(compile(imports, str(path), "exec"), namespace)
    overflow = namespace["ReportOverflow"]
    require = namespace["require"]

    def failure(step, code):
        if code:
            print(f"{step} falló (exit {code}). Informe descartado.", file=sys.stderr)
            sys.exit(code if 0 < code <= 255 else 1)

    def cargo(args, limit):
        # On exit the Job kills inherited pipe writers, then we drain the
        # remaining bytes. Never wait indefinitely for a surviving grandchild.
        with ThreadPoolExecutor(max_workers=1) as pool:
            with job(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE) as child:
                stream, child.stdout = child.stdout, None

                def consume():
                    with stream:
                        return stream.read(limit + 1)

                reader = pool.submit(consume)
                while child.poll() is None:
                    if reader.done() and len(reader.result()) > limit:
                        raise overflow("Cargo")
                    time.sleep(0.05)
            data = reader.result()
            if len(data) > limit:
                raise overflow("Cargo")
            sys.stdout.buffer.write(data)
            failure("Cargo", child.returncode)
            return namespace["cargo_junit"](namespace["cargo_lines"](io.BytesIO(data), limit))

    def vitest(args, target, limit):
        # No mkfifo on Windows. Limit an exclusive, private temporary file both
        # during execution and again before handing it to the XML parser.
        require(not os.path.lexists(target))
        cmd = [BASH, "--noprofile", "--norc", "-c", 'exec pnpm "$@"', "runner",
               *args[1:], "--outputFile=" + str(target)]
        with job(cmd, stdin=subprocess.DEVNULL) as child:
            while child.poll() is None:
                if os.path.lexists(target) and regular(target).st_size > limit:
                    raise overflow("Vitest")
                time.sleep(0.05)
        failure("pnpm", child.returncode)
        with ExitStack() as stack:
            result = Handle(target, False, stack)
            if result.info.st_size > limit:
                raise overflow("Vitest")
            report = namespace["xml"](result.stream.read(limit + 1))
        require(namespace["junit_cases"](report) > 0)
        return report

    def merge(paths, limit):
        require(len(paths) >= 2)
        root = namespace["ET"].Element("testsuites")
        seen = set()
        remaining = limit
        for name in paths:
            with ExitStack() as stack:
                item = Handle(Path(name), False, stack)
                info = item.info
                key = info.st_dev, info.st_ino
                require(key not in seen)
                seen.add(key)
                if info.st_size > remaining:
                    raise overflow("Entradas JUnit")
                data = item.stream.read(remaining + 1)
                require(len(data) == info.st_size)
                remaining -= len(data)
            report = namespace["xml"](data)
            require(namespace["junit_cases"](report) > 0)
            namespace["ET"].SubElement(root, "testsuites", name=Path(name).stem).append(report)
        namespace["write_junit"](root, limit)

    namespace.update(cargo_report=cargo, vitest_report=vitest, merge_junit=merge)
    exec(compile("if True:" + entry, str(path), "exec"), namespace)
