#!/usr/bin/env python3
"""Local executable copied under each provider name by parallel_pty.py."""
import datetime
import json
import os
from pathlib import Path
import re
import sys
import time


def emit(message):
    print(json.dumps(message), flush=True)


def write_draft(task):
    folder = Path("specs") / task
    folder.mkdir(parents=True, exist_ok=True)
    board = json.loads(Path("feature_list.json").read_bytes())
    row = next(row for row in board if row["name"] == task)
    fields = ("requirements", "design", "tasks", "traceability")
    req, design, tasks, trace = fields
    docs = {field: [f"---\nfeature: {task}\nstatus: draft\n---\n"] for field in fields}
    docs[design].append(row["description"])
    for i, criterion in enumerate(row["acceptance_criteria"], start=1):
        docs[req].append(f"- **R{i}**: {criterion}")
        test = row.get("external_id", task) + f"-R{i}"
        docs[tasks].append(f"- [ ] {test} · {criterion}")
        docs[trace].append(f"| R{i} | {test} | pendiente |")
    if os.getenv("FAKE_BAD_DRAFT") == "approve":
        docs[req].append("- [x] Aprobado por humano (fecha: 2026-12-01)")
    else:
        docs[req].append("- [ ] Aprobado por humano (fecha: ____-__-__)")
    if os.getenv("FAKE_BAD_DRAFT") == "partial":
        del docs[trace]
    for name, lines in docs.items():
        with (folder / f"{name}.md").open("x") as out:
            out.write("\n".join(lines) + "\n")


def main():
    name = Path(sys.argv[0]).name
    args = sys.argv[1:]
    assert name in {"codex", "claude", "agy", "opencode"}
    assert not any(os.getenv(k) for k in (
        "OPENAI_API_KEY", "ANTHROPIC_API_KEY", "GOOGLE_API_KEY",
        "HARNESS_GO_USAGE_KEY", "OPENCODE_GO_API_KEY"))
    reset = int(time.time()) + 3600
    if name == "codex" and args == ["login", "status"]:
        print("Logged in using ChatGPT", file=sys.stderr)
        return
    if name == "codex" and args[0] == "app-server":
        assert json.loads(input())["method"] == "initialize"
        emit({"id": 1, "result": {}})
        assert json.loads(input())["method"] == "initialized"
        assert json.loads(input())["method"] == "account/rateLimits/read"
        emit({"method": "notification"})
        window = {"primary": {"usedPercent": 5, "resetsAt": reset},
                  "secondary": {"usedPercent": 12, "resetsAt": reset + 500}}
        emit({"id": 2, "result": {"rateLimits": window}})
        return
    if name == "claude" and args == ["auth", "status", "--json"]:
        emit({"loggedIn": True, "authMethod": "claude.ai", "apiProvider": "firstParty",
              "email": os.getenv("FAKE_MAIL", "hidden@example.invalid")})
        return
    if name == "agy" and args == ["login", "--status"]:
        print("Signed in")
        return
    if name == "agy" and args == ["usage", "--json"]:
        until = datetime.datetime.fromtimestamp(reset, datetime.timezone.utc).isoformat()
        group = {"name": "Gemini Models", "buckets": [
            {"window": "5h", "remaining_fraction": 1.0},
            {"window": "weekly", "remaining_fraction": 0.71, "reset_time": until}]}
        emit({"status": "SUCCESS", "command": {"data": {"groups": [group]}}})
        return
    if name == "opencode" and args == ["auth", "list"]:
        print("OpenCode Go api")
        return
    if name == "opencode" and args == ["--version"]:
        print("2.1.2")
        return

    prompt = args[-1]
    review = prompt.startswith("REVIEW ONLY")
    draft = prompt.startswith("SPEC DRAFT")
    assert draft or review or prompt.startswith("IMPLEMENT")
    task = re.search(r"^TAREA=([a-z0-9-]+)$", prompt, re.M)[1]
    assert draft or task in {"uno", "dos", "tres", "cuatro"}
    assert not os.getenv("FAKE_PRIVATE_TOKEN")
    assert not set(args) & {"--dangerously-skip-permissions", "--dangerously-bypass-approvals-and-sandbox",
                            "--auto", "--yolo", "--force"}
    if name == "codex":
        assert args[0] == "exec" and 'forced_login_method="chatgpt"' in args
        assert args[args.index("--sandbox") + 1] == ("read-only" if review else "workspace-write")
    elif name == "claude":
        assert "-p" in args and "stream-json" in args
        assert "Bash" not in args[args.index("--tools") + 1]
    elif name == "agy":
        assert "-p" in args and args[args.index("--model") + 1].startswith("gemini-")
    else:
        assert args[0] == "run" and "--standalone" in args
        assert args[args.index("--model") + 1] == "opencode-go/fixture"
        assert args[args.index("--agent") + 1] == ("plan" if review else "build")

    marks = Path(os.environ["FAKE_BARRIER"])
    record = {"client": name, "pid": os.getpid(), "directory": str(Path.cwd()),
              "start": time.monotonic_ns()}
    module = Path(f"app/{task}.py")
    test = Path(f"app/test_{task}.py")
    trace = Path(f"specs/{task}/traceability.md")
    if draft:
        stage = "draft"
        verdict = "Draft ready"
        write_draft(task)
    elif Path("game.plan.json").exists():
        module = Path("src/shared/Score.luau")
        test = Path(f"tests/luau/{task}.luau")
        assert "RBX-001-R1" not in json.loads(Path("rbx.json").read_bytes())["tests"]
        if review:
            assert module.is_file() and test.is_file() and "HEAD" in trace.read_text()
            verdict, stage = "HARNESS_REVIEW_OK", "review"
        else:
            module.write_text(
                "--!strict\nlocal Score = {}\n\n"
                "function Score.add(current: number): number\n"
                "\treturn math.min(3, current + 1)\nend\n\nreturn Score\n")
            test.write_text(
                '--!strict\nlocal Score = require("../../src/shared/Score")\n\n'
                "return {\n\tR1 = function(): boolean\n"
                '\t\tassert(Score.add(2) == 3, "Score did not increase")\n'
                '\t\tassert(Score.add(3) == 3, "Score exceeded the limit")\n'
                "\t\treturn true\n\tend,\n}\n")
            trace.write_text("| R1 | RBX-001-R1 | HEAD |\n")
            verdict, stage = "Changes ready", "implement"
    elif review:
        assert module.is_file() and test.is_file() and "HEAD" in trace.read_text()
        verdict = "HARNESS_REVIEW_OK"
        stage = "review"
    else:
        # No client may finish its task until all four are alive.
        (marks / f"{task}.ready").touch(exist_ok=False)
        deadline = time.monotonic() + 25
        while not (marks / "release").exists():
            assert time.monotonic() < deadline, "Workers were launched sequentially"
            time.sleep(0.04)
        module.parent.mkdir(exist_ok=True)
        module.write_text(f'def label():\n    return "{task}"\n')
        test.write_text(
            f"import unittest\nfrom {task} import label\n\n"
            f"class Labels(unittest.TestCase):\n    def test_{task}(self):\n"
            f"        self.assertEqual(label(), '{task}')\n")
        trace.write_text(f"| R1 | {test}::test_{task} | HEAD |\n")
        verdict = "Changes ready"
        stage = "implement"
    record["end"] = time.monotonic_ns()
    with (marks / f"{task}.{stage}").open("x") as out:
        json.dump(record, out)

    if name == "claude":
        info = {"status": "allowed", "isUsingOverage": False, "unifiedWindows": {
            "five_hour": {"status": "allowed", "utilization": 0.25, "resetsAt": reset}}}
        emit({"type": "rate_limit_event", "rate_limit_info": info})
        emit({"type": "result", "is_error": False, "subtype": "success", "result": verdict})
    elif name == "opencode":
        emit({"type": "text", "part": {"type": "text", "text": verdict}})
    else:
        print(verdict)


if __name__ == "__main__":
    main()
