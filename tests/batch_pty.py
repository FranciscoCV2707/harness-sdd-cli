"""Exercise grouped consent on disposable projects. No provider access."""
import json
import os
from pathlib import Path
import pty
import re
import select
import subprocess
import sys
import tempfile
import time


def run(folder, *args, fail=False):
    out = subprocess.run([binary, *args], cwd=folder, env=env, capture_output=True,
                         timeout=60, stdin=subprocess.DEVNULL)
    assert (out.returncode != 0) == fail, (args, out.stdout, out.stderr)
    return out.stdout


def decide(folder, *ids, answer="accept", change=None, fail=False, checkpoint=False):
    pid, fd = pty.fork()
    if not pid:
        os.chdir(folder)
        action = "checkpoint" if checkpoint else "approve"
        os.execve(binary, [binary, "auto", action, *ids], env)
    buf = b""
    sent = False
    try:
        deadline = time.monotonic() + 30
        while select.select([fd], [], [], max(0, deadline - time.monotonic()))[0]:
            try:
                chunk = os.read(fd, 16384)
            except OSError:
                break
            if not chunk:
                break
            buf += chunk
            pattern = (rb"punto de partida local.*s/N" if checkpoint else
                       rb"Escribe AUTORIZAR ([0-9a-f]{12}) AAAA-MM-DD")
            match = re.search(pattern, buf)
            if not sent and match:
                if change:
                    change()
                data = answer
                if answer == "accept":
                    data = b"s" if checkpoint else b"AUTORIZAR " + match[1] + b" 2026-12-22"
                os.write(fd, data + b"\r")
                sent = True
        else:
            os.kill(pid, 9)
            raise AssertionError(buf[-1000:])
    finally:
        os.close(fd)
        _, result = os.waitpid(pid, 0)
    assert (sent or (fail and checkpoint)) and (result != 0) == fail, buf[-1700:]
    return buf


def exercise(root, game):
    folder = root / ("Jardín" if game else "Mi web")
    if game:
        run(root, "init", folder, "--source", roblox, "--plan",
            roblox / "examples/plans/cooperativo.json", "--yes")
        report = json.loads(run(folder, "roadmap", "--json"))
        run(folder, "roadmap", "--approve", report["digest"])
    else:
        run(root, "init", folder, "--source", sdd, "--yes")
        plan = json.loads(run(folder, "roadmap", "--example"))
        plan["features"].append(dict(plan["features"][0], slug="buscar",
                                     depends_on=["crear-tarea"], files=["app/search.py"]))
        (folder / "PLAN.harness.json").write_text(json.dumps(plan), encoding="utf-8")
        run(folder, "roadmap", "--apply", "--yes")
        assert b"**Features completadas**: 0/2" in (folder / "STATUS.md").read_bytes()
        docs = folder / "docs"
        for field in ["product", "stack", "visual-direction"]:
            (docs / (field + ".md")).write_text(
                "---\nharness: " + field + "\nstatus: approved\n---\nDecisión de ejemplo.\n"
                "- [x] Aprobado por humano (fecha: 2026-12-21)\n", encoding="utf-8")
        for row in plan["features"]:
            specs = folder / "specs" / row["slug"]
            specs.mkdir(exist_ok=True)
            (specs / "requirements.md").write_text(
                "---\nstatus: draft # Marcar después de revisar\n---\n- **R1**: Un título válido.\n"
                "- [ ] Aprobado por humano (fecha: ____-__-__)\n", encoding="utf-8")
            for field in ["design", "tasks", "traceability"]:
                (specs / (field + ".md")).write_text("| R1 | pendiente | pendiente |\n")
    board = folder / "feature_list.json"
    before = board.read_bytes()
    names = [r["name"] for r in json.loads(before)]
    specs = folder / "specs" / names[0]
    req = specs / "requirements.md"
    previous = req.read_bytes()
    review = decide(folder, answer=b"")
    assert all(n.encode() in review for n in names) and b"Sin cambios" in review
    decide(folder, answer=b"AUTORIZAR no-valido 2026-12-22", fail=True)
    draft = specs / "tasks.md"
    text = draft.read_bytes()
    decide(folder, change=lambda: draft.write_bytes(text + b"otra tarea"), fail=True)
    draft.write_bytes(text)
    run(folder, "auto", "approve", fail=True)  # no bypass through a pipe
    assert req.read_bytes() == previous and board.read_bytes() == before
    if not game:
        config = folder / "init.config.sh"
        original = config.read_bytes()
        config.write_bytes(original + b'\nAPPROVERS="firma-obligatoria"\n')
        assert b"APPROVERS" in decide(folder, fail=True)
        assert board.read_bytes() == before
        config.write_bytes(original)
    assert b"Lote autorizado" in decide(folder)
    rows = json.loads(board.read_bytes())
    assert all(r["status"] == "spec_ready" for r in rows)
    assert all(b"[x] Aprobado por humano (fecha: 2026-12-22)" in
               (folder / "specs" / n / "requirements.md").read_bytes() for n in names)
    run(folder, "review", "--check", names[0])
    run(folder, "review", "--check", names[1], fail=True)
    # A deliberately narrower authorization supersedes the first one.
    assert b"Lote autorizado" in decide(folder, names[0])
    record, = (Path(env["HARNESS_STATE_DIR"])).glob(
        ("roblox" if game else "sdd") + "-*/autonomy-approval.json")
    assert set(json.loads(record.read_bytes())["tasks"]) == {names[0]}
    print("Grouped review, drift protection and pending dependencies OK", folder.name)
    exercise_checkpoint(folder, game)


def exercise_checkpoint(folder, game):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=folder, env=env, timeout=30).strip()

    assert b"Sin cambios" in decide(folder, checkpoint=True, answer=b"n")
    assert (folder / ".git").exists() == (not game)
    assert b"Proyecto guardado" in decide(folder, checkpoint=True)
    assert git("branch", "--show-current") == b"prueba/harness-auto"
    assert not git("status", "--porcelain") and not git("remote")
    main = git("rev-parse", "main")
    note = folder / "nota.md"
    note.write_text("resumen")
    git("add", "nota.md")
    before = git("diff", "--cached")
    assert b"preparados" in decide(folder, checkpoint=True, fail=True)
    assert git("diff", "--cached") == before
    git("restore", "--staged", "--", "nota.md")
    note.write_text("api_key=test-pass-example")
    assert b"secreto" in decide(folder, checkpoint=True, fail=True)
    note.write_text("cambios")
    decide(folder, checkpoint=True, change=lambda: note.write_text("otro"), fail=True)
    assert git("rev-parse", "HEAD") == main and not git("diff", "--cached")
    assert b"Proyecto guardado" in decide(folder, checkpoint=True)
    assert git("rev-parse", "HEAD") != main and git("rev-parse", "main") == main
    assert not git("status", "--porcelain")
    print("Clean local checkpoints, consent, staged files and privacy OK", folder.name)


if __name__ == "__main__":
    binary, sdd, roblox = [Path(a).resolve(strict=True) for a in sys.argv[1:]]
    with tempfile.TemporaryDirectory() as tmp:
        env = dict(os.environ, HOME=tmp, HARNESS_STATE_DIR=str(Path(tmp) / "state"),
                   PYTHONUTF8="1", GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0")
        (Path(tmp) / ".gitconfig").write_text(
            "[user]\nname = Batch test\nemail = test@example.invalid\n")
        exercise(Path(tmp), False)
        exercise(Path(tmp), True)
