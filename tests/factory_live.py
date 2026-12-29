"""Exercise both directions of the OpenFactory integration with no user accounts."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("openfactory_cli", type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    script = args.openfactory_cli.resolve(strict=True)
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        state = home / ".openfactory"
        registry = state / "factories"
        registry.mkdir(parents=True)
        env = dict(PATH=os.environ["PATH"], HOME=tmp, USERPROFILE=tmp,
                   HARNESS_OPENFACTORY_CLI=str(script), OPENFACTORY_HOME=str(state),
                   GIT_CONFIG_NOSYSTEM="1", GIT_TERMINAL_PROMPT="0")

        def run(folder, *cmd, code=0):
            result = subprocess.run(cmd, cwd=folder, env=env, text=True, encoding="utf-8",
                                    stdin=subprocess.DEVNULL, capture_output=True, timeout=90)
            assert result.returncode == code, (cmd, result.returncode, result.stderr)
            return json.loads(result.stdout)

        for kind in ["sdd", "roblox"]:
            root = home / ("Demo " + kind)
            if kind == "sdd":
                (root / "scripts").mkdir(parents=True)
                (root / "init.config.sh").touch()
                (root / "scripts/harness").write_text("touch ran\n", encoding="utf-8")
            else:
                (root / "tools/rbx").mkdir(parents=True)
                (root / "harness.py").write_text("open('ran','w')\n", encoding="utf-8")
            rows = [{"name": "task", "status": "in_progress"}]
            (root / "feature_list.json").write_text(json.dumps(rows), encoding="utf-8")
            rule = dict(title="Concurrent tasks", max=0, why="Review capacity")
            (root / ".openfactory.json").write_text(
                json.dumps({"watch": {"working": rule}}), encoding="utf-8")
            cmd = [binary, "factory"]
            config = run(root, *cmd, "config")
            assert run(root, *cmd, "register", kind)["created"]
            assert not run(root, *cmd, "register", kind)["created"]
            saved = json.loads((registry / (kind + ".json")).read_text(encoding="utf-8"))
            assert saved["status"] == config["status"]
            data = run(root, *cmd, "status", "--json")
            assert data["working"][0]["what"] == "task"
            (root / "facts.json").write_text(json.dumps(data), encoding="utf-8")
            watch = run(root, *cmd, "watch", "--facts", "facts.json", "--json", code=1)
            assert watch["rows"][0]["state"] == "over"
            assert "rows" in run(root, *cmd, "audit", "--json")
            assert "history" in run(root, *cmd, "report", "--json")
            assert "pace" in run(root, *cmd, "pace", "--json")
            assert not (root / "ran").exists()

        # OpenFactory itself must run each callback and understand its metrics.
        result = run(home, "node", script, "open", "--json")
        assert len(result["factories"]) == 2
        for item in result["factories"]:
            assert not item["problems"], item["problems"]
            assert item["numbers"][0]["state"] == "over"
            assert item["working"][0]["what"] == "task"
            assert not (Path(item["folder"]) / "ran").exists()
        print(f"OpenFactory {result['tool']} OK · SDD + Roblox")


if __name__ == "__main__":
    main()
