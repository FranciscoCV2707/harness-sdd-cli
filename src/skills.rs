use crate::project::{clean, Kind, Project};
use crate::team::id;
use anyhow::{ensure, Result};
use clap::Subcommand;
use std::fs;

#[derive(Subcommand)]
pub enum Skills {
    List,
    Audit,
    Verify,
    /// Buscar dentro del catálogo instalado
    Search {
        query: String,
    },
    /// SDD. Comprobar las copias de clientes o actualizarlas con --apply
    Sync {
        #[arg(long)]
        apply: bool,
    },
    /// SDD. Registrar una skill propia que ya esté bajo .claude/skills
    AddLocal {
        name: String,
    },
    /// SDD. Instalar una revisión ya evaluada desde un repositorio HTTPS
    Install {
        name: String,
        url: String,
        revision: String,
        directory: String,
        #[arg(long)]
        reviewed: bool,
    },
    /// Roblox. Preparar una guía de Assistant sin instalarla en Studio
    Pack {
        name: String,
        alias: String,
    },
}

pub fn run(p: &Project, op: Skills) -> Result<i32> {
    use Kind::{Roblox, Sdd};
    match (p.kind, op) {
        (Sdd, Skills::List) => p.run(&["skills", "list"]),
        (Sdd, Skills::Audit) => p.run(&["skills", "audit"]),
        (Sdd, Skills::Verify) => p.run(&["skills", "verify"]),
        (Sdd, Skills::Sync { apply: true }) => p.run(&["skills", "sync-clients"]),
        (Sdd, Skills::Sync { apply: false }) => p.run(&["skills", "sync-clients", "--check"]),
        (Sdd, Skills::AddLocal { name }) => p.run(&["skills", "add-local", id(&name)?]),
        (
            Sdd,
            Skills::Install {
                name,
                url,
                revision,
                directory,
                reviewed,
            },
        ) => {
            ensure!(
                reviewed,
                "Comprueba la licencia, el origen y el contenido antes de usar --reviewed"
            );
            ensure!(
                url.starts_with("https://")
                    && !url.contains(['@', '?', '#'])
                    && !url.chars().any(char::is_whitespace),
                "Usa HTTPS sin credenciales ni consulta"
            );
            ensure!(
                revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit()),
                "Se necesita la revisión completa de 40 caracteres"
            );
            ensure!(
                !directory.is_empty()
                    && !directory.starts_with(['/', '-'])
                    && !directory.contains("..")
                    && directory
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"/_.-".contains(&b)),
                "Ruta inválida"
            );
            p.run(&[
                "skills",
                "install",
                id(&name)?,
                &url,
                &revision.to_lowercase(),
                &directory,
            ])
        }
        (Sdd, Skills::Search { query }) => {
            let mut matches = vec![];
            let dir = p.root.join(".claude/skills");
            let needle = query.to_lowercase();
            for item in fs::read_dir(dir)? {
                let item = item?;
                if !item.file_type()?.is_dir() {
                    continue;
                }
                let path = item.path().join("SKILL.md");
                if path.is_symlink() || !path.is_file() || path.metadata()?.len() > 1_048_576 {
                    continue;
                }
                let name = item.file_name().to_string_lossy().into_owned();
                if name.to_lowercase().contains(&needle)
                    || fs::read_to_string(path)?.to_lowercase().contains(&needle)
                {
                    matches.push(clean(&name));
                }
            }
            matches.sort();
            println!("{}", serde_json::to_string(&matches)?);
            Ok(0)
        }
        (Roblox, Skills::List) => p.run(&["skills", "--list", "--offline", "--json"]),
        (Roblox, Skills::Audit | Skills::Verify) => {
            p.run(&["skills", "--audit", "--offline", "--json"])
        }
        (Roblox, Skills::Search { query }) => {
            p.run(&["skills", &format!("--query={query}"), "--offline", "--json"])
        }
        (Roblox, Skills::Pack { name, alias }) => {
            p.run(&["skill-pack", id(&name)?, "--project", id(&alias)?])
        }
        _ => anyhow::bail!("Operación de skills incompatible con {}", p.kind.label()),
    }
}
