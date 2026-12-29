use crate::project::{Kind, Project};
use anyhow::{ensure, Result};
use clap::Subcommand;

#[derive(Subcommand)]
pub enum Team {
    /// Disponibilidad de Herdr y clientes
    Doctor,
    /// Tareas, sesiones o reservas
    Status,
    /// Plan sin lanzamiento. En Roblox se puede indicar un ID concreto
    Plan { id: Option<String> },
    /// Disponibilidad local declarada, sin modificar la cuenta
    Quota,
    /// Propuesta de equipo. En Roblox es una simulación
    Propose,
    /// Iniciar con suscripciones ya verificadas por el titular
    Run {
        /// Confirma que hay cuota incluida y recargas desactivadas
        #[arg(long)]
        included: bool,
    },
}

pub fn id(s: &str) -> Result<&str> {
    ensure!(!s.is_empty() && s.len() <= 128 && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)), "Identificador inválido");
    Ok(s)
}

pub fn run(p: &Project, action: Team) -> Result<i32> {
    use Kind::{Roblox, Sdd};
    match (p.kind, action) {
        (Sdd, Team::Doctor) => p.run(&["team", "doctor"]),
        (Roblox, Team::Doctor) => p.run(&["crew", "doctor"]),
        (Sdd, Team::Status) => p.run(&["team", "status"]),
        (Roblox, Team::Status) => p.run(&["crew", "status"]),
        (Sdd, Team::Plan { id: task }) => {
            ensure!(task.is_none(), "En SDD el plan es global. Usa team plan sin ID");
            p.run(&["team", "plan"])
        }
        (Roblox, Team::Plan { id: Some(task) }) => p.run(&["team", "plan", id(&task)?, "--json"]),
        (Roblox, Team::Plan { id: None }) => p.run(&["crew", "start"]),
        (Sdd, Team::Quota) => p.run(&["team", "quota"]),
        (Roblox, Team::Quota) => p.run(&["team", "quota", "--json"]),
        (Sdd, Team::Propose) => p.run(&["team", "propose"]),
        (Roblox, Team::Propose) => p.run(&["crew", "start"]),
        (_, Team::Run { included }) => {
            ensure!(included, "Primero comprueba la cuota, desactiva pagos adicionales y revisa team plan. \
                Solo si está cubierto, usa team run --included. Se enviará contexto a los clientes elegidos.");
            match p.kind {
                Sdd => p.run(&["team", "run"]),
                Roblox => p.run(&["crew", "start", "--execute"]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prevent_accidental_launch() {
        for kind in [Kind::Sdd, Kind::Roblox] {
            let p = Project { power: None, kind, root: ".".into() };
            assert!(run(&p, Team::Run { included: false }).unwrap_err().to_string().contains("--included"));
        }
        assert!(id("RBX-001").is_ok());
        for bad in ["--execute", "a\nb", "../repo", "x;cmd", ""] {
            assert!(id(bad).is_err());
        }
    }
}
