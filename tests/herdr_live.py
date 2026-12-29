"""Linux smoke test with an isolated headless Herdr. Never starts an agent."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def main():
    cli, herdr = [Path(arg).resolve(strict=True) for arg in sys.argv[1:]]
    with tempfile.TemporaryDirectory(prefix="sdd-", dir="/tmp") as tmp:
        home = Path(tmp)
        (home / "herdr").mkdir()
        (home / "herdr/config.toml").write_text("onboarding = false\n")
        (home / "bin").mkdir()
        (home / "bin/herdr").symlink_to(herdr)
        env = dict(HOME=tmp, XDG_CONFIG_HOME=tmp, XDG_STATE_HOME=tmp,
                   XDG_RUNTIME_DIR=tmp, SHELL="/bin/bash", TERM="xterm-256color",
                   HERDR_DISABLE_SOUND="1", PATH=f"{tmp}/bin:/usr/bin:/bin")
        repo = home / "app"
        (repo / "scripts").mkdir(parents=True)
        (repo / "scripts/harness").touch()
        (repo / "init.config.sh").touch()
        (repo / "feature_list.json").write_text("[]")
        name = "sdd-test"
        prefix = [herdr, "--session", name]

        def read(cmd):
            return json.loads(subprocess.check_output(
                cmd, cwd=repo, env=env, timeout=20, stdin=subprocess.DEVNULL))

        server = subprocess.Popen([*prefix, "server"], cwd=repo, env=env,
                                  stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
        try:
            deadline = time.monotonic() + 12
            while not (home / f"herdr/sessions/{name}/herdr.sock").is_socket():
                if server.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError("Herdr did not start")
                time.sleep(0.1)
            read([*prefix, "workspace", "create", "--cwd", repo, "--no-focus"])
            entries = read([cli, "herdr", "sessions"])["sessions"]
            assert {"name": name, "running": True} in entries, entries
            state = read([cli, "herdr", "status", "--session", name, "--json"])
            assert state["agents"] == [] and state["blocked"] == 0, state
            event = read([cli, "herdr", "watch", "--session", name, "--count", "1"])
            assert event["source"] == "events" and event["agents"] == [], event
            print("Herdr headless / sessions / snapshot / subscription OK")
        finally:
            if server.poll() is None:
                try:
                    subprocess.run([*prefix, "server", "stop"], cwd=repo, env=env,
                                   stdin=subprocess.DEVNULL, timeout=10, check=False)
                    server.wait(timeout=5)
                finally:
                    if server.poll() is None:
                        server.kill()
                        server.wait()


if __name__ == "__main__":
    main()
