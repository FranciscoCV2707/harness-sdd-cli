//! OpenFactory v1.24. The callback never calls OpenFactory, the project, or Git.
use crate::{
    project::{self, Kind, Project},
    snapshot, team,
};
use anyhow::{ensure, Context, Result};
use clap::{Args, Subcommand};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Args)]
pub struct Output {
    /// Imprimir el informe JSON completo en la terminal local
    #[arg(long)]
    json: bool,
}

#[derive(Subcommand)]
pub enum Factory {
    /// Exportar el estado local. Funciona sin Node ni OpenFactory
    Status(Output),
    /// Imprimir la entrada JSON para ~/.openfactory/factories/ sin escribir nada
    Config,
    /// Dar de alta esta carpeta en OpenFactory sin reemplazar registros
    Register { name: String },
    /// Revisar la configuración del proyecto
    Audit(Output),
    /// Auditoría con historial del proyecto
    Report(Output),
    /// Comparar entregas de las últimas dos semanas
    Pace(Output),
    /// Conteo local por cuenta de este equipo y periodo anterior
    Usage {
        #[arg(long, default_value = "7", value_parser = ["7","30"])]
        days: String,
        #[command(flatten)]
        output: Output,
    },
    /// Consultar las cuotas mediante los clientes configurados en este equipo
    Accounts(Output),
    /// Comparar métricas exportadas con los límites de .openfactory.json
    Watch {
        #[arg(long)]
        facts: PathBuf,
        #[command(flatten)]
        output: Output,
    },
}

// OpenFactory's watch requires a parseable UTC instant. No external date process.
fn utc(seconds: u64) -> Result<String> {
    ensure!(seconds < 253402300800, "Fecha fuera de rango");
    let mut days = seconds / 86400;
    let mut year = 1970;
    let leap = |y| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    loop {
        let n = if leap(year) { 366 } else { 365 };
        if days < n {
            break;
        }
        year += 1;
        days -= n;
    }
    let feb = if leap(year) { 29 } else { 28 };
    let mut month = 1;
    for n in [31, feb, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < n {
            break;
        }
        month += 1;
        days -= n;
    }
    Ok(format!(
        "{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}Z",
        days + 1,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60
    ))
}

fn read_record(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path)?;
    const LIMIT: u64 = 256 * 1024;
    ensure!(
        meta.file_type().is_file() && meta.len() <= LIMIT,
        "Registro de equipo no válido"
    );
    let mut data = String::new();
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_string(&mut data)?;
    ensure!(
        data.len() as u64 <= LIMIT,
        "Registro de equipo demasiado grande"
    );
    Ok(data)
}

// Only identifiers and known agent names enter the callback. No prompts, file
// contents, approval text or logs. Treat local reservations as claims, not proof
// that a Herdr process is still alive.
#[derive(Default)]
struct Claim {
    agent: String,
    attention: bool,
}

fn claims(p: &Project) -> Result<BTreeMap<String, Claim>> {
    let mut out = BTreeMap::new();
    let mut dir = p.root.clone();
    let parts: &[&str] = match p.kind {
        Kind::Sdd => &[".agent-team", "state"],
        Kind::Roblox => &[".agent-team", "native", "crew"],
    };
    for part in parts {
        dir.push(part);
        match fs::symlink_metadata(&dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(out),
            meta => ensure!(meta?.file_type().is_dir(), "Directorio de equipo inseguro"),
        }
    }
    for (i, item) in fs::read_dir(dir)?.enumerate() {
        ensure!(i < 2048, "Demasiados registros para consultar");
        let file = item?;
        let name = file.file_name().to_string_lossy().to_string();
        if team::id(&name).is_err() {
            continue;
        }
        let (task, claim) = match p.kind {
            Kind::Sdd => {
                let data = read_record(&file.path())?;
                let field =
                    |key: &str| data.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("");
                let attention = !field("attention=").is_empty()
                    || p.root
                        .join(".agent-team")
                        .join(format!("launch-{name}"))
                        .try_exists()?
                    || field("stopped=") == "1"
                    || field("stop_requested=") == "1";
                if !attention && field("agent=").is_empty() {
                    continue;
                }
                (
                    name,
                    Claim {
                        agent: field("agent=").to_string(),
                        attention,
                    },
                )
            }
            Kind::Roblox => {
                if name.len() != 24 || !name.bytes().all(|b| b.is_ascii_hexdigit()) {
                    continue;
                }
                ensure!(file.file_type()?.is_dir(), "Carpeta de ticket insegura");
                let value: Value =
                    serde_json::from_str(&read_record(&file.path().join("record.json"))?)?;
                ensure!(value["ticket"] == name, "Ticket inconsistente");
                let stage = value["status"].as_str().context("Reserva sin estado")?;
                if matches!(stage, "integrated" | "retired") {
                    continue;
                }
                let slug = value["slug"].as_str().context("Reserva sin tarea")?;
                let agent = value["agent"].as_str().unwrap_or("").to_owned();
                let attention = !matches!(stage, "reserved" | "sending" | "reviewing" | "merging")
                    || value["uncertain"] == true;
                (team::id(slug)?.to_owned(), Claim { agent, attention })
            }
        };
        // A Roblox feature can have several tickets, one per file. Show
        // the feature once and retain any outstanding review on its tickets.
        out.entry(task)
            .and_modify(|old: &mut Claim| {
                old.attention |= claim.attention;
                if old.agent != claim.agent {
                    old.agent.clear();
                }
            })
            .or_insert(claim);
    }
    Ok(out)
}

pub fn status(p: &Project) -> Result<Value> {
    let rows = p.board()?;
    let mut active = claims(p)?;
    let mut working = vec![];
    let mut needs = vec![];
    let mut done = 0;
    let mut ready = 0;
    for (i, row) in rows.iter().enumerate() {
        let name = row["name"].as_str().unwrap_or_default();
        let claim = active.remove(name);
        let state = row["status"].as_str().unwrap_or_default();
        done += usize::from(state == "done");
        ready += usize::from(state == "spec_ready");
        let agent = claim
            .as_ref()
            .map(|c| c.agent.as_str())
            .or(row["agent"].as_str());
        let who = match agent {
            Some(
                a @ ("codex" | "claude" | "kilo" | "opencode" | "agy" | "antigravity" | "gemini"),
            ) => a,
            _ => p.kind.label(),
        };
        let id = row["external_id"].as_str().unwrap_or(name);
        let what = team::id(id)
            .map(String::from)
            .unwrap_or_else(|_| format!("Tarea {}", i + 1));
        let review = claim.as_ref().is_some_and(|c| c.attention)
            || row["blocked"] == true
            || (claim.is_some() && state == "done");
        if review || !matches!(state, "pending" | "spec_ready" | "in_progress" | "done") {
            needs.push(json!({"who":who,"what":what,"why":"Revisar estado o aprobación en el harness","closed":true}));
        } else if state == "in_progress" || claim.is_some() {
            working.push(json!({"who":who,"what":what}));
        }
    }
    if !active.is_empty() {
        needs.push(json!({"who":p.kind.label(),"what":"Hay reservas fuera del tablero","why":"Revisa harness team status","closed":true}));
    }
    let at = utc(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())?;
    let history = crate::journal::summary(p).ok();
    if let Some(summary) = &history {
        if summary["uncertain"].as_u64().unwrap_or(0) > 0 {
            needs.push(json!({"who":p.kind.label(),"what":"Envío sin confirmar","why":"Revisar history y team status","closed":true}));
        }
        if summary["last_check"].as_i64().is_some_and(|code| code != 0) {
            needs.push(json!({"who":p.kind.label(),"what":"Falló la última prueba nocturna","why":"Revisar history y repetir la comprobación","closed":true}));
        }
    }
    let mut facts = [
        ("tasks", rows.len()),
        ("done", done),
        ("spec-ready", ready),
        ("working", working.len()),
        ("needs", needs.len()),
    ]
    .map(|(id, n)| json!({"id":id,"value":n,"at":at}))
    .to_vec();
    if let Some(history) = history {
        if let (Some(code), Some(ts)) = (
            history["last_check"].as_i64(),
            history["checked_at"].as_u64(),
        ) {
            facts.push(json!({"id":"check-exit","value":code,"at":utc(ts)?}));
        }
    }
    Ok(json!({"facts":facts,"working":working,"needs":needs}))
}

fn config(p: &Project) -> Result<Value> {
    let executable = env::current_exe()?;
    ensure!(
        p.root.to_str().is_some() && executable.to_str().is_some(),
        "La configuración requiere rutas UTF-8"
    );
    let name = p
        .root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(p.kind.label());
    Ok(
        json!({"name":name,"folder":p.root,"status":[executable,"--kind",p.kind.label(),"factory","status","--json"]}),
    )
}

fn register(p: &Project, name: &str) -> Result<Value> {
    team::id(name)?;
    let base = env::var_os("OPENFACTORY_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|d| d.join(".openfactory")))
        .context("Define OPENFACTORY_HOME fuera del proyecto")?;
    ensure!(
        base.is_absolute() && !base.starts_with(&p.root),
        "Usa una ruta absoluta de usuario fuera del proyecto"
    );
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    let registry = base.join("factories");
    builder.create(&registry)?;
    ensure!(
        fs::symlink_metadata(&registry)?.is_dir() && !registry.canonicalize()?.starts_with(&p.root),
        "Registro de OpenFactory inseguro"
    );
    let path = registry.join(format!("{name}.json"));
    let mut entry = config(p)?;
    entry["name"] = json!(name);
    for file in fs::read_dir(&registry)? {
        let file = file?.path();
        if file.extension().is_some_and(|ext| ext == "json") {
            let existing: Value = serde_json::from_str(&read_record(&file)?)?;
            if existing["folder"] == entry["folder"] {
                ensure!(existing==entry,"Esta carpeta ya está registrada. Compara factory config con el archivo existente");
                return Ok(json!({"file":file,"created":false}));
            }
        }
    }
    let mut tmp = tempfile::NamedTempFile::new_in(&registry)?;
    serde_json::to_writer_pretty(&mut tmp, &entry)?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(&path)
        .context("No se pudo crear el registro sin sobrescribir otro. Usa otro nombre")?;
    Ok(json!({"file":path,"created":true}))
}

fn command(p: &Project) -> Result<Command> {
    // npm uses a .cmd shim on Windows. Invoke Node directly when available.
    let path = env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<_> = env::split_paths(&path)
        .filter(|d| d.is_absolute())
        .filter(|d| d.canonicalize().is_ok_and(|v| !v.starts_with(&p.root)))
        .collect();
    let script = env::var_os("HARNESS_OPENFACTORY_CLI")
        .map(PathBuf::from)
        .or_else(|| {
            cfg!(windows)
                .then(|| {
                    dirs.iter()
                        .map(|d| d.join("node_modules/@agentlylabs/openfactory/src/cli.mjs"))
                        .find(|f| f.is_file())
                })
                .flatten()
        });
    // Never fall back to a command in the current project, including when all
    // entries of PATH have been filtered out or a shim resolves back inside it.
    let program = if script.is_some() {
        "node"
    } else {
        "openfactory"
    };
    let binary = dirs
        .iter()
        .map(|d| d.join(format!("{program}{}", env::consts::EXE_SUFFIX)))
        .find(|f| f.is_file() && f.canonicalize().is_ok_and(|v| !v.starts_with(&p.root)))
        .with_context(|| format!("Falta {program} en el PATH fuera del proyecto"))?;
    let mut cmd = Command::new(binary);
    if let Some(script) = script {
        ensure!(
            script.is_absolute() && script.is_file(),
            "HARNESS_OPENFACTORY_CLI debe ser la ruta absoluta a src/cli.mjs"
        );
        cmd.arg(script);
    }
    project::local(&mut cmd)
        .current_dir(&p.root)
        .env("PATH", env::join_paths(dirs)?)
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .env("NoDefaultCurrentDirectoryInExePath", "1");
    Ok(cmd)
}

fn query(p: &Project, args: &[&str], seconds: u64) -> Result<Value> {
    let value =
        snapshot::query(command(p)?.args(args).arg("--json"), seconds).with_context(|| {
            format!(
                "OpenFactory {} no disponible. Revisa Node y la instalación",
                args[0]
            )
        })?;
    let valid = match args[0] {
        "audit" | "report" => {
            value["rows"].is_array() && value["met"].is_u64() && value["meets"].is_boolean()
        }
        "pace" => value
            .get("pace")
            .is_some_and(|v| v.is_null() || v["now"]["shipped"].is_u64()),
        "accounts" => value["accounts"].is_array() && value.get("days").is_none(),
        "usage" => {
            value["accounts"].is_array()
                && value["days"].as_u64().map(|n| n.to_string()).as_deref() == Some(args[2])
        }
        _ => false,
    };
    ensure!(
        value["version"] == 1 && valid,
        "Esquema incompatible de OpenFactory"
    );
    Ok(value)
}

pub fn audit(p: &Project) -> Result<Value> {
    query(p, &["audit"], 60)
}
pub fn pace(p: &Project) -> Result<Value> {
    query(p, &["pace"], 60)
}
pub fn accounts(p: &Project) -> Result<Value> {
    query(p, &["accounts"], 90)
}
pub fn usage(p: &Project, days: u8) -> Result<Value> {
    ensure!(matches!(days, 7 | 30), "Usa 7 o 30 días");
    query(p, &["usage", "--days", &days.to_string()], 180)
}

pub fn lines(v: &Value) -> Vec<String> {
    if let Some(rows) = v["rows"].as_array() {
        let mut out = vec![format!(
            "OpenFactory · {} de {} criterios cubiertos",
            v["met"],
            rows.len()
        )];
        for row in rows
            .iter()
            .filter(|r| r["state"] != "pass" && r["state"] != "skip")
        {
            let id = row["id"]
                .as_str()
                .and_then(|s| team::id(s).ok())
                .unwrap_or("criterio");
            let label = if row["state"] == "fail" {
                "Falla"
            } else {
                "Revisar"
            };
            out.push(format!("{label} · {id}"));
        }
        return out;
    }
    if let Some(accounts) = v["accounts"].as_array() {
        let mut out = vec![format!(
            "OpenFactory · {} cuentas en este equipo",
            accounts.len()
        )];
        for (i, account) in accounts.iter().enumerate() {
            let label = format!("Cuenta {}", i + 1);
            if v.get("days").is_some() {
                let last = account["days"].as_array().and_then(|ds| ds.last());
                let partial = if account["partial"] == true || account["incomplete"] == true {
                    " · parcial"
                } else {
                    ""
                };
                let note = last.and_then(|d| d["tokens"].as_u64()).map_or_else(
                    || "sin lectura".into(),
                    |n| format!("{n} tokens el último día registrado"),
                );
                out.push(format!("{label} · {note}{partial}"));
            } else {
                let agent = account["agent"]
                    .as_str()
                    .filter(|s| {
                        [
                            "Claude Code",
                            "Codex",
                            "Antigravity CLI",
                            "Gemini CLI",
                            "Grok Build",
                            "OpenCode",
                        ]
                        .contains(s)
                    })
                    .unwrap_or("Cliente");
                let left = account["limits"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|l| l["left"].as_f64())
                    .filter(|v| (0.0..=100.0).contains(v))
                    .reduce(f64::min);
                let note = match left {
                    Some(n) if account["state"] == "in" => {
                        format!("{n}% libre en la ventana más limitada")
                    }
                    _ => "sin lectura".into(),
                };
                out.push(format!("{label} · {agent} · {note}"));
            }
        }
        return out;
    }
    if let Some(pace) = v.get("pace") {
        if pace.is_null() {
            return vec!["OpenFactory · sin historial de entregas".into()];
        }
        let partial = if pace["partial"] == true {
            " · parcial"
        } else {
            ""
        };
        return vec![
            format!(
                "Entregas en 7 días · {} · semana anterior {}{partial}",
                pace["now"]["shipped"], pace["before"]["shipped"]
            ),
            format!(
                "Reparaciones {} · reversiones {}",
                pace["now"]["repairs"], pace["now"]["undone"]
            ),
        ];
    }
    v["facts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| format!("{} · {}", f["id"].as_str().unwrap_or("?"), f["value"]))
        .collect()
}

pub fn run(p: &Project, op: Factory) -> Result<i32> {
    let (v, output) = match op {
        Factory::Register { name } => {
            println!("{}", register(p, &name)?);
            return Ok(0);
        }
        Factory::Config => {
            println!("{}", serde_json::to_string_pretty(&config(p)?)?);
            return Ok(0);
        }
        Factory::Status(o) => (status(p)?, o),
        Factory::Audit(o) => (audit(p)?, o),
        Factory::Report(o) => (query(p, &["report"], 60)?, o),
        Factory::Pace(o) => (pace(p)?, o),
        Factory::Usage { days, output } => (usage(p, days.parse()?)?, output),
        Factory::Accounts(o) => (accounts(p)?, o),
        Factory::Watch { facts, output } => {
            let file = p.root.join(facts).canonicalize()?;
            ensure!(
                file.is_file() && file.metadata()?.len() <= 4 * 1024 * 1024,
                "Se necesita un archivo de métricas de hasta 4 MiB"
            );
            let mut cmd = command(p)?;
            cmd.args(["watch", "--facts"]).arg(file);
            if output.json {
                cmd.arg("--json");
            }
            // Keep OpenFactory's alert exit code (1) and its accompanying report.
            return project::execute(&mut cmd);
        }
    };
    if output.json {
        println!("{v}");
    } else {
        println!("{}", lines(&v).join("\n"));
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn watch_dates() {
        assert_eq!(utc(0).unwrap(), "1970-01-01T00:00:00Z");
        assert_eq!(utc(951782400).unwrap(), "2000-02-29T00:00:00Z");
        assert_eq!(utc(4107542399).unwrap(), "2100-02-28T23:59:59Z");
    }
    #[test]
    fn do_not_display_account_names_or_stale_quotas() {
        let v = json!({"accounts":[{"name":"secret","agent":"private","state":"out","limits":[{"left":99}]},{"state":"in","limits":[{"left":5},{"left":33}]}]});
        let text = lines(&v).join("\n");
        assert!(!text.contains("secret") && !text.contains("private") && !text.contains("99"));
        assert!(text.contains("5%"));
    }
}
