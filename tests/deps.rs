use std::{fs, process::Command};

#[test]
fn read_only_diagnostics_and_install_flags_are_separate() -> std::io::Result<()> {
    let temp = tempfile::tempdir()?;
    let mut harness = Command::new(env!("CARGO_BIN_EXE_harness"));
    harness
        .current_dir(temp.path())
        .env("HARNESS_RUNTIME_DIR", temp.path().join("runtime"));
    let status = harness.args(["deps", "--json"]).output()?;
    assert!(status.status.success(), "{status:?}");
    let report: serde_json::Value = serde_json::from_slice(&status.stdout)?;
    assert!(report["ready"].is_boolean());
    for dep in ["git", "python", "bash"] {
        assert!(report.get(dep).is_some());
    }
    for args in [
        &["deps", "--yes"][..],
        &["deps", "--portable"],
        &["deps", "--studio"],
        &["deps", "--tools"],
        &["deps", "--install", "--json"],
        &["deps", "--install", "--tools", "--yes"],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_harness"))
            .current_dir(temp.path())
            .env("HARNESS_RUNTIME_DIR", temp.path().join("runtime"))
            .args(args)
            .output()?;
        assert!(!result.status.success(), "{args:?}");
    }
    assert_eq!(fs::read_dir(temp.path())?.count(), 0);
    Ok(())
}

#[test]
fn installing_project_tools_requires_confirmation() -> std::io::Result<()> {
    let temp = tempfile::tempdir()?;
    fs::create_dir_all(temp.path().join("tools/rbx"))?;
    fs::write(
        temp.path().join("harness.py"),
        "from pathlib import Path\nPath('ran').touch()\n",
    )?;
    let out = Command::new(env!("CARGO_BIN_EXE_harness"))
        .current_dir(temp.path())
        .args(["deps", "--install", "--tools"])
        .output()?;
    assert!(!out.status.success());
    assert!(!temp.path().join("ran").exists());
    Ok(())
}
