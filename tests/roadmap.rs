use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

fn command(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_harness"))
        .current_dir(root)
        .env("HARNESS_STATE_DIR", root.parent().unwrap().join("state"))
        .arg("roadmap")
        .args(args)
        .output()
        .unwrap()
}

fn run(root: &Path, args: &[&str]) -> Value {
    let result = command(root, args);
    assert!(result.status.success(), "{result:?}");
    serde_json::from_slice(&result.stdout).unwrap()
}

fn fixture(game: bool) -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("mi proyecto");
    if game {
        fs::create_dir_all(root.join("tools/rbx")).unwrap();
        fs::write(
            root.join("harness.py"),
            "from pathlib import Path\nPath('ran').touch()\n",
        )
        .unwrap();
        fs::write(root.join("game.plan.json"), "{}").unwrap();
    } else {
        fs::create_dir_all(root.join("scripts")).unwrap();
        fs::write(root.join("scripts/harness"), "touch ran").unwrap();
        fs::write(root.join("init.config.sh"), "").unwrap();
    }
    fs::write(root.join("feature_list.json"), "[]\n").unwrap();
    temp
}

fn stage(root: &Path, data: &Value) {
    fs::write(
        root.join("PLAN.harness.json"),
        serde_json::to_vec(data).unwrap(),
    )
    .unwrap();
}

#[test]
fn preview_and_cancellation_never_execute_the_agent_or_project() {
    for game in [false, true] {
        let dir = fixture(game);
        let root = dir.path().join("mi proyecto");
        let sample = run(&root, &["--example"]);
        assert!(!root.join("PLAN.harness.json").exists());
        stage(&root, &sample);
        let preview = run(&root, &["--json"]);
        assert_eq!(preview["applied"], false);
        assert_eq!(preview["approved"], false);
        assert_eq!(preview["new"][0], sample["features"][0]["slug"]);
        for args in [
            &["--apply"][..],
            &["--yes"],
            &["--approve", "random"],
            &["--apply", "--yes", "--approve", "random"],
        ] {
            assert!(!command(&root, args).status.success());
        }
        assert!(!root.join("ran").exists());
        assert_eq!(
            fs::read_to_string(root.join("feature_list.json")).unwrap(),
            "[]\n"
        );
    }
}

#[test]
fn sdd_import_is_additive_and_preserves_ids_and_reviews() {
    let dir = fixture(false);
    let root = dir.path().join("mi proyecto");
    let board = root.join("feature_list.json");
    let previous = r#"[{"name":"previa","status":"done","id":81,"custom":999999999999999999999}]"#;
    fs::write(&board, previous).unwrap();
    let mut plan = run(&root, &["--example"]);
    plan["features"][0]["depends_on"] = json!(["previa"]);
    stage(&root, &plan);
    let merged = run(&root, &["--apply", "--yes", "--json"]);
    assert_eq!(merged["applied"], true);
    assert_eq!(merged["approved"], false);
    let saved = fs::read_to_string(&board).unwrap();
    assert!(saved.starts_with(previous.trim_end_matches(']')));
    let rows: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(rows[1]["id"], 82);
    assert_eq!(rows[1]["status"], "pending");
    assert_eq!(rows[1]["depends_on"], json!(["previa"]));
    assert_eq!(
        rows[1]["proposed_tests"][0],
        plan["features"][0]["criteria"][0]["test"]
    );
    let retry = run(&root, &["--apply", "--yes", "--json"]);
    assert_eq!(retry["new"], json!([]));
    plan["features"][0]["goal"] = json!("Cambiar el objetivo ya acordado");
    stage(&root, &plan);
    assert!(!command(&root, &["--apply", "--yes"]).status.success());
    assert_eq!(fs::read_to_string(&board).unwrap(), saved);
    assert!(!root.join("ran").exists());
}

#[test]
fn invalid_plans_cannot_change_the_board() {
    let dir = fixture(false);
    let root = dir.path().join("mi proyecto");
    let sample = run(&root, &["--example"]);
    for (key, value) in [
        ("status", json!("done")),
        ("slug", json!("../test")),
        ("slug", json!("aux")),
        ("files", json!(["../secreto"])),
        ("files", json!(["C:\\Windows\\ruta"])),
        ("criteria", json!([])),
        ("depends_on", json!(["desconocida"])),
        ("depends_on", json!(["crear-tarea"])),
        ("goal", json!("Muy mala propuesta\u{001b}[31m")),
    ] {
        let mut invalid = sample.clone();
        invalid["features"][0][key] = value;
        stage(&root, &invalid);
        assert!(
            !command(&root, &["--apply", "--yes"]).status.success(),
            "{key}"
        );
    }
    let mut duplicate = sample.clone();
    duplicate["features"]
        .as_array_mut()
        .unwrap()
        .push(sample["features"][0].clone());
    stage(&root, &duplicate);
    assert!(!command(&root, &["--apply", "--yes"]).status.success());
    let duplicate = sample
        .to_string()
        .replace("\"slug\":", "\"slug\":\"extra\",\"slug\":");
    fs::write(root.join("PLAN.harness.json"), duplicate).unwrap();
    assert!(!command(&root, &["--apply", "--yes"]).status.success());
    assert_eq!(
        fs::read_to_string(root.join("feature_list.json")).unwrap(),
        "[]\n"
    );
}

#[cfg(unix)]
#[test]
fn rejects_linked_proposals_and_boards() {
    use std::os::unix::fs::symlink;
    let dir = fixture(false);
    let root = dir.path().join("mi proyecto");
    let candidate = root.join("PLAN.harness.json");
    let board = root.join("feature_list.json");
    let sample = run(&root, &["--example"]);
    let outside = dir.path().join("target");
    fs::write(&outside, sample.to_string()).unwrap();
    symlink(&outside, &candidate).unwrap();
    assert!(!command(&root, &["--apply", "--yes"]).status.success());
    fs::remove_file(&candidate).unwrap();
    stage(&root, &sample);
    fs::remove_file(&board).unwrap();
    fs::write(&outside, "[]").unwrap();
    symlink(&outside, &board).unwrap();
    assert!(!command(&root, &["--apply", "--yes"]).status.success());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "[]");
}

#[test]
fn review_requires_a_terminal_and_rejects_unattended_flags() {
    let dir = fixture(false);
    let root = dir.path().join("mi proyecto");
    stage(&root, &run(&root, &["--example"]));
    run(&root, &["--apply", "--yes", "--json"]);
    let board = root.join("feature_list.json");
    let before = fs::read(&board).unwrap();
    let mut review = Command::new(env!("CARGO_BIN_EXE_harness"));
    review.current_dir(&root).arg("review");
    let view = review.output().unwrap();
    assert!(view.status.success());
    let text = String::from_utf8(view.stdout).unwrap();
    assert!(text.contains("crear-tarea") && text.contains("terminal interactiva"));
    assert!(!review.arg("--yes").output().unwrap().status.success());
    assert_eq!(fs::read(&board).unwrap(), before);
    assert!(!root.join("ran").exists());
}
