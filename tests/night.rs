//! End-to-end checks with simulated native coordinators. No client is started.
use serde_json::{json, Value};
use std::fs;
use std::process::{Command, Output};
use tempfile::TempDir;

const DISPATCH: &[&str] = &["night", "--dispatch", "--included"];

struct Lab(TempDir);

impl Lab {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let lab = Self(temp);
        fs::create_dir(lab.0.path().join("project")).unwrap();
        lab.write(
            "feature_list.json",
            json!([{
                "name":"motor", "external_id":"RBX-001", "status":"spec_ready",
                "files_affected":["src/server/Motor.luau"], "description":"private-fixture-text"
            }])
            .to_string(),
        );
        lab
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        let path = self.0.path().join("project").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_harness"))
            .current_dir(self.0.path().join("project"))
            .env("HARNESS_STATE_DIR", self.0.path().join("state"))
            .env("HARNESS_SPEND_POLICY", "external")
            .env("OPENAI_API_KEY", "not-a-provider-key")
            .env("CARGO_BUILD_JOBS", "42")
            .env("RUST_TEST_THREADS", "42")
            .args(args)
            .output()
            .unwrap()
    }

    fn expect(&self, args: &[&str], code: i32) -> Output {
        let out = self.run(args);
        assert_eq!(out.status.code(), Some(code), "{args:?} {out:?}");
        out
    }

    fn calls(&self) -> String {
        fs::read_to_string(self.0.path().join("project/calls.log"))
            .unwrap_or_default()
            .replace("\r\n", "\n")
    }

    fn roblox(&self, snapshot: Value) {
        self.write("tools/rbx/placeholder", "");
        self.write("panel.json", snapshot.to_string());
        self.write(
            "harness.py",
            r#"
import json, os, sys
from pathlib import Path
args = sys.argv[1:]
assert os.getenv("HARNESS_SPEND_POLICY") == "subscription"
assert "OPENAI_API_KEY" not in os.environ
if args == ["panel", "--json"]:
    print(Path("panel.json").read_text(encoding="utf-8"))
    sys.exit(0)
with open("calls.log", "a", encoding="utf-8") as log:
    print(*args, file=log)
if args == ["check"]:
    Path("jobs.log").write_text(os.environ["CARGO_BUILD_JOBS"] + "/" + os.environ["RUST_TEST_THREADS"])
    if Path("revoke").exists():
        data=json.loads(Path("panel.json").read_text(encoding="utf-8"))
        data["agents"][0]["state"]="unknown"
        Path("panel.json").write_text(json.dumps(data), encoding="utf-8")
    sys.exit(31 if Path("fail").exists() else 0)
preview = ["crew", "start", "--workers", "1", "--first", "codex", "--budget", "16000", "--direct"]
if args == preview:
    job = "RBX-003-01" if Path("other").exists() else "RBX-001-01"
    print(json.dumps({"mode":"preview","agents":["codex"], "jobs":[job]}))
elif args == preview + ["--execute"]:
    slug="unexpected" if Path("wrong").exists() else "motor"
    print(json.dumps({"status":"proposed","agent":"codex","id":"RBX-001-01","slug":slug}))
else:
    sys.exit(92)
"#,
        );
    }
}

fn panel() -> Value {
    json!({
        "plan":{"approved":true,"applied":true,"ready":true},
        "resources":{"cores":8,"cpu_pct":15,"available_mib":4500,"free_gib":10},
        "billing":{"pending":0,"reserved_tokens":0,"confirmed_tokens":0},
        "agents":[{"agent":"codex","source":"manual","state":"included","left":80},
                  {"agent":"claude","source":"manual","state":"included","left":80}],
        "warnings":[],
        "tasks":[{"id":"RBX-001","agent":"-","task":"motor","state":"spec_ready"}]
    })
}

#[test]
fn watch_records_a_sample_without_spending_or_running_checks() {
    let lab = Lab::new();
    lab.roblox(panel());
    let out = lab.expect(&["night"], 0);
    assert!(serde_json::from_slice::<Value>(&out.stdout)
        .unwrap()
        .is_object());
    let history = lab.expect(&["history"], 0);
    let log: Value = serde_json::from_slice(&history.stdout).unwrap();
    assert_eq!(log["samples"].as_array().unwrap().len(), 1);
    assert!(!log.to_string().contains("private-fixture-text"));
    assert!(lab.calls().is_empty());
}

#[test]
fn checked_work_limits_jobs_and_returns_the_native_exit_code() {
    let lab = Lab::new();
    lab.roblox(panel());
    lab.expect(&["night", "--check"], 0);
    let jobs = fs::read_to_string(lab.0.path().join("project/jobs.log")).unwrap();
    assert_eq!(jobs, "2/2");
    assert_eq!(lab.calls(), "check\n");
    let failed = Lab::new();
    failed.roblox(panel());
    failed.write("fail", "");
    failed.expect(&["night", "--check"], 31);
    assert_eq!(failed.calls(), "check\n");
}

#[test]
fn missing_hardware_data_defers_a_local_check() {
    let lab = Lab::new();
    let mut snapshot = panel();
    snapshot["resources"]["available_mib"] = Value::Null;
    lab.roblox(snapshot);
    lab.expect(&["night", "--check"], 3);
    assert!(lab.calls().is_empty());
}

#[test]
fn dispatch_requires_confirmation_quota_approval_and_clear_inbox() {
    let lab = Lab::new();
    lab.roblox(panel());
    assert!(!lab.run(&["night", "--dispatch"]).status.success());
    assert!(lab.calls().is_empty());
    for (pointer, value) in [
        ("/agents/0/state", json!("unknown")),
        ("/agents/1/state", json!("unknown")),
        ("/plan/approved", json!(false)),
        ("/resources/available_mib", json!(300)),
        ("/billing/pending", json!(1)),
        ("/billing/reserved_tokens", json!(500)),
        ("/warnings", json!(["Revisar pruebas"])),
        ("/tasks/0/state", json!("pausa")),
    ] {
        let lab = Lab::new();
        let mut snapshot = panel();
        *snapshot.pointer_mut(pointer).unwrap() = value;
        lab.roblox(snapshot);
        let out = lab.run(DISPATCH);
        assert_eq!(out.status.code(), Some(3), "{pointer} {out:?}");
        assert!(!lab.calls().contains("--execute"), "{pointer}");
    }
}

#[test]
fn crew_rejects_a_different_job_and_does_not_repeat_a_dispatch() {
    let mismatch = Lab::new();
    mismatch.roblox(panel());
    mismatch.write("other", "");
    mismatch.expect(DISPATCH, 3);
    assert!(!mismatch.calls().contains("--execute"));

    let lab = Lab::new();
    lab.roblox(panel());
    lab.expect(DISPATCH, 0);
    let preview = "crew start --workers 1 --first codex --budget 16000 --direct";
    assert_eq!(lab.calls(), format!("{preview}\n{preview} --execute\n"));
    lab.expect(DISPATCH, 3);
    assert_eq!(lab.calls().matches("--execute").count(), 1);
}

#[test]
fn concurrent_watchers_never_issue_two_executions() {
    let lab = Lab::new();
    lab.roblox(panel());
    std::thread::scope(|scope| {
        let one = scope.spawn(|| lab.run(DISPATCH));
        let other = lab.run(DISPATCH);
        let first = one.join().unwrap();
        assert_ne!(
            first.status.success(),
            other.status.success(),
            "{first:?} {other:?}"
        );
    });
    assert_eq!(lab.calls().matches("--execute").count(), 1);
}

#[cfg(unix)]
#[test]
fn sdd_starts_only_the_selected_implementation_once() {
    let lab = Lab::new();
    lab.write("init.config.sh", "");
    lab.write(
        "snapshot.json",
        json!({
            "schema":1,"tasks":[],"billing":{"pending":0,"reserved_tokens":0},
            "resources":{"cpu_count":8,"ram_available_mib":8192,"project_free_mib":16384,
                "limit":2,"occupied":0,"load_1m":0.5,"can_start":true},
            "subscriptions":{"codex":{"declared":"incluida","observation":"current",
                "blocked":false,"windows":[{"remaining_percent":85}]}}
        })
        .to_string(),
    );
    lab.write(
        "scripts/harness",
        r#"set -eu
[ "$HARNESS_SPEND_POLICY" = subscription ]
[ -z "${OPENAI_API_KEY+x}" ]
if [ "$*" = "status --json" ]; then cat snapshot.json; exit 0; fi
echo "$*" >>calls.log
if [ "$*" = "context motor implementer --budget 3000" ]; then echo "contexto"; exit 0; fi
[ "$*" = "team query motor codex" ]
grep -q contexto
echo propuesta
"#,
    );
    lab.expect(DISPATCH, 0);
    lab.expect(DISPATCH, 3);
    assert_eq!(
        lab.calls(),
        "context motor implementer --budget 3000\nteam query motor codex\n"
    );
    assert_eq!(lab.expect(&["proposal", "motor"], 0).stdout, b"propuesta\n");
}

#[test]
fn corrupt_history_cannot_be_treated_as_permission_to_retry() {
    let lab = Lab::new();
    lab.roblox(panel());
    lab.expect(DISPATCH, 0);
    let state = fs::read_dir(lab.0.path().join("state"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("activity.json");
    assert!(state.is_file());
    fs::write(&state, br#"{"schema":1,"starts":"#).unwrap();
    assert!(!lab.run(DISPATCH).status.success());
    assert_eq!(lab.calls().matches("--execute").count(), 1);
}

#[test]
fn changing_quota_during_a_check_stops_dispatch() {
    let lab = Lab::new();
    lab.roblox(panel());
    lab.write("revoke", "");
    lab.expect(&["night", "--check", "--dispatch", "--included"], 3);
    assert_eq!(lab.calls(), "check\n");
}

#[test]
fn an_unexpected_confirmation_blocks_retries_until_reviewed() {
    let lab = Lab::new();
    lab.roblox(panel());
    lab.write("wrong", "");
    assert!(!lab.run(DISPATCH).status.success());
    let history = || serde_json::from_slice::<Value>(&lab.expect(&["history"], 0).stdout).unwrap();
    assert_eq!(history()["starts"]["motor"]["state"], "uncertain");
    assert!(!lab.run(&["history", "--clear", "motor"]).status.success());
    lab.expect(DISPATCH, 3);
    lab.expect(&["history", "--clear", "motor", "--reviewed"], 0);
    assert_eq!(history()["starts"], json!({}));
    assert_eq!(lab.calls().matches("--execute").count(), 1);
}

#[test]
fn failed_check_is_visible_in_openfactory_without_rerunning_the_harness() {
    let lab = Lab::new();
    lab.roblox(panel());
    lab.write("fail", "");
    lab.expect(&["night", "--check"], 31);
    let output = lab.expect(&["factory", "status", "--json"], 0);
    let status: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(status["facts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["id"] == "check-exit" && f["value"] == 31));
    assert_eq!(status["needs"][0]["closed"], true);
    assert_eq!(lab.calls(), "check\n");
}

#[test]
fn preferences_do_not_override_quota_and_handoffs_never_submit() {
    let lab = Lab::new();
    lab.roblox(panel());
    lab.expect(&["roles", "set", "implement", "claude"], 0);
    let route =
        || serde_json::from_slice::<Value>(&lab.expect(&["route", "--native"], 0).stdout).unwrap();
    assert_eq!(route()["assignments"][0]["agent"], "claude");
    let mut v = panel();
    v["agents"][1]["left"] = json!(4);
    lab.roblox(v);
    assert_eq!(route()["assignments"][0]["agent"], "codex");
    let transfer: Value = serde_json::from_slice(
        &lab.expect(&["handoff", "motor", "--from", "claude"], 0)
            .stdout,
    )
    .unwrap();
    assert_eq!(transfer["submitted"], false);
    assert_eq!(transfer["to"], "codex");
    assert!(!transfer.to_string().contains("private-fixture-text"));
    lab.expect(&["roles", "set", "test", "kilo"], 1);
    lab.expect(&["roles", "clear", "implement"], 0);
    assert!(lab.calls().is_empty());
}
#[test]
fn native_audit_checks_and_limits_only_local_retries() {
    let lab = Lab::new();
    lab.roblox(panel());
    lab.write("fail", "");
    let result = lab.expect(&["night", "--audit", "--check", "--retries", "1"], 31);
    let sample: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(sample["audit"]["meets"], true);
    assert_eq!(sample["retries"], 1);
    assert_eq!(lab.calls(), "check\ncheck\n");
    assert!(!lab
        .run(&["night", "--retries", "4", "--check"])
        .status
        .success());
}
#[test]
fn code_change_during_check_invalidates_success_even_if_quota_remains() {
    let lab = Lab::new();
    lab.roblox(panel());
    let file = lab.0.path().join("project/harness.py");
    let source = fs::read_to_string(&file).unwrap().replace(
        "if Path(\"revoke\").exists():",
        "Path('new.rs').write_text('fn main(){}')\n    if Path(\"revoke\").exists():",
    );
    fs::write(file, source).unwrap();
    let out = lab.expect(&["night", "--check", "--dispatch", "--included"], 3);
    let sample: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(sample["invalidated_check"], 0);
    assert!(sample["check"].is_null());
    assert_eq!(lab.calls(), "check\n");
}
