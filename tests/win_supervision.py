"""Run the installed SDD adapters on Windows. No paid tool, model, API or remote."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def exercise(binary, template, home):
    project = home / "Aplicacion local"
    env = dict(os.environ, HOME=str(home), USERPROFILE=str(home), PYTHONUTF8="1",
               GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0", HARNESS_RESOURCE_WAIT_SECONDS="0",
               HARNESS_RESOURCE_RAM_MIB="1", HARNESS_RESOURCE_DISK_MIB="1", HARNESS_RESOURCE_GROWTH_MIB="0",
               HARNESS_STATE_DIR=str(home / "state"))

    def run(*args, cwd=project, code=0, **values):
        out = subprocess.run(args, cwd=cwd, env={**env, **values},
                             stdin=subprocess.DEVNULL, capture_output=True,
                             encoding="utf-8", errors="replace", timeout=100)
        if out.returncode != code:
            raise AssertionError((args, out.returncode, out.stdout[-1500:], out.stderr[-2000:]))
        return out.stdout.strip()

    run(binary, "init", project, "--source", template, "--yes", cwd=home)
    for client in ("codex", "claude", "antigravity", "opencode"):
        label = "agy" if client == "antigravity" else client
        data = run(binary, "team", "declare", client, "5")
        assert f"{label} · cuota incluida" in data, data
    panel = json.loads(run(binary, "snapshot"))
    assert panel["resources"]["cpu_count"] > 0, panel["resources"]
    for client in ("codex", "claude", "agy", "opencode"):
        assert panel["subscriptions"][client]["declared"] == "incluida", panel
    quota = home / ".local/state/harness/subscriptions/codex.json"
    shared = home / "shared.json"
    os.link(quota, shared)
    assert "codex · cuota sin verificar" in run(binary, "team", "quota")
    shared.unlink()
    run(binary, "team", "declare", "codex", "5", "--exhausted")
    assert "codex · cuota agotada" in run(binary, "team", "quota")
    print("Windows private quota records OK", flush=True)

    (project / "tree.py").write_text("""
from pathlib import Path
import os, subprocess, sys
assert os.getenv('CARGO_BUILD_JOBS') == '1'
subprocess.Popen([sys.executable, '-I', '-c',
    "import time; time.sleep(2); open('leaked', 'wb').close()"],
    stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
Path('ran').touch()
raise SystemExit(42)
""", encoding="utf-8")
    run(binary, "run", "--", "python3", "tree.py", HARNESS_RESOURCE_LOAD_PERCENT="100", code=42)
    time.sleep(2.4)
    assert (project / "ran").exists() and not (project / "leaked").exists()
    run(binary, "run", "--", "python3", "tree.py", HARNESS_RESOURCE_LOAD_PERCENT="101", code=75)
    print("Job object, subprocess cleanup and CPU gate OK", flush=True)

    (project / "collect.sh").write_bytes(b"""set -eu
source scripts/team-inventory
WORK="$PWD/.agent-team"
mkdir -p "$WORK/state"
run="$(new_inventory local)"
export HARNESS_RUN_DIR="$WORK/runs/$run/output"
echo "run=$run" > "$WORK/state/local"
echo payload | python3 -I lib/harness/artifacts.py --store test
python3 -I lib/harness/artifacts.py --build-dir compiled --disposable
echo complete > "$HARNESS_RUN_DIR/compiled/file.txt"
python3 -I lib/harness/artifacts.py --seal-build compiled
HARNESS_GUARD_MIN=1 HARNESS_GUARD_LEARN=1 python3 -I lib/harness/supervisor.py true
rm "$WORK/state/local"
mkdir "$WORK/runs/$run/closed"
python3 -I lib/harness/supervisor.py forecast .
""")
    run(binary, "run", "--", "bash", "collect.sh")
    scenario, = (project / ".agent-team/runs").glob("run.*")
    assert (scenario / "peak-mib").is_file()
    out = scenario / "output"
    stored, = out.glob("test.*")
    data = run(binary, "artifacts", "--older-hours", "0")
    assert "candidata" in data, data
    with stored.open("rb"):
        data = run(binary, "artifacts", "--older-hours", "0", "--apply")
        assert stored.exists() and "se conserva" in data, data
    data = run(binary, "artifacts", "--older-hours", "0", "--apply")
    assert not stored.exists() and (out / "compiled").exists(), data
    data = run(binary, "artifacts", "--builds", "--older-hours", "0")
    assert "candidata" in data, data
    (out / "compiled/file.txt").write_bytes(b"modified")
    blocked = run(binary, "artifacts", "--builds", "--older-hours", "0", "--apply")
    assert (out / "compiled/file.txt").exists() and "se conserva" in blocked, blocked
    run(binary, "run", "--", "bash", "collect.sh")
    other, = (p for p in scenario.parent.glob("run.*") if p != scenario)
    data = run(binary, "artifacts", "--builds", "--older-hours", "0", "--apply")
    assert not (other / "output/compiled").exists() and (out / "compiled").exists(), data
    print("Output inventory, forecast, busy files and post-seal changes OK", flush=True)

    reports = project / ".agent-team/hooks.local/informes"
    reports.mkdir(parents=True)
    xml = b'<testsuite tests="1"><testcase name="sample"/></testsuite>'
    (reports / "a.xml").write_bytes(xml)
    (reports / "b.xml").write_bytes(xml)
    (project / "report.sh").write_bytes(b"""set -eu
folder="$PWD/.agent-team/hooks.local/informes"
export HARNESS_TEST_REPORT="$folder/merged.xml"
python3 -I lib/harness/reports.py merge-junit "$folder/a.xml" "$folder/b.xml"
[[ $(python3 -I lib/harness/reports.py junit "$HARNESS_TEST_REPORT") == 2 ]]
HARNESS_GUARD_HOOK_OUTPUT=1 python3 -I lib/harness/supervisor.py --hook "$PWD/.agent-team" true
""")
    run(binary, "run", "--", "bash", "report.sh")
    (reports / "large.log").write_bytes(b"x" * 1048576)
    run(binary, "run", "--", "python3", "-I", "lib/harness/supervisor.py",
        "--hook", ".agent-team", HARNESS_GUARD_HOOK_OUTPUT="1", code=75)
    print("JUnit validation and cumulative hook limit OK", flush=True)

    run("git", "add", "tree.py")
    run("git", "-c", "user.name=Local", "-c", "user.email=ci@example.test",
        "-c", "core.hooksPath=NUL", "commit", "-q", "-m", "Local")
    run("git", "remote", "add", "origin", "https://github.com/example/local.git")
    run("git", "update-ref", "refs/remotes/origin/main", "HEAD")
    sha = run("git", "rev-parse", "HEAD")
    # A local test executable returns a CI result for this exact commit.
    gh = home / "fake.rs"
    gh.write_text('fn main(){println!("{}",r#"[{"headSha":"'+sha+'","headBranch":"main",'
                  '"event":"push","status":"completed","conclusion":"success",'
                  '"databaseId":42}]"#);}', encoding="utf-8")
    subprocess.run(["rustc", gh, "-o", home / "gh.exe"], check=True, timeout=90)
    fake = str(home) + os.pathsep + env["PATH"]
    result = run(binary, "monitor", PATH=fake)
    assert "green" in result, result
    event = project / ".git/harness-monitor" / sha / "event.json"
    assert json.loads(event.read_text())["sha"] == sha
    import msvcrt
    with (event.parent.parent / "monitor.lock").open("r+b") as slot:
        msvcrt.locking(slot.fileno(), msvcrt.LK_NBLCK, 1)
        run(binary, "monitor", PATH=fake, code=1)
    print("Read-only CI queue and SHA check OK", flush=True)


if __name__ == "__main__":
    assert os.name == "nt"
    with tempfile.TemporaryDirectory() as root:
        exercise(Path(sys.argv[1]).with_suffix(".exe").resolve(strict=True), Path(sys.argv[2]).resolve(strict=True),
                 Path(root).resolve())
