//! User preferences and bounded, local-only handoffs. No provider calls.
use crate::{
    journal,
    project::{Kind, Project},
    routing, team,
};
use anyhow::{ensure, Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{Read, Write},
};

#[derive(Subcommand)]
pub enum Roles {
    /// Ver preferencias de este proyecto
    List,
    /// Preferir un cliente disponible para spec, implement, review, design o test
    Set { role: String, agent: String },
    /// Restaurar la selección automática de un rol
    Clear { role: String },
}

fn validate_role(role: &str) -> Result<()> {
    ensure!(
        matches!(role, "spec" | "implement" | "review" | "design" | "test"),
        "Usa spec, implement, review, design o test"
    );
    Ok(())
}
fn agent(kind: Kind, name: &str) -> Result<&str> {
    match (kind, name) {
        (_, "codex" | "claude" | "opencode") | (Kind::Sdd, "kilo") => Ok(name),
        (Kind::Sdd, "antigravity" | "agy") => Ok("agy"),
        (Kind::Roblox, "antigravity" | "agy") => Ok("antigravity"),
        _ => anyhow::bail!("Cliente no admitido por este proyecto"),
    }
}
pub fn preferences(p: &Project) -> Result<Value> {
    let file = journal::directory(p)?.join("roles.json");
    if !file.try_exists()? {
        return Ok(json!({}));
    }
    ensure!(
        fs::symlink_metadata(&file)?.is_file(),
        "Preferencias enlazadas"
    );
    let mut data = Vec::new();
    File::open(file)?.take(16385).read_to_end(&mut data)?;
    ensure!(data.len() <= 16384, "Preferencias demasiado grandes");
    let mut v: Value = serde_json::from_slice(&data)?;
    ensure!(
        v["project"] == p.description(),
        "Preferencias de otro proyecto"
    );
    for (r, a) in v["roles"].as_object().context("Preferencias inválidas")? {
        validate_role(r)?;
        agent(p.kind, a.as_str().context("Cliente inválido")?)?;
    }
    Ok(v["roles"].take())
}
pub fn run(p: &Project, cmd: Roles) -> Result<Value> {
    if matches!(cmd, Roles::List) {
        return preferences(p);
    }
    let dir = journal::directory(p)?;
    fs::create_dir_all(&dir)?;
    ensure!(
        fs::symlink_metadata(&dir)?.is_dir() && !dir.canonicalize()?.starts_with(&p.root),
        "Carpeta de usuario insegura"
    );
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("roles.lock"))?;
    lock.try_lock()?;
    let mut prefs = preferences(p)?;
    match cmd {
        Roles::Set { role, agent: name } => {
            validate_role(&role)?;
            prefs[role] = json!(agent(p.kind, &name)?);
        }
        Roles::Clear { role } => {
            validate_role(&role)?;
            prefs.as_object_mut().unwrap().remove(&role);
        }
        Roles::List => unreachable!(),
    }
    let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
    serde_json::to_writer_pretty(&mut temp, &json!({"project":p.description(),"roles":prefs}))?;
    temp.flush()?;
    temp.as_file().sync_all()?;
    temp.persist(dir.join("roles.json"))?;
    Ok(prefs)
}

// A handoff transports only validated identifiers and a command to retrieve
// context locally. Never send prompts, file contents or transcript fragments.
pub fn handoff(p: &Project, v: &Value, id: &str, role: &str, from: Option<&str>) -> Result<Value> {
    validate_role(role)?;
    let id = team::id(id)?;
    let board = p.board()?;
    let mut rows = board
        .iter()
        .filter(|r| r["name"] == id || r["external_id"] == id);
    let row = rows.next().context("Tarea inexistente")?;
    ensure!(rows.next().is_none(), "Tarea ambigua");
    let name = team::id(row["name"].as_str().unwrap_or_default())?;
    let external = if p.kind == Kind::Roblox {
        team::id(row["external_id"].as_str().context("Falta el ID Roblox")?)?
    } else {
        name
    };
    let prefs = preferences(p)?;
    let preferred = prefs[role].as_str().unwrap_or(match role {
        "review" | "spec" => "claude",
        "test" => "opencode",
        _ => "codex",
    });
    let active = v["tasks"]
        .as_array()
        .context("Falta inventario")?
        .iter()
        .filter(|t| {
            t["agent"]
                .as_str()
                .is_some_and(|a| !a.is_empty() && a != "-")
        })
        .collect::<Vec<_>>();
    let owner = active
        .iter()
        .find(|t| t["task"] == name || t["id"] == external)
        .and_then(|t| t["agent"].as_str())
        .map(|s| s.trim_end_matches(|c: char| c.is_ascii_digit()));
    let from = from.map(|s| agent(p.kind, s)).transpose()?.or(owner);
    let candidate = ["codex", "claude", "opencode", "kilo", "agy", "antigravity"]
        .into_iter()
        .filter(|&a| Some(a) != from && agent(p.kind, a).is_ok_and(|n| n == a))
        .filter(|a| {
            !active.iter().any(|t| {
                t["agent"]
                    .as_str()
                    .is_some_and(|s| s.trim_end_matches(|c: char| c.is_ascii_digit()) == *a)
            })
        })
        .filter_map(|a| routing::coverage(p.kind, v, a).map(|n| (a, n)))
        .filter(|(_, n)| *n >= 10.)
        .max_by_key(|(a, n)| (*a == preferred, *n as u64));
    let advice = if owner.is_some() || row["status"] == "in_progress" {
        "Conciliar el trabajo actual y liberar la reserva antes de transferir"
    } else if candidate.is_none() {
        "Sin alternativa con al menos 10 % de cuota observada"
    } else {
        "Revisar el contexto local y confirmar alcance, cuota y permisos"
    };
    Ok(
        json!({"task":name,"role":role,"from":from,"to":candidate.map(|c|c.0),
        "remaining_percent":candidate.map(|c|c.1),"next":advice,"submitted":false,
        "context": ["harness","brief",external], "reserved":owner.is_some(),
        "last_check":journal::summary(p)?["last_check"]}),
    )
}

// Defer an in-flight task to a person. Never cancel or forward an agent's work.
pub fn low_quota(v: &Value, kind: Kind) -> Vec<Value> {
    v["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            let task = team::id(t["task"].as_str()?).ok()?;
            let name = t["agent"]
                .as_str()?
                .trim_end_matches(|c: char| c.is_ascii_digit());
            let a = agent(kind, name).ok()?;
            let left = routing::coverage(kind, v, a);
            if left.is_none_or(|n| n > 0. && n < 10.) {
                Some(json!({"task":task,"agent":a,"next":["harness","handoff",task,"--from",a]}))
            } else {
                None
            }
        })
        .take(16)
        .collect()
}
