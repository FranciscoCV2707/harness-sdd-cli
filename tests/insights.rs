//! All samples are local fixtures. An audit must not run either launcher.
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
use tempfile::TempDir;

struct Lab(TempDir);

impl Lab {
    fn new(roblox: bool) -> Self {
        let lab = Self(tempfile::tempdir().unwrap());
        if roblox {
            lab.write("tools/rbx/placeholder", "");
            lab.write("harness.py", "raise Exception('do not launch')");
        } else {
            lab.write("init.config.sh", "exit 99");
            lab.write("scripts/harness", "exit 99");
        }
        lab.write(
            "feature_list.json",
            r#"[{"name":"engine","status":"pending"}]"#,
        );
        lab
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join("app").join(name)
    }
    fn write(&self, name: &str, data: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_harness"))
            .current_dir(self.path(""))
            .env("HARNESS_STATE_DIR", self.0.path().join("state"))
            .args(args)
            .output()
            .unwrap()
    }
    fn read(&self, args: &[&str]) -> Value {
        let out = self.run(args);
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn git(&self, args: &[&str]) {
        let out = Command::new("git")
            .current_dir(self.path(""))
            .args([
                "-c",
                "user.name=Lab",
                "-c",
                "user.email=lab@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    }
    fn bill(&self, id: &str, input: u64) {
        let value = json!({"client":"codex","provider":"openai","model":"local",
            "basis":"included","cost_micro_usd":0,"input_tokens":input,"output_tokens":3,
            "receipt_hash":"a".repeat(64),"round_id":id});
        self.write(
            &format!(".agent-team/usage/{id}/billed.json"),
            &value.to_string(),
        );
    }
}
const LEDGER: &str = ".agent-team/usage/rounds.tsv";
const ONE: &str = "round.A\t2026-12-01\tengine\timplementer\tcodex\t10\t0\n";
const TWO: &str = "round.B\t2026-12-02\tengine\treviewer\tcodex\t20\t0\n";

#[test]
fn git_detects_edits_even_with_same_name_and_length_and_no_commit() {
    let lab = Lab::new(false);
    lab.write(".gitignore", "cache/\n");
    lab.write("src/file with space.rs", "old");
    lab.write("removed.rs", "x");
    lab.write("src/build/index.rs", "fn setup() {}");
    lab.git(&["init", "-q"]);
    lab.git(&["add", "."]);
    lab.git(&["commit", "-qm", "base"]);
    let start = lab.read(&["audit"]);
    assert_eq!(start["baseline"], true);
    assert!(start["head"].is_string());
    lab.write("src/file with space.rs", "one");
    lab.write("src/new.rs", "A");
    lab.write("cache/result", "ignore");
    lab.write(".agent-team/private", "ignore");
    fs::remove_file(lab.path("removed.rs")).unwrap();
    let edit = lab.read(&["audit"]);
    assert_eq!(edit["added"], json!(["src/new.rs"]));
    assert_eq!(edit["deleted"], json!(["removed.rs"]));
    assert_eq!(edit["modified"], json!(["src/file with space.rs"]));
    assert_eq!(edit["head"], start["head"]);
    lab.write("src/new.rs", "B");
    lab.write("src/file with space.rs", "two");
    let edit2 = lab.read(&["audit"]);
    assert_eq!(
        edit2["modified"],
        json!(["src/file with space.rs", "src/new.rs"])
    );
    assert_ne!(edit["fingerprint"], edit2["fingerprint"]);
    assert_eq!(lab.read(&["audit"])["changed"], false);
    lab.write("src/build/index.rs", "fn setup() { todo!() }");
    assert_eq!(
        lab.read(&["audit"])["modified"],
        json!(["src/build/index.rs"])
    );
    lab.git(&["add", "-A"]);
    lab.git(&["commit", "-qm", "next"]);
    let clean = lab.read(&["audit"]);
    assert!(clean["changed"] == true && clean["head"] != start["head"]);
}

#[test]
fn without_git_detects_board_issues_and_skips_generated_files() {
    let lab = Lab::new(true);
    lab.read(&["audit"]);
    lab.write(".rbx/lune", "ignore");
    lab.write("build/artifact", "ignore");
    lab.write(".harness-logs/results.log", "ignore");
    assert_eq!(lab.read(&["audit"])["changed"], false);
    lab.write("src/server/init.luau", "secret text");
    lab.write(
        "feature_list.json",
        r#"[
        {"name":"a","id":1,"status":"done","depends_on":["b"]},
        {"name":"b","id":1,"status":"pending","depends_on":["a","missing"]}
    ]"#,
    );
    let audit = lab.read(&["audit"]);
    assert_eq!(audit["met"], 0);
    assert_eq!(audit["meets"], false);
    assert_eq!(audit["added"], json!(["src/server/init.luau"]));
    assert!(!audit.to_string().contains("secret text"));
}

#[test]
fn incremental_receipts_invalidate_on_edit_and_rotation_for_both_projects() {
    for roblox in [false, true] {
        let lab = Lab::new(roblox);
        lab.write(LEDGER, &format!("{ONE}{TWO}"));
        lab.bill("round.A", 10);
        lab.write(
            ".agent-team/usage/round.B/observed.json",
            r#"{"input_tokens":22,"output_tokens":3}"#,
        );
        let before = lab.read(&["stats"]);
        assert_eq!(before["billing"]["confirmed_tokens"], 13);
        assert_eq!(before["billing"]["reserved_tokens"], 25);
        assert!(before["confirmed_per_done"].is_null());
        assert_eq!(lab.read(&["stats"])["billing"]["reused"], 2);
        lab.bill("round.A", 11);
        let edited = lab.read(&["stats"]);
        assert_eq!(edited["billing"]["reused"], 1);
        assert_eq!(edited["billing"]["confirmed_tokens"], 14);
        lab.write(LEDGER, TWO);
        let rotated = lab.read(&["stats"]);
        assert_eq!(rotated["billing"]["confirmed_tokens"], 0);
        assert_eq!(rotated["billing"]["reserved_tokens"], 25);
        assert_eq!(rotated["billing"]["rounds"], 1);
    }
}

#[test]
fn duplicate_receipt_round_or_unsafe_path_fails_closed() {
    let lab = Lab::new(false);
    lab.bill("round.A", 10);
    lab.bill("round.B", 20);
    for ledger in [
        format!("{ONE}{TWO}"),
        format!("{ONE}{ONE}"),
        ONE.replace("round.A", "round../X"),
    ] {
        lab.write(LEDGER, &ledger);
        assert!(!lab.run(&["stats"]).status.success());
    }
}

#[test]
fn goals_and_pace_do_not_count_a_repeated_observation_or_missing_receipts() {
    let lab = Lab::new(false);
    lab.read(&["goal", "--done", "1"]);
    lab.read(&["goal", "--tokens", "12"]);
    let empty = lab.read(&["stats"]);
    assert!(empty["goal"]["tokens_met"].is_null());
    lab.write(LEDGER, ONE);
    lab.bill("round.A", 10);
    lab.write(
        "feature_list.json",
        r#"[{"name":"engine","status":"done"}]"#,
    );
    lab.read(&["audit"]);
    let report = lab.read(&["stats"]);
    assert_eq!(report["goal"]["tokens_met"], false);
    assert_eq!(report["goal"]["done_reached"], true);
    assert_eq!(report["confirmed_per_done"], 13.0);
    assert_eq!(report["weekly"]["last_7_days"]["finished"], 1);
    lab.write(
        "feature_list.json",
        r#"[{"name":"engine","status":"pending"}]"#,
    );
    assert_eq!(lab.read(&["stats"])["weekly"]["last_7_days"]["reopened"], 1);
    lab.read(&["goal", "--clear"]);
    assert!(lab.read(&["goal"])["done"].is_null());
}

#[test]
fn crew_is_reported_separately_and_uncertain_usage_excluded() {
    let lab = Lab::new(true);
    for (ch, uncertain) in [("a", false), ("b", true)] {
        let id = ch.repeat(24);
        lab.write(
            &format!(".agent-team/native/crew/{id}/record.json"),
            &json!({"ticket":id,"used":25,"uncertain":uncertain}).to_string(),
        );
    }
    let report = lab.read(&["stats"]);
    assert_eq!(report["billing"]["confirmed_tokens"], 0);
    assert_eq!(
        report["crew"],
        json!({"tickets":2,"reported_tokens":25,"uncertain":1})
    );
}

#[cfg(unix)]
#[test]
fn cannot_follow_external_receipts() {
    let lab = Lab::new(false);
    fs::create_dir(lab.path(".agent-team")).unwrap();
    std::os::unix::fs::symlink(lab.0.path(), lab.path(".agent-team/usage")).unwrap();
    assert!(!lab.run(&["stats"]).status.success());
}
