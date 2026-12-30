//! Optional preparation of a new SDD project, always before batch approval.
use super::*;
use std::io::Write;

/// Edit only an unambiguous stock setting. Preserve line endings and mode.
fn revise(p: &Project, path: &str, from: &str, to: &str) -> Result<()> {
    let file = p.root.join(path);
    ensure!(
        trees::regular(&p.root, path)? < 1024 * 1024,
        "Revisa el archivo de configuración"
    );
    let original = fs::read_to_string(&file)?;
    ensure!(
        original.lines().filter(|s| *s == from).count() == 1,
        "Ajusta {path} manualmente"
    );
    let next = original
        .split_inclusive('\n')
        .map(|line| {
            if line.trim_end_matches(['\r', '\n']) == from {
                line.replacen(from, to, 1)
            } else {
                line.into()
            }
        })
        .collect::<String>();
    let mut tmp = tempfile::NamedTempFile::new_in(file.parent().unwrap())?;
    tmp.as_file()
        .set_permissions(file.metadata()?.permissions())?;
    tmp.write_all(next.as_bytes())?;
    tmp.as_file().sync_all()?;
    ensure!(
        fs::read_to_string(&file)? == original,
        "Cambió {path} durante la revisión"
    );
    tmp.persist(file)?;
    Ok(())
}
fn test_command(root: &Path) -> Option<&'static str> {
    if !root.join("ARRANQUE.md").is_file() {
        return None;
    }
    [
        ("app/model.test.mjs", "node --test app/model.test.mjs"),
        ("app/test_main.py", "python3 -B -m unittest discover -s app"),
        (
            "app/Cargo.toml",
            "cargo test --offline --manifest-path app/Cargo.toml",
        ),
    ]
    .into_iter()
    .find_map(|(file, cmd)| root.join(file).is_file().then_some(cmd))
}

pub fn guide(p: &Project) -> Result<()> {
    roadmap::prepare_decisions(p)?;
    if p.kind != Kind::Sdd {
        return Ok(());
    }
    if !trees::test_configured(&p.root)? {
        if let Some(cmd) = test_command(&p.root) {
            println!("Prueba detectada en el ejemplo · {cmd}");
            if install::confirm("¿Guardar esta orden en TEST_CMD de init.config.sh?")? {
                revise(
                    p,
                    "init.config.sh",
                    "TEST_CMD=\"\"",
                    &format!("TEST_CMD=\"{cmd}\""),
                )?;
            }
        }
        if !trees::test_configured(&p.root)? {
            println!("Antes de aprobar el lote, define TEST_CMD en init.config.sh con las pruebas reales del proyecto. Para Python, por ejemplo, TEST_CMD=\"python3 -B -m unittest discover -s app\".");
        }
    }
    let profile = ".claude/agent-team.md";
    if state::policy(p).is_ok_and(|q| q["clients"].as_array().unwrap().len() == 4)
        && p.root.join("scripts/agent-team").is_file()
    {
        if p.root.join(profile).try_exists()?{
            println!("Se respeta el límite del proyecto. Para cuatro tareas simultáneas revisa max_parallel en {profile}.");
        } else if p.root.join(".claude").symlink_metadata().is_ok_and(|m|m.is_dir())
            && install::confirm("SDD admite tres plazas por defecto. ¿Ejecutar team propose y preparar max_parallel en 4 sin firmar el archivo?")?{
            ensure!(p.run(&["team","propose"])?==0,"Revisa harness team propose");
            let original="max_parallel: 3   # features a la vez";
            if fs::read_to_string(p.root.join(profile))?.lines().any(|l|l==original){
                revise(p,profile,original,"max_parallel: 4   # features a la vez")?;
                println!("Se prepararon cuatro plazas. Las cuotas y los recursos pueden reducirlas.");
            }else{
                println!("Se conservó el límite de la plantilla. Revisa {profile}.");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changes_only_the_exact_empty_setting() -> Result<()> {
        let root = tempfile::tempdir()?;
        let p = Project {
            root: root.path().into(),
            kind: Kind::Sdd,
            power: None,
        };
        let path = p.root.join("init.config.sh");
        let src = "# TEST_CMD=\"\"\r\nTEST_CMD=\"\"\r\n";
        fs::write(&path, src)?;
        revise(
            &p,
            "init.config.sh",
            "TEST_CMD=\"\"",
            "TEST_CMD=\"node --test\"",
        )?;
        assert!(trees::test_configured(&p.root)?);
        assert_eq!(
            fs::read_to_string(&path)?,
            "# TEST_CMD=\"\"\r\nTEST_CMD=\"node --test\"\r\n"
        );
        assert!(revise(&p, "init.config.sh", "TEST_CMD=\"\"", "other").is_err());
        Ok(())
    }
}
