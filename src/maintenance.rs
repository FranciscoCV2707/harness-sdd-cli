use crate::project::{execute, local, native, shell, Kind, Project};
use crate::team::id;
use anyhow::{ensure, Context, Result};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::process::Command;

pub fn update(project: &Project, source: &Path, apply: bool) -> Result<i32> {
    let source = source
        .canonicalize()
        .context("Falta el origen de actualización")?;
    ensure!(
        !source.starts_with(&project.root) && !project.root.starts_with(&source),
        "Usa un clon separado del proyecto"
    );
    if project.kind == Kind::Roblox {
        ensure!(
            !apply,
            "Roblox no admite actualización en sitio. Crea una copia nueva con init --plan"
        );
        ensure!(
            source.join("harness.py").is_file() && source.join("tools/rbx").is_dir(),
            "Hace falta un clon Roblox"
        );
        println!("Diferencias en el lanzador y herramientas. No se modifica el juego.");
        let mut differences = false;
        for name in ["harness.py", "tools/rbx"] {
            let mut cmd = Command::new("git");
            local(&mut cmd)
                .args(["diff", "--no-index", "--no-ext-diff", "--stat", "--"])
                .arg(native(&project.root.join(name)))
                .arg(native(&source.join(name)));
            match execute(&mut cmd)? {
                0 => {}
                1 => differences = true,
                n => return Ok(n),
            }
        }
        if differences {
            println!(
                "Crea una copia nueva con init --plan y revisa las diferencias antes de migrar."
            );
        }
        return Ok(0);
    }
    ensure!(
        source.join("apply-template.sh").is_file() && source.join("template").is_dir(),
        "Falta la plantilla SDD en el origen"
    );
    if apply {
        let mut git = Command::new("git");
        let result = local(&mut git)
            .current_dir(&project.root)
            .args(["status", "--porcelain"])
            .output()?;
        ensure!(
            result.status.success() && result.stdout.is_empty(),
            "Guarda tus cambios antes de actualizar"
        );
    }
    let mut cmd = shell();
    local(&mut cmd)
        .current_dir(native(&source))
        .args(["apply-template.sh", "--upgrade"]);
    if !apply {
        cmd.arg("--dry-run");
    }
    cmd.arg(native(&project.root));
    execute(&mut cmd)
}

pub fn recover(p: &Project, value: &str, stopped: bool) -> Result<i32> {
    match p.kind {
        Kind::Sdd => {
            ensure!(!stopped, "En SDD se usa recover TAREA sin --stopped");
            p.run(&["team", "reconcile", id(value)?])
        }
        Kind::Roblox => {
            ensure!(
                stopped && value.len() == 24 && value.bytes().all(|c| c.is_ascii_hexdigit()),
                "Comprueba primero que el agente está detenido y usa recover TICKET --stopped"
            );
            p.run(&["crew", "recover", value, "--stopped"])
        }
    }
}

pub fn discover(base: &Path) -> Result<Vec<serde_json::Value>> {
    let mut found = vec![];
    for entry in fs::read_dir(base)? {
        let item = entry?;
        if !item.file_type()?.is_dir() {
            continue;
        }
        let path = item.path().canonicalize()?;
        if let Ok(project) = Project::find(&path, None) {
            if project.root == path {
                found.push(project.description());
            }
        }
    }
    found.sort_by_key(|v| v["root"].as_str().unwrap_or_default().to_string());
    Ok(found)
}

pub fn projects(base: &Path) -> Result<i32> {
    println!("{}", json!(discover(base)?));
    Ok(0)
}
