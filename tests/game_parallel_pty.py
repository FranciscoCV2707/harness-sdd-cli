"""Linux offline E2E with Roblox 25, a local .rbx cache and two fake AI calls.

python3 tests/game_parallel_pty.py target/debug/harness /path/to/roblox /path/to/.rbx

Requires git, python3, rustc and the native Roblox tools prepared by the user.
Runs the original verification twice, in the candidate and after task closure.
"""
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

import batch_pty
import parallel_pty

RUN = "tests/luau/run.luau"
CASE = "tests/luau/uno.luau"
MODULE = "src/shared/Score.luau"
TRACE = "specs/uno/traceability.md"
KEY = "RBX-001-R1"


def exercise(root, binary, template, cache):
    marks, state = parallel_pty.prepare(root, binary)
    clients = root / "clients"
    (clients / "python3").symlink_to(sys.executable)
    rustc = (subprocess.check_output(["rustup", "which", "rustc"], text=True).strip()
             if shutil.which("rustup") else shutil.which("rustc"))
    if rustc:
        (clients / "rustc").symlink_to(rustc)
    batch_pty.env.update(RBX_SKILLS_OFFLINE="1")
    run = batch_pty.run
    git = parallel_pty.git
    plan = json.loads((template / "examples/plans/cooperativo.json").read_bytes())
    plan["features"] = [{
        "slug": "uno", "goal": "Sumar un punto por acierto hasta llegar a tres.",
        "depends_on": [], "files": [MODULE, CASE],
        "criteria": [dict(mode="luau", accept="El contador no puede superar tres puntos.",
                          test="Añadir a dos y a tres, y esperar tres en los dos casos.")]}]
    spec = root / "plan.json"
    spec.write_text(json.dumps(plan))
    folder = root / "Juego local"
    run(root, "init", folder, "--source", template, "--plan", spec, "--yes")
    shutil.copytree(cache, folder / ".rbx")
    report = json.loads(run(folder, "roadmap", "--json"))
    run(folder, "roadmap", "--approve", report["digest"])
    parallel_pty.connect(folder, state)
    assert b"Lote autorizado" in batch_pty.decide(folder)
    git(folder, "init", "-q")
    git(folder, "checkout", "-qb", "fixture")
    git(folder, "config", "user.name", "Offline Fixture")
    git(folder, "config", "user.email", "fixture@example.invalid")
    git(folder, "add", "-A")
    git(folder, "commit", "-qm", "Approved game")
    config = json.loads((folder / "rbx.json").read_bytes())
    assert KEY not in config["tests"]
    before = git(folder, "rev-parse", "HEAD").strip().decode()
    preview = json.loads(run(folder, "auto", "plan", "--json"))
    assert [t["task"] for t in preview["assignments"]] == ["uno"], preview
    assert not list(marks.iterdir())
    print("Approved game. Starting candidate and final checks.", flush=True)
    process = subprocess.run([binary, "auto", "run", "--yes", "--workers", "1", "--rounds", "2"],
                             cwd=folder, env=batch_pty.env, stdin=subprocess.DEVNULL,
                             capture_output=True, timeout=2600)
    state = json.loads(run(folder, "auto", "status", "--json"))
    assert process.returncode == 0, (state, process.stdout[-1400:], process.stderr[-1200:])
    assert state["phase"] == "done" and state["completed"] == 1 and not state["work"], state
    assert state["calls"] == 2
    author, reviewer = [json.loads((marks / f"uno.{stage}").read_bytes())
                        for stage in ("implement", "review")]
    assert author["client"] != reviewer["client"]
    board, = json.loads((folder / "feature_list.json").read_bytes())
    assert board["status"] == "done"
    config["tests"].append(KEY)
    assert json.loads((folder / "rbx.json").read_bytes()) == config
    tap = (folder / "build/tests.tap").read_text().splitlines()
    assert tap[0].startswith("ok 1 - BASE-R1 ") and tap[1].startswith(f"ok 2 - {KEY} ")
    assert tap[-1] == "1..2" and (folder / "build/game.rbxlx").is_file()
    assert (folder / "build/verification.json").is_file()
    sha = git(folder, "rev-parse", "HEAD^").strip().decode()
    assert re.search(rf"\| R1 \| {KEY} \| {sha} \|", (folder / TRACE).read_text())
    changed = git(folder, "diff", "--name-only", before, sha).decode().splitlines()
    assert set(changed) == {CASE, MODULE, TRACE, RUN, "rbx.json"}, changed
    assert not git(folder, "status", "--porcelain")
    assert not git(folder, "remote")
    print("Roblox task, independent review, Luau, build and Git closure OK")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        exercise(Path(directory), *(Path(p).resolve() for p in sys.argv[1:]))
