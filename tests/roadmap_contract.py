"""Exercise both native boards in the disposable projects of contracts.py."""
import json
import os
import sys


def exercise(run, app, extra, roblox, binary=None):
    for folder in [app, extra]:
        proposal = folder / "PLAN.harness.json"
        assert not proposal.exists()
        example = run(folder, "roadmap", "--example", parsed=True)
        if folder == extra:
            # Use a multi-task plan from the upstream fixtures, including dependencies.
            example = json.loads((roblox / "examples/plans/cooperativo.json").read_bytes())
        proposal.write_bytes(json.dumps(example, ensure_ascii=False).encode("utf-8"))
        preview = run(folder, "roadmap", "--json", parsed=True)
        assert not preview["applied"] and not preview["approved"]
        assert not run(folder, "board", "--json", parsed=True)
        applied = run(folder, "roadmap", "--apply", "--yes", "--json", parsed=True)
        assert applied["applied"] and not applied["approved"]
        rows = run(folder, "board", "--json", parsed=True)
        assert [r["name"] for r in rows] == preview["new"]
        assert all(r["status"] == "pending" for r in rows)
        assert not run(folder, "roadmap", "--apply", "--yes", "--json", parsed=True)["new"]
        if folder == app:
            # Read the task through the actual SDD scripts, not just the CLI parser.
            run(app, "team", "plan")
            snapshot = run(app, "snapshot", parsed=True)
            assert snapshot["features"]["pending"] == len(rows)
        else:
            status = run(folder, "plan", parsed=True)
            assert status["applied"] and not status["approved"] and status["digest"] == applied["digest"]
            assert (folder / "specs" / rows[0]["name"] / "requirements.md").is_file()
            assert not (folder / "game.approval.json").exists()
            # Simulate the distinct human decision only in this temporary fixture.
            approved = run(folder, "roadmap", "--approve", status["digest"], "--json", parsed=True)
            assert approved["approved"] and run(folder, "plan", parsed=True)["approved"]
            assert run(folder, "board", "--json", parsed=True) == rows
        assert "harness review" in run(folder, "review")
        assert run(folder, "board", "--json", parsed=True) == rows
        if binary:
            _review(run, binary, folder, folder == app, rows)
    print("Roadmap to native SDD and Roblox boards OK", flush=True)


def _dialogue(binary, folder, response):
    """Exercise the same foreground tty as a person, only in a temporary project."""
    import pty
    import select
    import time

    child, fd = pty.fork()
    if not child:
        os.chdir(folder)
        os.environ.update(HOME=str(folder.parent), PYTHONUTF8="1",
                          GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0",
                          HARNESS_STATE_DIR=str(folder.parent / "activity"))
        os.execv(binary, [binary, "review"])

    output = b""
    prompts = [(b"de tarea o Intro", b"1\n"), (b"Intro cancela.", response + b"\n")]
    try:
        deadline = time.monotonic() + 20
        while select.select([fd], [], [], max(0, deadline - time.monotonic()))[0]:
            try:
                block = os.read(fd, 4096)
            except OSError:  # Linux closes a PTY with EIO upon exit.
                break
            if not block:
                break
            output += block
            if prompts and prompts[0][0] in output:
                os.write(fd, prompts.pop(0)[1])
        else:
            os.kill(child, 9)
            raise AssertionError(output)
    finally:
        os.close(fd)
        _, code = os.waitpid(child, 0)
    assert not prompts, output
    return code, output


def _review(run, binary, folder, sdd, rows):
    slug = rows[0]["name"]
    specs = folder / "specs" / slug
    req = specs / "requirements.md"
    stamp = "- [x] Aprobado por humano (fecha: 2026-01-02)"
    if sdd:
        specs.mkdir(exist_ok=True)
        req.write_text(f"---\nfeature: {slug}\nstatus: approved\n---\n"
                       f"- **R1**: Un título vacío no crea una tarea.\n\n{stamp}\n", encoding="utf-8")
        for filename in ["design", "tasks", "traceability"]:
            (specs / f"{filename}.md").write_text(f"| R1 | {slug}-R1 | pendiente |\n", encoding="utf-8")
        (folder / "docs/product.md").write_text(
            f"---\nharness: product\nstatus: approved\n---\nLista de tareas.\n\n{stamp}\n", encoding="utf-8")
        (folder / "docs/stack.md").write_text(
            f"---\nstatus: approved\n---\nPython.\n\n{stamp}\n", encoding="utf-8")
        (folder / "docs/visual-direction.md").write_text(
            f"---\nharness: visual-direction\nstatus: not-applicable\n---\nSin interfaz.\n\n{stamp}\n", encoding="utf-8")
    else:
        req.write_text(req.read_text(encoding="utf-8").replace("status: draft", "status: approved")
                       .replace("- [ ] Aprobado por humano (fecha: ____-__-__)", stamp), encoding="utf-8")

    decision = req.read_bytes()
    before = (folder / "feature_list.json").read_bytes()
    if not sys.platform.startswith("linux"):
        # Pre-approved fixture. PTY approval/cancellation is exercised below on Linux.
        ready = [dict(rows[0], status="spec_ready"), *rows[1:]]
        (folder / "feature_list.json").write_bytes(json.dumps(ready).encode())
    else:
        code, trace = _dialogue(binary, folder, b"")
        assert code == 0 and b"sin cambios" in trace, trace
        assert (folder / "feature_list.json").read_bytes() == before
        accept = f"HABILITAR {slug}".encode("ascii")
        if sdd:
            config = folder / "init.config.sh"
            initial = config.read_bytes()
            config.write_bytes(initial + b'\nAPPROVERS="firma-requerida"\n')
            code, trace = _dialogue(binary, folder, accept)
            assert code != 0 and b"APPROVERS" in trace, trace
            assert (folder / "feature_list.json").read_bytes() == before
            config.write_bytes(initial)
        code, trace = _dialogue(binary, folder, accept)
        assert code == 0 and b"Tarea preparada" in trace, trace
    assert "controles verificados" in run(folder, "review", "--check", slug)
    assert req.read_bytes() == decision
    after = run(folder, "board", "--json", parsed=True)
    assert after[0]["status"] == "spec_ready" and after[1:] == rows[1:]
    print(f"Guided specification review for {folder.name} OK", flush=True)
