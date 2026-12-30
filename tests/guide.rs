//! The guide can be used before setup, including in an untrusted checkout.
use std::{fs, path::Path, process::Command};

fn guide(cwd: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_harness"))
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?} {out:?}");
    assert!(!cwd.join("invoked").exists());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(!text.contains('\x1b'));
    text
}

#[test]
fn explore_before_installing_anything() -> std::io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    let sdd = guide(cwd, &["guia"]);
    for item in [
        "Primeros pasos",
        "harness deps --install",
        "Ctrl+K",
        "harness profile lite",
    ] {
        assert!(sdd.contains(item), "{item}");
    }
    assert!(!sdd.contains("--tools"));
    let game = guide(cwd, &["--kind", "roblox", "guide"]);
    assert!(game.contains("harness deps --install --tools"));
    assert!(game.contains("Comparar arenas"));
    assert!(!game.contains("harness profile lite"));
    assert_eq!(fs::read_dir(cwd)?.count(), 0);
    Ok(())
}

#[test]
fn lookup_in_sdd_never_runs_scripts() -> std::io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    fs::create_dir(cwd.join("scripts"))?;
    fs::write(cwd.join("init.config.sh"), "touch invoked\n")?;
    fs::write(cwd.join("scripts/harness"), "touch invoked\nexit 9\n")?;
    let answer = guide(cwd, &["guia", "Verificacion", "COMPLETA"]);
    for item in [
        "Verificación completa",
        "Cómo usarla",
        "Después",
        "harness check --fresh",
    ] {
        assert!(answer.contains(item), "{item}");
    }
    assert_eq!(answer.matches("Cómo usarla").count(), 1);
    let category = guide(cwd, &["guia", "pruebas"]);
    assert!(category.contains("Comprobar entrega"));
    assert!(category.contains("Auditoría local"));
    assert!(!category.contains("Configurar pruebas"));
    let capacities = guide(cwd, &["guia", "resources"]);
    assert!(capacities.contains("harness resources"));
    Ok(())
}

#[test]
fn lookup_in_roblox_never_installs_tools_or_starts_the_project() -> std::io::Result<()> {
    let folder = tempfile::tempdir()?;
    let cwd = folder.path();
    fs::create_dir_all(cwd.join("tools/rbx"))?;
    fs::write(
        cwd.join("harness.py"),
        "from pathlib import Path\nPath('invoked').touch()\nraise SystemExit(9)\n",
    )?;
    let setup = guide(cwd, &["guia", "deps", "--install", "--tools"]);
    for item in ["Roblox", "Rojo", "Lune", "harness deps --install --tools"] {
        assert!(setup.contains(item), "{item}");
    }
    let test = guide(cwd, &["guide", "rapida", "medir"]);
    assert!(test.contains("Medir prueba rápida"));
    let build = guide(cwd, &["guia", "compilar", "juego"]);
    assert!(build.contains("build/game.rbxlx"));
    assert!(!cwd.join(".rbx").exists());
    Ok(())
}
