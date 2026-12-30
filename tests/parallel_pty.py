"""Exercise four simultaneous headless clients against the real SDD template.

Usage on Linux: python3 tests/parallel_pty.py target/debug/harness /path/to/sdd
No network, existing client installation, token or account is needed.
"""
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

import batch_pty

TASKS = ("uno", "dos", "tres", "cuatro")
CLIENTS = ("codex", "claude", "agy", "opencode")


def prepare(root, binary):
    tools, state, marks = root / "clients", root / "state", root / "marks"
    marks.mkdir()
    tools.mkdir()
    for name in CLIENTS:
        executable = tools / name
        shutil.copyfile(Path(__file__).with_name("parallel_client.py"), executable)
        executable.chmod(0o700)
    # Explicit environment. Never forward a developer's accounts or Go query key.
    batch_pty.binary = binary
    batch_pty.env = {
        "PATH": f"{tools}:/usr/bin:/bin", "HOME": str(root), "PYTHONUTF8": "1",
        "GIT_CONFIG_NOSYSTEM": "1", "GIT_TERMINAL_PROMPT": "0", "LANG": "C.UTF-8",
        "HARNESS_STATE_DIR": str(state), "FAKE_BARRIER": str(marks),
        "FAKE_PRIVATE_TOKEN": "hidden", "OPENAI_API_KEY": "hidden",
        "ANTHROPIC_API_KEY": "hidden", "OPENCODE_GO_API_KEY": "hidden",
        "GOOGLE_API_KEY": "hidden",
    }
    return marks, state


def git(folder, *args):
    return subprocess.check_output(["git", *args], cwd=folder, env=batch_pty.env, timeout=30)


def project(root, sdd, with_specs=True):
    folder = root / "Tareas en paralelo"
    batch_pty.run(root, "init", folder, "--source", sdd, "--yes")
    plan = json.loads(batch_pty.run(folder, "roadmap", "--example"))
    plan["features"] = [
        dict(plan["features"][0], slug=task, goal=f"Mostrar la etiqueta {task} desde una función.",
             files=[f"app/{task}.py", f"app/test_{task}.py"],
             criteria=[{"accept": f"La etiqueta dice exactamente {task}.",
                        "test": f"Comparar el valor devuelto con {task}."}])
        for task in TASKS]
    (folder / "PLAN.harness.json").write_text(json.dumps(plan))
    batch_pty.run(folder, "roadmap", "--apply", "--yes")
    for field in ["product", "stack", "visual-direction"]:
        (folder / f"docs/{field}.md").write_text(
            f"---\nharness: {field}\nstatus: approved\n---\nDecisión para las pruebas.\n"
            "- [x] Aprobado por humano (fecha: 2026-12-21)\n")
    for name in (TASKS if with_specs else ()):
        specs = folder / "specs" / name
        specs.mkdir(exist_ok=True)
        (specs / "requirements.md").write_text(
            f"---\nstatus: draft\n---\n- **R1**: Mostrar la etiqueta {name}.\n"
            "- [ ] Aprobado por humano (fecha: ____-__-__)\n")
        for field in ["design", "tasks", "traceability"]:
            (specs / f"{field}.md").write_text("| R1 | pendiente | pendiente |\n")

    # Keep native verification and approval gates. Fix the resource probe so
    # low-memory and shared CI runners exercise all four slots deterministically.
    script = folder / "scripts/harness"
    original = script.read_text()
    panel = {"schema": 1, "tasks": [], "resources": {
        "can_start": True, "cpu_pct": 5, "limit": 4, "occupied": 0, "cpu_count": 16,
        "ram_available_mib": 16000, "project_free_mib": 24000}}
    script.write_text(
        '#!/usr/bin/env bash\nif [[ "$*" == "status --json" ]]; then\n'
        f"  echo '{json.dumps(panel)}'\n  exit 0\nfi\n" + original)
    config = folder / "init.config.sh"
    command = 'python3 -B -m unittest discover -s app && echo ok >> "$FAKE_BARRIER/suites"'
    config.write_text(config.read_text() + f"\nTEST_CMD='{command}'\n")
    if not (folder / ".git").is_dir():
        git(folder, "init", "-q")
    git(folder, "checkout", "-qb", "fixture")
    git(folder, "config", "user.name", "Offline Fixture")
    git(folder, "config", "user.email", "fixture@example.invalid")
    return folder


def connect(folder, state):
    run = batch_pty.run

    def capture(client, raw):
        subprocess.run([batch_pty.binary, "quota-capture", client], cwd=folder,
                       env=batch_pty.env, input=json.dumps(raw).encode(),
                       check=True, timeout=15)

    run(folder, "auto", "setup", "--clients", ",".join(CLIENTS),
        "--go-model", "opencode-go/fixture", "--included-only")
    reset = int(time.time()) + 3600
    window = {"status": "ok", "percent": 35, "resetsAt": reset}
    capture("opencode", {"usage": dict.fromkeys(("rolling", "weekly", "monthly"), window)})
    capture("claude", {"private": "hidden", "rate_limits": {
        "five_hour": {"used_percentage": 20, "resets_at": reset}}})
    assert b"hidden" not in (state / "quota-claude.json").read_bytes()
    batch_pty.env["FAKE_MAIL"] = "another@example.invalid"
    assert json.loads(run(folder, "auto", "quota", "--json"))["claude"]["remaining"] is None
    del batch_pty.env["FAKE_MAIL"]
    quotas = json.loads(run(folder, "auto", "quota", "--json"))
    assert {k: q["remaining"] for k, q in quotas.items()} == {
        "codex": 88, "claude": 80, "agy": 71, "opencode": 65}, quotas


def exercise(root, binary, sdd):
    marks, state = prepare(root, binary)
    folder = project(root, sdd)
    connect(folder, state)
    run = batch_pty.run
    assert not json.loads(run(folder, "auto", "plan", "--json"))["assignments"]
    assert b"Lote autorizado" in batch_pty.decide(folder)
    git(folder, "add", "-A")
    git(folder, "commit", "-qm", "Approved fixture")
    baseline = git(folder, "rev-parse", "HEAD").strip()
    preview = json.loads(run(folder, "auto", "plan", "--json"))
    assert {p["agent"] for p in preview["assignments"]} == set(CLIENTS), preview
    assert not list(marks.iterdir()), "Preview sent work"

    flags = ["--yes", "--workers", "4", "--rounds", "2", "--timeout", "60"]
    with subprocess.Popen([binary, "auto", "run", *flags], cwd=folder, env=batch_pty.env,
                          stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE) as batch:
        deadline = time.monotonic() + 50
        try:
            while len(list(marks.glob("*.ready"))) < 4 and batch.poll() is None:
                assert time.monotonic() < deadline, "Four concurrent clients never arrived"
                time.sleep(0.05)
            assert batch.poll() is None, batch.communicate()
            run(folder, "auto", "pause")
        finally:
            (marks / "release").touch()
        stdout, stderr = batch.communicate(timeout=90)
        assert batch.returncode == 3, (stdout, stderr)
    paused = json.loads(run(folder, "auto", "status", "--json"))
    assert paused["phase"] == "paused" and paused["calls"] == 4, paused
    assert set(paused["work"]) == set(TASKS)
    assert all(w["state"] == "submitted" for w in paused["work"].values()), paused
    assert not list(marks.glob("*.review")) and git(folder, "rev-parse", "HEAD").strip() == baseline

    # Each fake worker creates its marker exclusively. Re-dispatching a
    # submitted task would fail the second invocation and leave work behind.
    launch = subprocess.run([binary, "auto", "resume", *flags],
                            cwd=folder, env=batch_pty.env, capture_output=True,
                            stdin=subprocess.DEVNULL, timeout=180)
    status = json.loads(run(folder, "auto", "status", "--json"))
    board = json.loads((folder / "feature_list.json").read_bytes())
    assert launch.returncode == 0 and all(row["status"] == "done" for row in board), (
        launch.stdout[-1600:], launch.stderr[-900:], status, list(marks.iterdir()))
    assert len(board) == 4 and not status["work"]
    assert status["calls"] == 8 and status["completed"] == 4 and status["phase"] == "done"
    assert "**Features completadas**: 4/4" in (folder / "STATUS.md").read_text()
    workers = []
    for task in TASKS:
        implementer = json.loads((marks / f"{task}.implement").read_bytes())
        reviewer = json.loads((marks / f"{task}.review").read_bytes())
        assert reviewer["client"] != implementer["client"]
        workers.append(implementer)
        trace = (folder / f"specs/{task}/traceability.md").read_text()
        ref = re.search(r"\| ([0-9a-f]{7,64}) \|", trace)[1]
        git(folder, "merge-base", "--is-ancestor", ref, "HEAD")
        assert (folder / f"app/{task}.py").is_file()
    assert {row["client"] for row in workers} == set(CLIENTS)
    assert len({row["directory"] for row in workers}) == 4
    assert max(row["start"] for row in workers) < min(row["end"] for row in workers)
    assert len((marks / "suites").read_text().splitlines()) >= 5
    assert git(folder, "rev-parse", "HEAD").strip() != baseline
    assert not git(folder, "status", "--porcelain")
    print("Four parallel clients, pause, resume, four independent reviews and all four tasks done")


if __name__ == "__main__":
    binary, sdd = [Path(a).resolve(strict=True) for a in sys.argv[1:]]
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Path(tmp), binary, sdd)
