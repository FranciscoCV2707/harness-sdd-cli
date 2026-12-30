"""Exercise both native boards in the disposable projects of contracts.py."""
import json


def exercise(run, app, extra, roblox):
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
    print("Roadmap to native SDD and Roblox boards OK", flush=True)
