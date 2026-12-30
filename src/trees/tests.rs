use super::*;

const TRACE: &str = "specs/first/traceability.md";
const PRE: &str =
    r#"[{"name":"first","status":"spec_ready"},{"name":"another","status":"pending"}]"#;

fn fixture() -> Result<(tempfile::TempDir, Project, String)> {
    let temp = tempfile::tempdir()?;
    let root = temp.path().join("project with spaces");
    fs::create_dir_all(root.join("specs/first"))?;
    fs::write(root.join(BOARD), PRE)?;
    fs::write(
        root.join("STATUS.md"),
        "**Features completadas**: 0/2 (tablero)\n",
    )?;
    fs::write(root.join(TRACE), "| R1 | mock.py::works | HEAD |\n")?;
    fs::write(root.join("a.txt"), "base\n")?;
    fs::write(root.join("init.config.sh"), "TEST_CMD='run test'\n")?;
    fs::write(
        root.join("game.plan.json"),
        r#"{"features":[{"slug":"first","criteria":[{"mode":"luau"},{"mode":"studio"}]}]}"#,
    )?;
    fs::write(
        root.join("rbx.json"),
        r#"{"tests":["BASE-R1"],"name":"test"}"#,
    )?;
    let p = Project {
        root: root.canonicalize()?,
        kind: Kind::Sdd,
        power: None,
    };
    query(&p.root, &["init", "--quiet"])?;
    query(&p.root, &["config", "core.autocrlf", "false"])?;
    query(&p.root, &["config", "user.email", "test@example.invalid"])?;
    query(&p.root, &["config", "user.name", "Offline Test"])?;
    query(&p.root, &["add", "."])?;
    query(&p.root, &["commit", "--quiet", "-m", "base"])?;
    let base = baseline(&p)?;
    Ok((temp, p, base))
}

#[test]
fn two_workers_replay_disjoint_diffs_on_a_retested_tip() -> Result<()> {
    let (temp, p, base) = fixture()?;
    let a = temp.path().join("one");
    let b = temp.path().join("two");
    create(&p, &a, &base)?;
    create(&p, &b, &base)?;
    assert!(empty(&p, &a, &base)?);
    fs::write(a.join("a.txt"), "one\n")?;
    assert!(!empty(&p, &a, &base)?);
    fs::write(b.join("b.txt"), "two\n")?;
    query(&b, &["add", "b.txt"])?;
    query(&b, &["commit", "--quiet", "-m", "worker"])?;
    assert!(!empty(&p, &b, &base)?);
    let af = vec!["a.txt".to_owned()];
    let bf = vec!["b.txt".to_owned()];
    let da = review(&p, &a, &base, &af)?;
    let db = review(&p, &b, &base, &bf)?;
    assert!(land(&p, &a, &base, &af, &da, Some(|_, _| bail!("test failure"))).is_err());
    assert_eq!(baseline(&p)?, base);
    let first = land(
        &p,
        &a,
        &base,
        &af,
        &da,
        Some(|_, d| {
            ensure!(fs::read_to_string(d.join("a.txt"))? == "one\n");
            Ok(())
        }),
    )?;
    let next = land(
        &p,
        &b,
        &base,
        &bf,
        &db,
        Some(|_, d| {
            ensure!(fs::read_to_string(d.join("a.txt"))? == "one\n");
            ensure!(fs::read_to_string(d.join("b.txt"))? == "two\n");
            Ok(())
        }),
    )?;
    assert_eq!(tip(&p.root)?, next);
    assert_eq!(query(&p.root, &["rev-parse", "HEAD^"])?, first);
    assert!(land(&p, &a, &base, &af, &da, Some(|_, _| Ok(()))).is_err());
    remove(&p, &a)?;
    remove(&p, &b)?;
    assert!(!a.exists() && !b.exists());
    Ok(())
}

#[test]
fn draft_changes_are_human_unsigned_and_bound_to_review() -> Result<()> {
    let (temp, p, base) = fixture()?;
    let a = temp.path().join("worker");
    create(&p, &a, &base)?;
    let name = "specs/first/requirements.md";
    let doc = a.join(name);
    let files = vec![name.into()];
    fs::write(&doc, "---\nstatus: approved\n---\n")?;
    assert!(review_draft(&p, &a, &base, &files).is_err());
    fs::write(
        &doc,
        "---\nstatus: draft\n---\n- [X] Aprobado por humano (fecha: 2026-12-30)",
    )?;
    assert!(review_draft(&p, &a, &base, &files).is_err());
    fs::write(&doc, "---\nstatus: draft\n---\nDraft 1")?;
    let reviewed = review_draft(&p, &a, &base, &files)?;
    fs::write(&doc, "---\nstatus: draft\n---\nDraft 2")?;
    assert!(integrate_draft(&p, &a, &base, &files, &reviewed).is_err());
    let updated = review_draft(&p, &a, &base, &files)?;
    let last = integrate_draft(&p, &a, &base, &files, &updated)?;
    assert_eq!(baseline(&p)?, last);
    assert_eq!(
        fs::read_to_string(&doc)?,
        fs::read_to_string(p.root.join(name))?
    );
    remove(&p, &a)?;
    Ok(())
}

#[test]
fn scope_and_handoff_fail_closed() -> Result<()> {
    for path in [
        "",
        "../foo",
        ".git/config",
        ".github/workflows/push.yml",
        "lib/harness/a",
        "C:/drive",
        "AUX.txt",
        "src/token.key",
        "specs/one/requirements.md",
        BOARD,
        "docs/product.md",
        "src/x\\y.rs",
    ] {
        assert!(validate_scope(&[path.to_string()]).is_err(), "{path}");
    }
    let (temp, p, base) = fixture()?;
    let a = temp.path().join("worker");
    create(&p, &a, &base)?;
    let file = a.join("a.txt");
    let files = vec!["a.txt".to_owned()];
    for data in [
        "api_key = 'long-secret'",
        "bad\0file",
        "-----BEGIN PRIVATE KEY-----",
    ] {
        fs::write(&file, data)?;
        assert!(review(&p, &a, &base, &files).is_err());
    }
    fs::write(&file, "valid")?;
    fs::write(a.join("b.py"), "not authorized")?;
    assert!(review(&p, &a, &base, &files).is_err());
    fs::remove_file(a.join("b.py"))?;
    fs::remove_file(&file)?;
    assert!(review(&p, &a, &base, &files).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(p.root.join("a.txt"), &file)?;
        assert!(review(&p, &a, &base, &files).is_err());
    }
    remove(&p, &a)?;
    fs::write(p.root.join("new"), "must keep")?;
    assert!(baseline(&p).is_err());
    assert!(remove(&p, &p.root).is_err());
    assert!(p.root.join("new").exists());
    Ok(())
}

#[test]
fn game_configuration_can_only_append_authorized_luau_ids() -> Result<()> {
    let (temp, mut p, base) = fixture()?;
    p.kind = Kind::Roblox;
    let dir = temp.path().join("game");
    create(&p, &dir, &base)?;
    let paths = vec!["rbx.json".into(), TRACE.into()];
    for s in [
        r#"{"tests":["BASE-R1","RBX-001-R2"],"name":"test"}"#,
        r#"{"tests":["BASE-R1","RBX-001-R1"],"name":"other"}"#,
        r#"{"tests":["RBX-001-R1"],"name":"test"}"#,
    ] {
        fs::write(dir.join("rbx.json"), s)?;
        assert!(review(&p, &dir, &base, &paths).is_err());
    }
    fs::write(
        dir.join("rbx.json"),
        r#"{"tests":["BASE-R1","RBX-001-R1"],"name":"test"}"#,
    )?;
    review(&p, &dir, &base, &paths)?;
    remove(&p, &dir)?;
    Ok(())
}

#[test]
fn board_commit_cannot_close_a_second_task_or_smuggle_files() -> Result<()> {
    let (_temp, p, base) = fixture()?;
    query(&p.root, &["config", "core.autocrlf", "true"])?;
    let status = p.root.join("STATUS.md");
    let expected = "**Features completadas**: 1/2 (tablero)\r\n";
    fs::write(&status, expected)?;
    fs::write(
        p.root.join(BOARD),
        PRE.replace("spec_ready", "done").replace("pending", "done"),
    )?;
    assert!(commit_board(&p, "first").is_err());
    fs::write(p.root.join(BOARD), PRE.replace("spec_ready", "done"))?;
    fs::write(p.root.join(TRACE), "changed")?;
    assert!(commit_board(&p, "first").is_err());
    fs::write(
        p.root.join(TRACE),
        format!("| R1 | mock.py::works | {base} |\r\n"),
    )?;
    fs::write(&status, format!("{expected}cambio no aprobado\r\n"))?;
    assert!(commit_board(&p, "first").is_err());
    fs::write(&status, expected)?;
    let new = commit_board(&p, "first")?;
    assert_eq!(baseline(&p)?, new);
    assert_eq!(query(&p.root, &["rev-parse", "HEAD^"])?, base);
    Ok(())
}

#[test]
fn ignored_outputs_and_an_interrupted_root_prevent_unsafe_reuse() -> Result<()> {
    let (temp, p, base) = fixture()?;
    let dir = temp.path().join("trial");
    create(&p, &dir, &base)?;
    fs::write(p.root.join(".git/info/exclude"), "build/\n")?;
    fs::create_dir(dir.join("build"))?;
    fs::write(dir.join("build/output"), "already consumed quota")?;
    assert!(!empty(&p, &dir, &base)?);
    fs::write(dir.join("a.txt"), "one\n")?;
    let paths = vec!["a.txt".to_owned()];
    let diff = review(&p, &dir, &base, &paths)?;
    assert!(land(
        &p,
        &dir,
        &base,
        &paths,
        &diff,
        Some(|project, _| {
            fs::write(project.root.join("a.txt"), "manual\n")?;
            Ok(())
        }),
    )
    .is_err());
    assert_eq!(tip(&p.root)?, base);
    assert_eq!(fs::read_to_string(p.root.join("a.txt"))?, "manual\n");
    assert!(dir.join("build/output").is_file());
    remove(&p, &dir)?;
    Ok(())
}
