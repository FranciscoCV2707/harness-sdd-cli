use serde_json::{json, Value};
use std::{fs, path::Path, process::Command};

fn project(dir: &Path, game: bool) {
    if game {
        fs::create_dir_all(dir.join("tools/rbx")).unwrap();
        fs::write(dir.join("harness.py"), "open('ran','w')").unwrap();
    } else {
        fs::create_dir_all(dir.join("scripts")).unwrap();
        fs::write(dir.join("scripts/harness"), "touch ran").unwrap();
        fs::write(dir.join("init.config.sh"), "").unwrap();
    }
    let rows = json!([
        {"name":"first","status":"done"},
        {"name":"review","status":"spec_ready","external_id":"RBX-001"},
        {"name":"second","status":"in_progress","description":"private task"},
    ]);
    fs::write(dir.join("feature_list.json"), rows.to_string()).unwrap();
}

fn command(dir: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_harness"));
    cmd.current_dir(dir)
        .arg("factory")
        .env("HARNESS_OPENFACTORY_CLI", "must-not-run");
    cmd
}

fn json_output(cmd: &mut Command) -> Value {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn registration_is_a_passive_callback_for_either_project() {
    for game in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("my game");
        project(&dir, game);
        if game {
            let ticket = "abcdef0123456789abcdef01";
            let claim = dir.join(".agent-team/native/crew").join(ticket);
            fs::create_dir_all(&claim).unwrap();
            fs::write(claim.join("record.json"),json!({"ticket":ticket,"slug":"review","agent":"claude","status":"proposed","task":"private"}).to_string()).unwrap();
        } else {
            let claims = dir.join(".agent-team/state");
            fs::create_dir_all(&claims).unwrap();
            fs::write(
                claims.join("review"),
                "agent=claude\nattention=private reason\n",
            )
            .unwrap();
            fs::write(claims.join("second"), "agent=codex\n").unwrap();
        }
        let config = json_output(command(&dir).arg("config"));
        assert_eq!(config["name"], "my game");
        let args = config["status"].as_array().unwrap();
        let mut callback = Command::new(args[0].as_str().unwrap());
        callback
            .current_dir(config["folder"].as_str().unwrap())
            .args(args[1..].iter().map(|v| v.as_str().unwrap()));
        let value = json_output(&mut callback);
        assert!(!value.to_string().contains("private"));
        assert_eq!(value["working"].as_array().unwrap().len(), 1);
        assert_eq!(value["working"][0]["what"], "second");
        assert_eq!(value["needs"][0]["who"], "claude");
        assert_eq!(value["needs"][0]["closed"], true);
        assert_eq!(value["needs"][0]["what"], "RBX-001");
        assert_eq!(value["facts"][0]["value"], 3);
        assert!(value["facts"][0]["at"].as_str().unwrap().ends_with('Z'));
        assert!(!dir.join("ran").exists());
    }
}

#[test]
fn unsupported_commands_and_missing_tools_are_errors() {
    let tmp = tempfile::tempdir().unwrap();
    project(tmp.path(), true);
    for args in [
        &["run"][..],
        &["usage", "--days", "25"],
        &["audit", "--json"],
    ] {
        let out = command(tmp.path()).args(args).output().unwrap();
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
}

#[cfg(unix)]
#[test]
fn honors_limits_and_rejects_fake_success_and_unsafe_links() {
    use std::os::unix::{fs::symlink, fs::PermissionsExt};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("project");
    project(&root, false);
    let tool = tmp.path().join("openfactory");
    fs::write(&tool,r#"#!/bin/sh
set -eu
[ -z "${OPENAI_API_KEY+x}" ] && [ -z "${NODE_OPTIONS+x}" ] || exit 9
case "$*" in
'audit --json') echo '{"version":1,"rows":[],"meets":false,"met":0}' ;;
'report --json') echo '{"version":7}' ;;
'accounts --json') echo '{"version":1,"accounts":[]}' ;;
'usage --days 30 --json') echo '{"version":1,"accounts":[],"days":30}' ;;
'pace --json') echo '{"version":1,"pace":null}' ;;
'watch --facts '*'/my metrics.json --json') echo '{"version":1,"rows":[{"state":"over"}]}'; exit 1 ;;
*) exit 8 ;;
esac
"#).unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    let invoke = || {
        let mut cmd = command(&root);
        cmd.env_remove("HARNESS_OPENFACTORY_CLI")
            .env("PATH", tmp.path())
            .env("OPENAI_API_KEY", "test")
            .env("NODE_OPTIONS", "test");
        cmd
    };
    for args in [
        &["audit"][..],
        &["accounts"],
        &["pace"],
        &["usage", "--days", "30"],
    ] {
        assert_eq!(json_output(invoke().args(args).arg("--json"))["version"], 1);
    }
    assert!(!invoke().arg("report").output().unwrap().status.success());
    fs::write(root.join("my metrics.json"), "{}").unwrap();
    let watch = invoke()
        .args(["watch", "--facts", "my metrics.json", "--json"])
        .output()
        .unwrap();
    assert_eq!(watch.status.code(), Some(1));
    assert_eq!(
        serde_json::from_slice::<Value>(&watch.stdout).unwrap()["rows"][0]["state"],
        "over"
    );
    // An entirely untrusted PATH must not fall back to the project folder.
    fs::copy(&tool, root.join("openfactory")).unwrap();
    assert!(!invoke()
        .env("PATH", &root)
        .arg("audit")
        .output()
        .unwrap()
        .status
        .success());
    symlink(tmp.path(), root.join(".agent-team")).unwrap();
    assert!(!invoke().arg("status").output().unwrap().status.success());
}

#[test]
fn registration_never_overwrites_another_project() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let first = tmp.path().join("one");
    let second = tmp.path().join("two");
    project(&first, true);
    project(&second, false);
    let register = |dir: &Path, name: &str| {
        command(dir)
            .env("OPENFACTORY_HOME", &home)
            .args(["register", name])
            .output()
            .unwrap()
    };
    assert!(!register(&first, "../etc").status.success());
    assert!(register(&first, "demo").status.success());
    let file = home.join("factories/demo.json");
    let previous = fs::read(&file).unwrap();
    assert!(!register(&second, "demo").status.success());
    assert_eq!(fs::read(&file).unwrap(), previous);
}
