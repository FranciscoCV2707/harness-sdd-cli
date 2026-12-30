"""Run against local checkouts of both upstream projects. No model or account required."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("template", type=Path)
    parser.add_argument("roblox", type=Path)
    args = parser.parse_args()
    if os.name == "nt" and not args.binary.suffix:
        args.binary = args.binary.with_suffix(".exe")
    binary, sdd, roblox = [p.resolve(strict=True) for p in
                           (args.binary, args.template, args.roblox)]
    with tempfile.TemporaryDirectory() as tmp:
        base = Path(tmp)
        env = dict(os.environ, HOME=tmp, PYTHONUTF8="1",
                   GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0",
                   HARNESS_STATE_DIR=str(base / "activity"))

        def run(root, *argv, parsed=False):
            result = subprocess.run([binary, *argv], cwd=root, env=env,
                                    text=True, encoding="utf-8", errors="replace",
                                    stdout=subprocess.PIPE, timeout=420)
            if result.returncode:
                print(result.stdout[-4000:],flush=True)
                result.check_returncode()
            return json.loads(result.stdout) if parsed else result.stdout

        def native(root):
            run(base, "open", root, parsed=True)
            run(root, "audit", parsed=True)
            assert not run(root, "audit", parsed=True)["changed"]
            run(root, "roles", "set", "review", "claude", parsed=True)
            assert run(root, "roles", "list", parsed=True)["review"] == "claude"
            run(root, "goal", "--done", "2", "--tokens", "20000", parsed=True)
            assert run(root, "config", parsed=True)["roles"]["review"] == "claude"
            assert run(root, "stats", parsed=True)["goal"]["tokens"] == 20000
            assert run(root, "terminal", "list", parsed=True) == []

        if os.name == "nt":
            env["USERPROFILE"] = tmp
            # Use Windows system tools alone. Never borrow Python or Git from CI.
            win = Path(env["SYSTEMROOT"])
            env["PATH"] = os.pathsep.join(map(str, (win / "System32", win)))
            env["HARNESS_RUNTIME_DIR"] = str(base / "Harness tools")
            assert not run(base, "deps", "--json", parsed=True)["ready"]
            run(base, "deps", "--install", "--portable", "--yes")
            ready = run(base, "deps", "--json", parsed=True)
            assert ready["ready"] and all(str(base) in ready[k] for k in ("git", "bash", "python")), ready
            assert "Descargando" not in run(base, "deps", "--install", "--portable", "--yes")
            print("Portable Git + Python OK", flush=True)

        version = run(base, "python", "-I", "-c", "import sys; print(sys.platform)").strip()
        assert version == os.sys.platform, version

        app = base / "demo"
        run(base, "init", app, "--source", sdd, "--yes")
        assert run(app, "detect", parsed=True)["adapter"] == "sdd"
        run(app, "status", "--json", parsed=True)
        stats = run(app, "snapshot", parsed=True)
        assert stats["schema"] == 1
        if os.name == "nt":
            assert 0 <= stats["resources"]["cpu_pct"] <= 100
            assert stats["resources"]["ram_available_mib"] > 0
            config = app / "init.config.sh"
            current = config.read_text(encoding="utf-8")
            assert 'TEST_CMD=""' in current
            config.write_bytes(current.replace('TEST_CMD=""', 'TEST_CMD="echo ok > win-test.txt"').encode())
        run(app, "supervise", "check", "--timeout", "300")
        if os.name == "nt":
            assert (app / "win-test.txt").read_text().strip() == "ok"
        assert run(app, "route", parsed=True)["advisory"]
        assert isinstance(run(app, "inbox", parsed=True), list)
        assert run(app, "night", parsed=True)["total"] >= 0
        assert run(app, "history", parsed=True)["summary"]["cycles"] == 1
        assert "facts" in run(app, "factory", "status", "--json", parsed=True)
        assert "slots" in run(app, "resources", parsed=True)
        run(app, "skills", "verify")
        run(app, "team", "plan")
        native(app)
        starter = base / "Inicio Rust"
        source = [] if os.environ.get("TEST_BOOTSTRAP") else ["--source", sdd]
        run(base, "new", starter, "--stack", "rust", *source, "--yes")
        assert (starter / "app/src/main.rs").is_file()
        assert (starter / "ARRANQUE.md").is_file()
        print("SDD OK")

        game = base / "faro"
        run(base, "init", game, "--source", roblox, "--plan",
            roblox / "examples/plans/cooperativo.json", "--yes")
        assert run(game, "detect", parsed=True)["adapter"] == "roblox"
        assert len(run(game, "status", "--json", parsed=True)) == 3
        panel = run(game, "snapshot", parsed=True)
        assert panel["total"] == 3
        if os.sys.platform == "darwin":
            assert panel["resources"]["available_mib"] > 0
            assert 0 <= panel["resources"]["cpu_pct"] <= 100
        assert run(game, "route", parsed=True)["advisory"]
        assert isinstance(run(game, "inbox", parsed=True), list)
        assert run(game, "route", "--native", parsed=True)["assignments"] == []
        assert run(game, "night", parsed=True)["total"] == 3
        assert run(game, "history", parsed=True)["summary"]["cycles"] == 1
        assert run(game, "factory", "status", "--json", parsed=True)["facts"][0]["value"] == 3
        assert "profile" in run(game, "resources", parsed=True)
        run(game, "skills", "audit", parsed=True)
        run(game, "plan", parsed=True)
        assert "RBX-001" in run(game, "brief", "RBX-001")
        assert "tools" in run(game, "team", "doctor", parsed=True)
        native(game)
        detected = run(game, "compilers", "--json", parsed=True)
        assert {r["id"] for r in detected["requirements"]} == {"base", "roblox"}, detected
        if os.name == "nt":
            run(game, "compilers", "--install", "--yes")
            assert run(game, "compilers", "--json", parsed=True)["ready"]
            assert list((game / ".rbx").rglob("rojo.exe"))
            run(game, "supervise", "build", "--timeout", "300")
            place = game / "build" / "game.rbxlx"
            assert place.stat().st_size > 100 and b"<roblox" in place.read_bytes()[:256]
            print("Roblox tools + build/game.rbxlx OK", flush=True)
        extra = base / "FaroDos"
        source = [] if os.environ.get("TEST_BOOTSTRAP") else ["--source", roblox]
        run(base, "new", extra, "--stack", "roblox", *source, "--yes")
        assert run(extra, "detect", parsed=True)["adapter"] == "roblox"
        projects = run(base, "open", "--all", parsed=True)
        assert len(projects) == 4
        if os.environ.get("TEST_BOOTSTRAP"):
            print("SDD + Roblox new from GitHub OK", flush=True)
        print("Roblox OK",flush=True)
        from roadmap_contract import exercise
        exercise(run, app, extra, roblox, binary)


if __name__ == "__main__":
    main()
