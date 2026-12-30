use crate::project::{execute, local, native, shell, Kind, Project};
use anyhow::{bail, ensure, Context, Result};
use clap::Args;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Args)]
pub struct Install {
    /// Directorio de destino. Para Roblox, debe ser nuevo
    pub destination: PathBuf,
    /// Clon local de harness-ssd-template o roblox-sdd-harness
    #[arg(long)]
    pub source: PathBuf,
    /// Nombre del proyecto. SDD adapta el nombre de la carpeta si no se indica
    #[arg(long)]
    pub name: Option<String>,
    /// Plan JSON de Roblox en lugar del borrador
    #[arg(long, conflicts_with = "name")]
    pub plan: Option<PathBuf>,
    /// Mostrar los pasos sin escribir
    #[arg(long)]
    pub dry_run: bool,
    /// Aceptar instalación sin diálogos
    #[arg(long)]
    pub yes: bool,
}

pub fn confirm(question: &str) -> Result<bool> {
    ensure!(
        io::stdin().is_terminal() && io::stderr().is_terminal(),
        "Hace falta confirmación interactiva o autorización explícita"
    );
    eprint!("{question} [s/N] ");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_lowercase().as_str(),
        "s" | "sí" | "si" | "yes" | "y"
    ))
}

fn valid_name(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

// SDD inserts this identifier in shell configuration. Only derive the
// default, keeping explicit --name values subject to strict validation.
fn sdd_identifier(folder: &str) -> String {
    let slug = folder
        .split(|c: char| !c.is_ascii_alphanumeric() && !"-_.".contains(c))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let name = slug.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
    if name.is_empty() {
        "Proyecto".to_owned()
    } else {
        name.to_owned()
    }
}

pub fn run(base: &Path, requested: Option<Kind>, opt: &Install) -> Result<i32> {
    let src = base
        .join(&opt.source)
        .canonicalize()
        .context("Falta el clon de origen")?;
    let kind = if src.join("harness.py").is_file() && src.join("tools/rbx").is_dir() {
        Kind::Roblox
    } else if src.join("apply-template.sh").is_file() && src.join("template").is_dir() {
        Kind::Sdd
    } else {
        bail!("Se esperaba la raíz del clon de una de las dos plantillas");
    };
    ensure!(
        requested.is_none() || requested == Some(kind),
        "Origen y adaptador no coinciden"
    );
    let raw = base.canonicalize()?.join(&opt.destination);
    let dst = if raw.exists() {
        raw.canonicalize()?
    } else {
        let parent = raw
            .parent()
            .context("Falta la carpeta padre")?
            .canonicalize()?;
        parent.join(raw.file_name().context("Nombre de destino vacío")?)
    };
    ensure!(
        !dst.starts_with(&src) && !src.starts_with(&dst),
        "Separa origen y destino"
    );
    let default_name;
    let name = match &opt.name {
        Some(name) => name.as_str(),
        None => {
            let folder = dst
                .file_name()
                .and_then(|s| s.to_str())
                .context("Indica --name")?;
            if kind == Kind::Sdd {
                default_name = sdd_identifier(folder);
                &default_name
            } else {
                folder
            }
        }
    };
    ensure!(
        !name.is_empty() && !name.starts_with('-') && !name.chars().any(char::is_control),
        "Nombre inválido"
    );
    #[cfg(windows)]
    if !opt.dry_run && !crate::deps::prepare()? {
        return Ok(0);
    }
    let mut cmd;
    let mut init_git = false;
    match kind {
        Kind::Roblox => {
            ensure!(!dst.try_exists()?, "Roblox necesita un directorio nuevo");
            cmd = Project::find(&src, Some(kind))?.command();
            cmd.arg("new").arg(native(&dst));
            if let Some(plan) = &opt.plan {
                cmd.arg("--plan")
                    .arg(native(&base.join(plan).canonicalize()?));
            } else {
                cmd.arg("--name").arg(name);
            }
        }
        Kind::Sdd => {
            ensure!(opt.plan.is_none(), "--plan es exclusivo de Roblox");
            ensure!(
                valid_name(name),
                "Usa --name con letras ASCII, dígitos, punto, guion o guion bajo"
            );
            ensure!(
                !dst.exists() || dst.is_dir(),
                "El destino no es una carpeta"
            );
            ensure!(
                !dst.join("scripts/harness").exists() && !dst.join("harness.py").exists(),
                "Ya existe un harness. Usa update para consultar la actualización"
            );
            init_git = !dst.join(".git").exists();
            if init_git {
                ensure!(
                    !dst.ancestors().skip(1).any(|dir| dir.join(".git").exists()),
                    "El destino está dentro de un repositorio. Elige su raíz u otra carpeta"
                );
            }
            cmd = shell();
            local(&mut cmd)
                .current_dir(native(&src))
                .arg("apply-template.sh");
            if !opt.yes {
                cmd.arg("--preguntar");
            }
            cmd.arg(native(&dst)).arg(name);
        }
    }
    println!(
        "{} · {} → {}",
        kind.label(),
        native(&src).display(),
        native(&dst).display()
    );
    if init_git {
        println!("Se inicializará Git en el destino.");
    }
    println!(
        "Orden: {:?} {:?}",
        cmd.get_program(),
        cmd.get_args()
            .skip_while(|arg| kind == Kind::Sdd && *arg != "apply-template.sh")
            .collect::<Vec<_>>()
    );
    if opt.dry_run || (!opt.yes && !confirm("¿Instalar desde esta copia de confianza?")?) {
        return Ok(0);
    }
    if init_git {
        fs::create_dir_all(&dst)?;
        let mut git = Command::new("git");
        local(&mut git)
            .current_dir(native(&dst))
            .args(["init", "-b", "main"]);
        let code = execute(&mut git)?;
        if code != 0 {
            return Ok(code);
        }
    }
    let code = execute(&mut cmd)?;
    if code == 0 {
        println!(
            "Entra en {} y ejecuta harness doctor.",
            native(&dst).display()
        );
        if kind == Kind::Sdd {
            println!("Si ya hay historial, crea una rama de trabajo antes de confirmar la instalación. \
                En un repo nuevo revisa el primer commit antes de crear la rama. Activa hooks y revisa setup.");
        } else {
            println!("Revisa el diseño con harness plan. La instalación de herramientas se solicita por separado.");
        }
    }
    Ok(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_for_template() {
        assert!(valid_name("web-v2.1_ok"));
        assert_eq!(sdd_identifier("Inicio Rust"), "Inicio-Rust");
        assert_eq!(sdd_identifier("..Mi app & archivos"), "Mi-app-archivos");
        assert_eq!(sdd_identifier("東京"), "Proyecto");
        assert_eq!(sdd_identifier("web-v2.1_ok"), "web-v2.1_ok");
        for value in ["-f", "", "$(date)", "x\"y", "a/b", "..", "x\ny"] {
            assert!(!valid_name(value));
        }
    }
}
