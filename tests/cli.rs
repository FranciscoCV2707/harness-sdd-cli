use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn harness(path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_harness"))
        .current_dir(path)
        .env("HARNESS_SPEND_POLICY", "external")
        .env("OPENAI_API_KEY", "test-only")
        .args(args)
        .output()
        .unwrap()
}

fn json(out: Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn sdd(dir: &Path) {
    fs::create_dir_all(dir.join("scripts")).unwrap();
    fs::write(dir.join("init.config.sh"), "").unwrap();
    fs::write(
        dir.join("feature_list.json"),
        r#"[{"name":"prueba","status":"pending","description":"inicio"}]"#,
    )
    .unwrap();
    fs::write(dir.join("scripts/harness"), r#"set -eu
[ "$HARNESS_SPEND_POLICY" = subscription ] || exit 9
[ -z "${OPENAI_API_KEY+x}" ] || exit 10
touch invoked
case "$*" in
    'status --json') echo '{"schema":1,"tasks":[],"resources":{"occupied":0},"billing":{"complete":false}}' ;;
    'resources --json') printf '{"profile":"%s"}\n' "$HARNESS_RESOURCE_PROFILE" ;;
    'team plan') exit 3 ;;
    'check --fresh') exit 75 ;;
    *) exit 99 ;;
esac
"#).unwrap();
}

fn roblox(dir: &Path) {
    fs::create_dir_all(dir.join("tools/rbx")).unwrap();
    fs::write(
        dir.join("harness.py"),
        r#"import sys, json, os, pathlib
assert os.getenv("HARNESS_SPEND_POLICY") == "subscription"
assert "OPENAI_API_KEY" not in os.environ
pathlib.Path("invoked").touch()
args = sys.argv[1:]
if args == ["panel","--json"]:
    print(json.dumps({"tasks":[],"resources":{"cores":4},"billing":None}))
elif args == ["status","--json"]:
    print("[]")
else:
    print(json.dumps(args))
"#,
    )
    .unwrap();
}

#[test]
fn no_implicit_scripts_or_agents() {
    let d = tempfile::tempdir().unwrap();
    let root = d.path();
    sdd(root);
    assert!(harness(root, &[]).status.success());
    assert_eq!(
        json(harness(root, &["board", "--json"]))[0]["name"],
        "prueba"
    );
    assert_eq!(json(harness(root, &["detect"]))["adapter"], "sdd");
    for args in [
        vec!["team", "run"],
        vec!["resume", "prueba"],
        vec!["tui"],
        vec!["team", "declare", "codex", "0"],
        vec!["tui", "--interval", "1"],
        vec!["recover", "../other"],
        vec!["skills", "install", "x", "example", "bad", "."],
    ] {
        assert!(!harness(root, &args).status.success(), "{args:?}");
    }
    assert!(!root.join("invoked").exists());
}

#[test]
fn discovery_is_shallow() {
    let d = tempfile::tempdir().unwrap();
    sdd(&d.path().join("a"));
    roblox(&d.path().join("b"));
    sdd(&d.path().join("third/nested"));
    let rows = json(harness(d.path(), &["projects"]));
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert_eq!(rows[0]["adapter"], "sdd");
    assert_eq!(rows[1]["adapter"], "roblox");
}

#[test]
fn new_project_preview_does_not_write_or_launch() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    roblox(&dir.join("source"));
    let result = harness(dir, &["init", "dest", "--source", "source", "--dry-run"]);
    assert!(result.status.success(), "{result:?}");
    assert!(!dir.join("dest").exists());
    assert!(!dir.join("source/invoked").exists());
    let result = harness(
        dir,
        &["init", "source/subdir", "--source", "source", "--yes"],
    );
    assert!(!result.status.success());
    assert!(!dir.join("source/invoked").exists());
}

#[test]
#[cfg(unix)]
fn preserves_native_exit_codes_and_resources() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path();
    sdd(path);
    assert_eq!(
        json(harness(path, &["usage"]))["billing"]["complete"],
        false
    );
    assert_eq!(
        json(harness(path, &["--power", "balanced", "resources"]))["profile"],
        "balanced"
    );
    assert_eq!(harness(path, &["team", "plan"]).status.code(), Some(3));
    assert_eq!(harness(path, &["check", "--fresh"]).status.code(), Some(75));
}

#[test]
fn native_roblox_prioritized_and_arguments_stay_separate() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("Mi juego");
    sdd(&dir);
    roblox(&dir);
    let call = |args: &[&str]| json(harness(&dir, args));
    assert_eq!(call(&["status", "--json"]), serde_json::json!([]));
    assert_eq!(call(&["snapshot"])["resources"]["cores"], 4);
    assert_eq!(
        call(&["team", "plan"]),
        serde_json::json!(["crew", "start"])
    );
    assert_eq!(
        call(&["--power", "balanced", "resources"]),
        serde_json::json!(["--power", "balanceado", "perf", "status"])
    );
    assert_eq!(
        call(&["skills", "search", "uno; dos --execute"]),
        serde_json::json!([
            "skills",
            "--query=uno; dos --execute",
            "--offline",
            "--json"
        ])
    );
    assert_eq!(
        call(&["no-extras", "--cents", "2500"]),
        serde_json::json!(["budget", "configure", "--cents", "2500", "--extras", "0"])
    );
    assert!(!harness(&dir, &["recover", "bad", "--stopped"])
        .status
        .success());
    assert!(!harness(&dir, &["publish"]).status.success());
}

#[test]
fn malformed_snapshot_is_not_success() {
    let d = tempfile::tempdir().unwrap();
    roblox(d.path());
    fs::write(d.path().join("harness.py"), "print('{}')").unwrap();
    let result = harness(d.path(), &["snapshot"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("incompatible"));
}

#[test]
fn fleet_keeps_healthy_boards_if_another_is_broken() {
    let root = tempfile::tempdir().unwrap();
    let a = root.path().join("a");
    let b = root.path().join("b");
    sdd(&a);
    roblox(&b);
    let data = json(harness(root.path(), &["fleet"]));
    assert_eq!(data[0]["board"]["by_status"]["pending"], 1);
    assert!(data[1]["error"].is_string());
    assert!(!a.join("invoked").exists() && !b.join("invoked").exists());
}

#[test]
fn confirmation_alone_cannot_start_an_uncovered_crew() {
    let d = tempfile::tempdir().unwrap();
    roblox(d.path());
    let result = harness(d.path(), &["team", "run", "--included"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("cuota"));
}
