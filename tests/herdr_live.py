"""Linux smoke test with an isolated headless Herdr. Never starts an agent."""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import select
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

        @contextmanager
        def session():
            server = subprocess.Popen([*prefix, "server"], cwd=repo, env=env,
                                      stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
            try:
                deadline = time.monotonic() + 30
                # A stale socket file can survive server shutdown.
                while server.poll() is None and time.monotonic() < deadline:
                    sessions = read([herdr, "session", "list", "--json"])["sessions"]
                    if any(s["name"] == name and s["running"] for s in sessions):
                        break
                    time.sleep(0.1)
                else:
                    raise RuntimeError("Herdr did not start")
                read([*prefix, "workspace", "create", "--cwd", repo, "--no-focus"])
                yield
            finally:
                if server.poll() is None:
                    try:
                        subprocess.run([*prefix, "server", "stop"], cwd=repo, env=env,
                                       stdin=subprocess.DEVNULL, timeout=15, check=True)
                        server.wait(timeout=10)
                    finally:
                        if server.poll() is None:
                            server.kill()
                            server.wait(timeout=5)

        # Keep one watcher alive through a real shutdown and restart. Read
        # bytes directly so buffered lines never get stranded behind select().
        pending = bytearray()

        def wait_for(predicate, expected, timeout=60):
            deadline = time.monotonic() + timeout
            recent = []
            while (left := deadline - time.monotonic()) > 0:
                if b"\n" not in pending:
                    if not select.select([watcher.stdout], [], [], left)[0]:
                        break
                    chunk = os.read(watcher.stdout.fileno(), 16384)
                    if not chunk:
                        raise AssertionError(("watcher exited", watcher.poll(), recent))
                    pending.extend(chunk)
                    continue
                line, _, rest = pending.partition(b"\n")
                pending[:] = rest
                event = json.loads(line)
                if predicate(event):
                    return event
                recent = (recent + [event])[-4:]
            raise AssertionError(("timed out waiting for " + expected, recent))

        def subscribed(v):
            return v["source"] == "events" and v.get("agents") == [] and v.get("blocked") == 0

        watcher = None
        try:
            with session():
                entries = read([cli, "herdr", "sessions"])["sessions"]
                assert {"name": name, "running": True} in entries, entries
                state = read([cli, "herdr", "status", "--session", name, "--json"])
                assert state["agents"] == [] and state["blocked"] == 0, state
                watcher = subprocess.Popen(
                    [cli, "herdr", "watch", "--session", name, "--interval", "5",
                     "--count", "128"], cwd=repo, env=env, stdin=subprocess.DEVNULL,
                    stdout=subprocess.PIPE, bufsize=0)
                wait_for(subscribed, "first subscription")

            # The server may still answer one final snapshot while stopping.
            loss = wait_for(lambda v: v["source"] == "reconnecting", "disconnect")
            if not loss.get("stale"):
                loss = wait_for(lambda v: v.get("stale"), "stale snapshot")
            assert "agents" not in loss and "blocked" not in loss, loss
            with session():
                # A periodic snapshot alone is insufficient proof of reconnection.
                wait_for(subscribed, "new subscription after restart", timeout=90)
            print("Herdr headless / sessions / snapshot / loss / resubscription OK")
        finally:
            if watcher is not None:
                if watcher.poll() is None:
                    watcher.terminate()
                    try:
                        watcher.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        watcher.kill()
                        watcher.wait(timeout=5)
                watcher.stdout.close()


if __name__ == "__main__":
    main()
