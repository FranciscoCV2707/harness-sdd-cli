# Invoked via Git for Windows bash -c. User input arrives only in "$@".
set -eu
export PATH="/usr/bin:/ucrt64/bin:/mingw64/bin:$PATH"
if [[ -z ${HARNESS_CLI_PYTHON:-} ]]; then
    echo "Falta Python para Windows. Ejecuta harness deps --install." >&2
    exit 127
fi
HARNESS_CLI_PYTHON="$(cygpath -u "$HARNESS_CLI_PYTHON")"
if [[ -z ${HOME:-} ]]; then
    HOME="$(cygpath -u "$USERPROFILE")"
    export HOME
fi
TMPDIR="$(cygpath -u "${TEMP:-${TMP:-/tmp}}")"
export TMPDIR
unset HARNESS_CLI_LEASE
HARNESS_CLI_HOME="$(cygpath -w "$HOME")"
HARNESS_CLI_TEMP="$(cygpath -w "$TMPDIR")"
export HARNESS_CLI_HOME HARNESS_CLI_TEMP
bridge="$(mktemp -d "$TMPDIR/harness-win.XXXXXXXX")"
trap 'rm -rf -- "$bridge"' EXIT
cat >"$bridge/guard.py" <<'WINDOWS_GUARD'
# __WINDOWS_GUARD__
WINDOWS_GUARD
# A real command on PATH is needed for "exec python3" and nested Bash calls.
# Keep Python's isolated mode and use LF in the text Bash captures with $().
cat >"$bridge/python3" <<'PYLAUNCH'
#!/usr/bin/bash
set -eu
options=(-X utf8)
if [[ ${1:-} == -I ]]; then options+=(-I); shift; fi
case "${1:-}" in
    lib/harness/workload.py)
        shift
        exec "$HARNESS_CLI_PYTHON" -I -X utf8 "${0%/*}/guard.py" "$@" ;;
    */lib/harness/supervisor.py|lib/harness/supervisor.py|*/lib/harness/monitor.py|lib/harness/monitor.py|*/lib/harness/artifacts.py|lib/harness/artifacts.py)
        echo "SDD exige bloqueos o supervisión POSIX para este paso. Se detiene sin omitir las protecciones." >&2
        exit 75 ;;
    -c|-|*.py)
        exec "$HARNESS_CLI_PYTHON" "${options[@]}" -c '
import runpy, sys
sys.stdout.reconfigure(newline="\n")
sys.argv.pop(0)
if sys.argv[0] in ("-c", "-"):
    source = sys.argv.pop(1) if sys.argv[0] == "-c" else sys.stdin.read()
    exec(compile(source, "<string>", "exec"), {"__name__": "__main__"})
else:
    runpy.run_path(sys.argv[0], run_name="__main__")
' "$@" ;;
    *) exec "$HARNESS_CLI_PYTHON" "${options[@]}" "$@" ;;
esac
PYLAUNCH
chmod +x "$bridge/python3"
export PATH="$bridge:$PATH"
# publish runs check --fresh --brief after confirmation. setup may run
# build and test commands via "harness run". Keep the lock across these too.
if [[ $1 == scripts/harness && ${2:-} =~ ^(check|publish|setup)$ ]]; then
    "$HARNESS_CLI_PYTHON" -I -X utf8 "$bridge/guard.py" guard "$(cygpath -w /usr/bin/bash.exe)" --noprofile --norc "$@"
else
    bash --noprofile --norc "$@"
fi
