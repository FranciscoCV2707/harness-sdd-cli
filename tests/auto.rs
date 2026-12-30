//! Cross-platform CLI contracts. All project, account and state paths are
//! disposable. Tests never start a provider, invoke project scripts or use Git.
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use tempfile::TempDir;

struct Lab {
    home: TempDir,
    root: PathBuf,
    store: PathBuf,
}

impl Lab {
    fn new(game: bool) -> Self {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("Mi jardín");
        let store = home.path().join("state");
        fs::create_dir_all(root.join("scripts")).unwrap();
        fs::write(root.join("init.config.sh"), "TEST_CMD='exit 1'\n").unwrap();
        fs::write(root.join("scripts/harness"), "touch invoked\nexit 1\n").unwrap();
        if game {
            fs::create_dir_all(root.join("tools/rbx")).unwrap();
            fs::write(
                root.join("harness.py"),
                "from pathlib import Path\nPath('invoked').touch()\nraise SystemExit(1)\n",
            )
            .unwrap();
        }
        write(
            &root.join("feature_list.json"),
            &json!([{"id":1,"name":"crear-tarea","description":"Crear una tarea por título","status":"pending","files_affected":["app/tasks.py"],"depends_on":[]}]),
        );
        Self { home, root, store }
    }
    fn command(&self, args: &[&str]) -> Output {
        let out = Command::new(env!("CARGO_BIN_EXE_harness"))
            .current_dir(&self.root)
            .env("HOME", self.home.path())
            .env("USERPROFILE", self.home.path())
            .env("PATH", self.home.path())
            .env("HARNESS_STATE_DIR", &self.store)
            .arg("auto")
            .args(args)
            .output()
            .unwrap();
        assert!(!self.root.join("invoked").exists());
        out
    }
    fn run(&self, args: &[&str]) -> String {
        let out = self.command(args);
        assert!(
            out.status.success(),
            "{args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
    fn reject(&self, args: &[&str]) -> String {
        let out = self.command(args);
        assert!(!out.status.success(), "{args:?} should be refused");
        String::from_utf8(out.stderr).unwrap()
    }
    fn status(&self) -> Value {
        serde_json::from_str(&self.run(&["status", "--json"])).unwrap()
    }
    fn state(&self) -> PathBuf {
        fs::read_dir(&self.store)
            .unwrap()
            .filter_map(|p| p.ok())
            .map(|e| e.path().join("auto"))
            .find(|s| s.is_dir())
            .unwrap()
    }
}
fn write(path: &Path, v: &Value) {
    fs::write(path, serde_json::to_vec(v).unwrap()).unwrap();
}
fn read(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn setup_requires_explicit_included_only_and_expires_before_any_client_starts() {
    for game in [false, true] {
        let lab = Lab::new(game);
        let status = lab.status();
        assert_eq!(
            status["project"]["adapter"],
            if game { "roblox" } else { "sdd" }
        );
        assert_eq!(status["phase"], "idle");
        assert_eq!(status["calls"], 0);
        let policy = lab.state().join("policy.json");
        lab.reject(&["setup", "--clients", "codex"]);
        lab.reject(&["setup", "--clients", "other", "--included-only"]);
        lab.reject(&[
            "setup",
            "--clients",
            "opencode",
            "--go-model",
            "opencode/paid",
            "--included-only",
        ]);
        assert!(!policy.exists());
        lab.run(&[
            "setup",
            "--clients",
            "codex,claude,antigravity,opencode,codex",
            "--go-model",
            "opencode-go/test-model",
            "--included-only",
        ]);
        let mut config = read(&policy);
        assert_eq!(config["included_only"], true);
        assert_eq!(
            config["clients"],
            json!(["agy", "claude", "codex", "opencode"])
        );
        assert_eq!(config["go_model"], "opencode-go/test-model");
        assert_eq!(config["project"], status["project"]);
        assert!(config["expires"].as_u64().unwrap() > 86400);
        config["expires"] = json!(0);
        write(&policy, &config);
        let message = lab.reject(&["quota", "--json"]);
        assert!(message.contains("auto setup"), "{message}");
        lab.reject(&["plan", "--json"]);
        assert_eq!(lab.status(), status);
    }
}

#[test]
fn controls_are_local_and_preserve_the_board_and_human_gates() {
    let lab = Lab::new(false);
    let board = lab.root.join("feature_list.json");
    let original = fs::read(&board).unwrap();
    lab.reject(&["priority", "missing", "1"]);
    lab.reject(&["priority", "crear-tarea", "4"]);
    lab.run(&["priority", "crear-tarea", "0"]);
    let state = lab.state();
    assert_eq!(
        read(&state.join("priorities.json")),
        json!({"crear-tarea":0})
    );
    lab.run(&["pause"]);
    assert_eq!(read(&state.join("pause")), true);
    lab.run(&["stop"]);
    assert_eq!(read(&state.join("stop")), true);
    lab.reject(&["approve"]);
    lab.reject(&["approve", "--yes"]);
    assert_eq!(lab.status()["work"], json!({}));
    assert_eq!(fs::read(board).unwrap(), original);
    assert!(!state
        .parent()
        .unwrap()
        .join("autonomy-approval.json")
        .exists());
}

#[test]
fn recovery_requires_review_and_keeps_worktree_and_other_reservations() {
    let lab = Lab::new(true);
    let mut s = lab.status();
    let dir = lab.state();
    let progress = dir.join("progress.json");
    let task = "crear-tarea";
    let token = "abcdef0123456789abcd";
    let copy = dir.join(token);
    fs::create_dir(&copy).unwrap();
    fs::write(copy.join("keep"), "local work").unwrap();
    let marker = lab.store.join("account-codex.json");
    let other = lab.store.join("account-claude.json");
    write(&marker, &json!({"task":task,"project":s["project"]}));
    write(&other, &json!({"task":"different","project":s["project"]}));
    s["work"][task] = json!({"tree":"../invalid"});
    write(&progress, &s);
    lab.reject(&["recover", task, "--reviewed"]);
    s["work"][task] = json!({"tree":token});
    write(&progress, &s);
    lab.reject(&["recover", task]);
    lab.reject(&["approve"]);
    assert_eq!(lab.status(), s);
    assert!(marker.exists());
    lab.run(&["recover", task, "--reviewed"]);
    let after = lab.status();
    assert_eq!(after["work"], json!({}));
    assert_eq!(after["phase"], "paused");
    assert_eq!(after["calls"], 0);
    assert!(!marker.exists());
    assert!(other.exists());
    assert_eq!(fs::read(copy.join("keep")).unwrap(), b"local work");
    lab.reject(&["recover", task, "--reviewed"]);
}
