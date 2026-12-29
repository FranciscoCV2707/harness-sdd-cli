mod project;
mod skills;
mod team;
mod install;
mod tui;
mod snapshot;
mod menu;
use std::io::{self, IsTerminal};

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
    /// Perfil de recursos para esta invocación. Respeta las reglas del proyecto
    #[arg(long, value_enum, global = true)]
    power: Option<project::Power>,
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
    /// Pantalla interactiva. --live ejecuta lecturas en un proyecto de confianza
    Tui {
        #[arg(long)]
        live: bool,
        #[arg(long, default_value_t = 15, value_parser = clap::value_parser!(u64).range(5..=3600))]
        interval: u64,
    },
    /// Datos de monitorización nativos
    Snapshot,
    /// Herdr, coordinación y disponibilidad
    #[command(subcommand)]
    Team(team::Team),
    /// Ver qué puede avanzar y qué está bloqueado
    Plan,
    /// Capacidad y política de ejecución
    Resources,
    /// Rigor de SDD o ajuste persistente de rendimiento en Roblox
    Profile { name: Option<String> },
    /// Catálogo, búsqueda local e integridad
    #[command(subcommand)]
    Skills(skills::Skills),
    /// Consumo registrado y reservas. Sin consulta a proveedores
    Budget,
    /// Roblox. Fijar en cero el tope de gastos externos adicionales
    NoExtras {
        /// Tope mensual total, en centavos de USD, incluyendo suscripciones
        #[arg(long)]
        cents: u32,
    },
    /// Resumen de tokens de agentes
    Usage,
    // commands
}

fn app(cli: Cli) -> Result<i32> {
    if let Some(Action::Init(opt)) = &cli.command {
        return install::run(&cli.project, cli.kind, opt);
    }
    // preflight
    let mut p = Project::find(&cli.project, cli.kind)?;
    p.power = cli.power;
    let command = cli.command.unwrap_or_else(|| {
        if io::stdin().is_terminal() && io::stdout().is_terminal() {
            Action::Tui { live: false, interval: 15 }
        } else {
            Action::Board { json: false }
        }
    });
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
        Action::Tui { live, interval } => return tui::run(&p, live, interval),
        Action::Snapshot => println!("{}", snapshot::fetch(&p)?),
        Action::Team(t) => return team::run(&p, t),
        Action::Plan => return match p.kind {
            Kind::Sdd => p.run(&["team", "plan"]),
            Kind::Roblox => p.run(&["plan", "check", "--json"]),
        },
        Action::Resources => return match p.kind {
            Kind::Sdd => p.run(&["resources", "--json"]),
            Kind::Roblox => p.run(&["perf", "status"]),
        },
        Action::Profile { name } => return match (p.kind, name.as_deref()) {
            (Kind::Sdd, None) => p.run(&["profile"]),
            (Kind::Sdd, Some(s @ ("eco" | "lite" | "standard" | "full"))) => p.run(&["profile", s]),
            (Kind::Roblox, None) => p.run(&["perf", "status"]),
            (Kind::Roblox, Some(s @ ("auto" | "ultraeco" | "eco" | "balanceado" | "rendimiento"))) =>
                p.run(&["perf", "set", s]),
            _ => anyhow::bail!("Perfil desconocido para este proyecto. Consulta harness profile"),
        },
        Action::Skills(op) => return skills::run(&p, op),
        Action::Budget if p.kind == Kind::Roblox => return p.run(&["budget", "status"]),
        Action::NoExtras { cents } => {
            anyhow::ensure!(p.kind == Kind::Roblox, "Solo se aplica al presupuesto externo de Roblox");
            return p.run(&["budget", "configure", "--cents", &cents.to_string(), "--extras", "0"]);
        }
        Action::Budget | Action::Usage => {
            let data = snapshot::fetch(&p)?;
            println!("{}", serde_json::json!({
                "billing":data["billing"], "subscriptions":data["subscriptions"],
                "agents":data["agents"], "warnings": data["warnings"]
            }));
        }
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
