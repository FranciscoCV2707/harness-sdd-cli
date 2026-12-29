mod project;
mod install;

use anyhow::Result;
use clap::{Parser, Subcommand};
use project::{Kind, Project};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "harness", version, about = "Harness SDD y Roblox SDD en tu terminal")]
struct Cli {
    /// Carpeta del proyecto o de trabajo
    #[arg(short = 'C', long, default_value = ".", global = true)]
    project: PathBuf,
    /// Elegir adaptador explícitamente
    #[arg(long, value_enum, global = true)]
    kind: Option<Kind>,
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// Detectar raíz y adaptador sin ejecutar scripts
    Detect,
    /// Leer tareas locales sin iniciar herramientas
    Board {
        #[arg(long)]
        json: bool,
    },
    /// Consultar el estado nativo del harness
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Instalar una plantilla de confianza desde un clon local
    Init(install::Install),
    // commands
}

fn app(cli: Cli) -> Result<i32> {
    if let Some(Action::Init(opt)) = &cli.command {
        return install::run(&cli.project, cli.kind, opt);
    }
    // preflight
    let p = Project::find(&cli.project, cli.kind)?;
    let command = cli.command.unwrap_or(Action::Board { json: false });
    match command {
        Action::Detect => println!("{}", p.description()),
        Action::Board { json } => {
            let rows = p.board()?;
            if json {
                println!("{}", serde_json::to_string(&rows)?);
            } else {
                println!("{} · {} tareas", p.kind.label(), rows.len());
                for row in rows {
                    println!("{:14} {}", project::clean(row["status"].as_str().unwrap_or("?")), project::title(&row));
                }
            }
        }
        Action::Status { json } => {
            if json {
                return p.run(&["status", "--json"]);
            }
            return p.run(&["status"]);
        }
        Action::Init(_) => unreachable!(),
        // dispatch
    }
    Ok(0)
}

fn main() {
    let code = match app(Cli::parse()) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("harness: {e:#}");
            1
        }
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn valid_command_tree() {
        Cli::command().debug_assert();
    }
}
