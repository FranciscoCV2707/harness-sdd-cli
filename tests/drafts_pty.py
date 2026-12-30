"""Draft missing specs without granting permission to implement.

Run on Linux with the CLI path followed by local SDD and Roblox template roots.
Only disposable worktrees, fake clients and deterministic resource readings.
"""
import json
from pathlib import Path
import shutil
import sys
import tempfile

import batch_pty
from parallel_pty import connect, git, prepare, project

run = batch_pty.run


def save(folder, message):
    git(folder, "add", "-A")
    git(folder, "commit", "-qm", message)


def preview(folder):
    return json.loads(run(folder, "auto", "plan", "--draft", "--json"))


def status(folder):
    return json.loads(run(folder, "auto", "status", "--json"))


def draft(folder, marks, tasks):
    before = (folder / "feature_list.json").read_bytes()
    plan = preview(folder)
    assert {pick["task"] for pick in plan["assignments"]} == tasks, plan
    assert all(pick["mode"] == "spec" for pick in plan["assignments"])
    assert not list(marks.iterdir())
    run(folder, "auto", "draft", "--yes", "--timeout", "60")
    report = status(folder)
    assert report["phase"] == "approval" and not report["work"], report
    assert report["drafts"] == len(tasks) and report["completed"] == 0
    assert (folder / "feature_list.json").read_bytes() == before
    assert not git(folder, "status", "--porcelain")
    for task in tasks:
        path = folder / "specs" / task
        req = (path / "requirements.md").read_text()
        assert "status: draft" in req and "- [ ] Aprobado por humano" in req
        assert all((path / f"{name}.md").is_file() for name in ("design", "tasks", "traceability"))
        assert (marks / f"{task}.draft").is_file()
    assert not preview(folder)["assignments"]
    assert not json.loads(run(folder, "auto", "plan", "--json"))["assignments"]
    # Running draft again must not overwrite any existing file or start a turn.
    run(folder, "auto", "draft", "--yes")
    assert status(folder)["calls"] == report["calls"]
    assert b"Lote autorizado" in batch_pty.decide(folder)


def sdd_case(root, binary, sdd):
    marks, state = prepare(root, binary)
    folder = project(root, sdd, with_specs=False)
    save(folder, "Approved project decisions")
    run(folder, "auto", "setup", "--clients", "claude", "--included-only")
    blocked = preview(folder)
    assert blocked["quotas"]["claude"]["remaining"] is None
    assert not blocked["assignments"] and not list(marks.iterdir())
    connect(folder, state)

    # Client errors must never modify the main checkout or authorize a task.
    for fault in ("approve", "partial"):
        rejected_draft(folder, marks, state, fault)
    draft(folder, marks, {"uno", "dos", "tres", "cuatro"})
    assert not (folder / "app").exists()
    print("SDD unknown quota, invalid drafts, explicit recovery and four human-reviewed drafts OK")


def rejected_draft(folder, marks, state, fault):
    batch_pty.env["FAKE_BAD_DRAFT"] = fault
    run(folder, "auto", "draft", "--workers", "1", "--rounds", "1", "--yes", fail=True)
    del batch_pty.env["FAKE_BAD_DRAFT"]
    work = status(folder)["work"]
    task, = work
    assert work[task]["state"] == "interrupted", work
    directory, = state.glob("sdd-*/auto/" + work[task]["tree"])
    rejected = directory / "specs" / task / "requirements.md"
    if fault == "approve":
        assert "[x]" in rejected.read_text()
    else:
        assert not rejected.with_name("traceability.md").exists()
    assert not (folder / "specs" / task / "requirements.md").exists()
    run(folder, "auto", "recover", task, fail=True)
    assert status(folder)["work"] == work
    run(folder, "auto", "recover", task, "--reviewed")
    assert not status(folder)["work"] and rejected.is_file()
    (marks / f"{task}.draft").unlink()
    assert not git(folder, "status", "--porcelain")


def roblox_case(root, binary, roblox):
    marks, state = prepare(root, binary)
    folder = root / "Jardín"
    run(root, "init", folder, "--source", roblox, "--plan",
        roblox / "examples/plans/cooperativo.json", "--yes")
    report = json.loads(run(folder, "roadmap", "--json"))
    connect(folder, state)
    run(folder, "auto", "plan", "--draft", "--json", fail=True)
    run(folder, "roadmap", "--approve", report["digest"])
    approved = (folder / "game.approval.json").read_bytes()
    # Intercept only the panel in this temporary project. Keep native commands
    # and the template's game design, dependency and human approval checks.
    script = folder / "harness.py"
    script.rename(folder / "native.py")
    script.write_text(
        "import json, runpy, sys\n"
        "if sys.argv[1:] == ['panel', '--json']:\n"
        "    print(json.dumps({'tasks': [], 'resources': {'cores': 8, 'cpu_pct': 8,"
        " 'available_mib': 16384, 'free_gib': 20}}))\n"
        "else:\n    runpy.run_path('native.py', run_name='__main__')\n")
    if not (folder / ".git").exists():
        git(folder, "init", "-q")
    git(folder, "checkout", "-qb", "fixture")
    git(folder, "config", "user.name", "Offline Fixture")
    git(folder, "config", "user.email", "fixture@example.invalid")
    save(folder, "Game with native specs")
    # A new Roblox project already has native drafts. Never rewrite them.
    assert not preview(folder)["assignments"]
    run(folder, "auto", "draft", "--yes")
    assert status(folder)["calls"] == 0 and not list(marks.iterdir())
    # Simulate one wholly missing spec in a disposable checkout. Other tasks
    # must be untouched and design approval must still refer to the same plan.
    task = json.loads((folder / "feature_list.json").read_bytes())[0]["name"]
    (folder / "specs" / task / "requirements.md").unlink()
    partial = preview(folder)
    assert not partial["assignments"] and "parcial" in partial["blocked"][task]
    shutil.rmtree(folder / "specs" / task)
    save(folder, "Fixture with one missing spec")
    draft(folder, marks, {task})
    assert (folder / "game.approval.json").read_bytes() == approved
    print("Roblox native drafts preserved and one missing spec restored before human review OK")


if __name__ == "__main__":
    binary, sdd, roblox = [Path(a).resolve(strict=True) for a in sys.argv[1:]]
    with tempfile.TemporaryDirectory() as tmp:
        sdd_case(Path(tmp), binary, sdd)
    with tempfile.TemporaryDirectory() as tmp:
        roblox_case(Path(tmp), binary, roblox)
