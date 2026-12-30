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
HARNESS_CLI_BASH="$(cygpath -w /usr/bin/bash.exe)"
export HARNESS_CLI_HOME HARNESS_CLI_TEMP HARNESS_CLI_BASH
bridge="$(mktemp -d "$TMPDIR/harness-win.XXXXXXXX")"
trap 'rm -rf -- "$bridge"' EXIT
printf '%s' "$HARNESS_CLI_BRIDGE" >"$bridge/bridge.py"
printf '%s' "$HARNESS_CLI_FILES" >"$bridge/files.py"
printf '%s' "$HARNESS_CLI_NATIVE" >"$bridge/native.py"
printf '%s' "$HARNESS_CLI_JUNIT" >"$bridge/junit.py"
printf '%s' "$HARNESS_CLI_GUARD" >"$bridge/guard.py"
unset HARNESS_CLI_BRIDGE HARNESS_CLI_FILES HARNESS_CLI_NATIVE HARNESS_CLI_JUNIT HARNESS_CLI_GUARD
# A real command on PATH is needed for "exec python3" and nested Bash calls.
# Keep Python's isolated mode and use LF in the text Bash captures with $().
cat >"$bridge/python3" <<'PYLAUNCH'
#!/usr/bin/bash
set -eu
options=(-X utf8)
if [[ ${1:-} == -I ]]; then options+=(-I); shift; fi
if [[ ${1:-} =~ (^|/)lib/harness/(supervisor|monitor|artifacts|subscriptions|gateway|providers|routing|dashboard|reports)\.py$ ]]; then
    exec "$HARNESS_CLI_PYTHON" -I -X utf8 "${0%/*}/bridge.py" "$@"
fi
case "${1:-}" in
    lib/harness/workload.py)
        shift
        exec "$HARNESS_CLI_PYTHON" -I -X utf8 "${0%/*}/guard.py" "$@" ;;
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
if [[ $1 == scripts/harness && ${2:-} =~ ^(check|publish|setup|run)$ ]]; then
    "$HARNESS_CLI_PYTHON" -I -X utf8 "$bridge/guard.py" guard "$HARNESS_CLI_BASH" --noprofile --norc "$@"
elif [[ $1 == scripts/harness && ${2:-} == status && ${3:-} == --json && -f scripts/agent-team ]] &&
     grep -Fq 'exec bash scripts/agent-team status --json' scripts/harness; then
    # The dashboard calculates capacity BEFORE producing JSON. MSYS may
    # expose /proc/meminfo without MemAvailable and may not ship getconf.
    # Replace only the probe, retaining the real admission and disk checks.
    export AGENT_TEAM_CPUS="${AGENT_TEAM_CPUS:-${NUMBER_OF_PROCESSORS:-}}"
    export HARNESS_WIN_GUARD="$bridge/guard.py"
    sed '/^source \.\/scripts\/team-copies$/a free_ram_mib() { "$HARNESS_CLI_PYTHON" -I -X utf8 "$HARNESS_WIN_GUARD" ram; }' \
        scripts/agent-team >"$bridge/agent-team"
    HARNESS_ROOT="$PWD" bash --noprofile --norc "$bridge/agent-team" status --json
else
    bash --noprofile --norc "$@"
fi
