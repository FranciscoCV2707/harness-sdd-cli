//! One scheduler per project, independent client leases per account.
//! A recommendation never submits work. Only run/draft/resume start model turns.
mod engine;
mod panel;
mod prepare;
mod schedule;
mod state;
mod worker;

use crate::{
    assistant, home, install, journal,
    project::{self, Kind, Project},
    providers, roadmap, roles, routing, snapshot, team, trees,
};
use anyhow::{bail, ensure, Context, Result};
use clap::{Args, Subcommand};
use schedule::{Pick, Task};
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, path::Path, time::Duration};

#[derive(Args)]
pub struct Options {
    #[command(subcommand)]
    action: Option<Action>,
}
#[derive(Subcommand)]
enum Action {
    /// Confirmar qué cuentas cubren el trabajo, por un máximo de 24 horas
    Setup(Setup),
    /// Revisar, guardar el estado local en Git y preparar la rama de trabajo
    Checkpoint,
    /// Consultar las cuotas de las cuentas habilitadas sin enviar encargos
    Quota {
        #[arg(long)]
        json: bool,
    },
    /// Vista previa con recursos, conflictos y cuotas. Ejecuta el panel del proyecto de confianza
    Plan {
        #[arg(long)]
        json: bool,
        #[arg(long)]
        draft: bool,
    },
    /// Autorizar personalmente un lote de especificaciones y sus archivos exactos
    Approve { ids: Vec<String> },
    /// Preparar borradores faltantes sin autorizar ni implementar
    Draft(Run),
    /// Iniciar tareas autorizadas en copias Git. Puede consumir cuota incluida
    Run(Run),
    /// Retomar una pausa sin reenviar llamadas inciertas
    Resume(Run),
    /// Estado local, sin iniciar clientes ni leer scripts
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Ver en vivo las tareas, las cuotas y los avisos
    Watch,
    /// Pausar antes de la próxima asignación o integración
    Pause,
    /// Interrumpir los clientes activos y conservar sus copias para revisión
    Stop,
    /// Prioridad de 0 (urgente) a 3 (baja), para el próximo reparto
    Priority {
        id: String,
        #[arg(value_parser=clap::value_parser!(u8).range(0..=3))]
        level: u8,
    },
    /// Consultar una reserva interrumpida. --reviewed la libera sin borrar su copia
    Recover {
        id: String,
        #[arg(long)]
        reviewed: bool,
    },
}
#[derive(Args, Default)]
struct Setup {
    /// Cuentas incluidas, separadas por comas. Ejemplo: codex,claude,agy,opencode
    #[arg(long, value_delimiter = ',')]
    clients: Vec<String>,
    /// Modelo de tu plan Go con prefijo opencode-go/
    #[arg(long)]
    go_model: Option<String>,
    /// Confirmas que el uso está incluido y has deshabilitado extras y recargas
    #[arg(long, requires = "clients")]
    included_only: bool,
}
#[derive(Args, Clone, Debug)]
struct Run {
    /// Máximo simultáneo sujeto a cuota, archivos y capacidad del equipo
    #[arg(long,default_value_t=4,value_parser=clap::value_parser!(u8).range(1..=4))]
    workers: u8,
    /// Máximo de rondas de tareas nuevas
    #[arg(long,default_value_t=100,value_parser=clap::value_parser!(u16).range(1..=500))]
    rounds: u16,
    /// Máximo de segundos por llamada de IA
    #[arg(long,default_value_t=1800,value_parser=clap::value_parser!(u32).range(10..=86400))]
    timeout: u32,
    /// Límite de inactividad sin salida del cliente
    #[arg(long,default_value_t=900,value_parser=clap::value_parser!(u32).range(5..=86400))]
    idle: u32,
    /// Esperar una renovación de cuota hasta estos segundos, sin exceder el permiso
    #[arg(long,default_value_t=0,value_parser=clap::value_parser!(u32).range(0..=86400))]
    wait: u32,
    /// Confirmar ejecución en este proyecto de confianza
    #[arg(long)]
    yes: bool,
}
impl Default for Run {
    fn default() -> Self {
        Self {
            workers: 4,
            rounds: 100,
            timeout: 1800,
            idle: 900,
            wait: 0,
            yes: false,
        }
    }
}

fn setup(p: &Project, mut o: Setup) -> Result<()> {
    let root = state::dir(p)?;
    let _lock = state::lock(&root.join("run.lock"))?;
    if o.clients.is_empty() {
        println!("Activa solo los clientes que ya configuraste en harness ai. Codex (codex), Claude Code (claude), Antigravity (agy), OpenCode Go (opencode).");
        let line = assistant::input("Clientes separados por comas · Intro elige los cuatro")?;
        o.clients = if line.is_empty() {
            providers::IDS.map(String::from).to_vec()
        } else {
            line.split(',').map(|s| s.trim().to_string()).collect()
        };
    }
    for id in &mut o.clients {
        if id == "antigravity" {
            *id = "agy".into()
        }
        ensure!(
            providers::IDS.contains(&id.as_str()),
            "Elige codex, claude, agy u opencode"
        );
    }
    o.clients.sort();
    o.clients.dedup();
    if o.clients.iter().any(|s| s == "opencode") {
        if o.go_model.is_none() {
            o.go_model = Some(assistant::input(
                "Nombre exacto de tu modelo incluido en /models, con prefijo opencode-go/",
            )?);
        }
        ensure!(
            o.go_model
                .as_deref()
                .is_some_and(assistant::clients::go_model),
            "Indica --go-model opencode-go/ID con un modelo incluido en Go"
        );
    } else {
        ensure!(
            o.go_model.is_none(),
            "Activa OpenCode para elegir un modelo Go"
        );
    }
    println!(
        "Cuentas para este proyecto · {}. Máximo una sesión por cuenta. Permiso de 24 h.",
        o.clients.join(", ")
    );
    println!("En el proveedor desactiva recargas, créditos adicionales y uso de saldo. Para Codex evita también el saldo de créditos utilizables. Harness no puede controlar la facturación de tu cuenta. Una cuota desconocida bloquea el cliente.");
    println!("Solo en carpetas de confianza. La IA podrá leer el proyecto y editar su copia. El coordinador hará commits locales tras comprobar los cambios. No publica en GitHub.");
    if !o.included_only
        && !install::confirm(
            "¿Verificaste estas cuentas, modelos y gastos adicionales desactivados?",
        )?
    {
        return Ok(());
    }
    state::put(
        &root.join("policy.json"),
        &json!({"project":p.description(),"clients":o.clients,"go_model":o.go_model,"included_only":true,"expires":journal::now()?+86400}),
    )?;
    println!("Configurado. Consulta harness auto quota. Para Claude y Go consulta docs/cuotas.md. No se inició ningún encargo.");
    Ok(())
}

fn observe(p: &Project, id: &str) -> Value {
    let result = (|| -> Result<Value> {
        let lease = state::Lease::acquire(id)?;
        lease.free()?;
        providers::quota(p, id)
    })();
    result.unwrap_or_else(
        |e| json!({"reason":project::clean(&e.to_string()),"remaining":Value::Null}),
    )
}
fn readings(p: &Project) -> Result<Value> {
    let policy = state::policy(p)?;
    let mut q = json!({});
    std::thread::scope(|s| {
        let work: Vec<_> = policy["clients"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                let id = v.as_str().unwrap();
                (id, s.spawn(move || observe(p, id)))
            })
            .collect();
        for (id, job) in work {
            q[id] = job
                .join()
                .unwrap_or_else(|_| json!({"reason":"Consulta interrumpida"}));
        }
    });
    Ok(q)
}

fn policy_check(p: &Project) -> Result<()> {
    assistant::privacy(p)?;
    ensure!(
        roadmap::ready(p),
        "Aplica el plan actualizado antes de continuar"
    );
    if p.kind == Kind::Roblox {
        ensure!(
            roadmap::approved(p),
            "Revisa y aprueba personalmente el diseño de Roblox"
        );
    }
    Ok(())
}
pub(crate) fn scope_files(p: &Project, id: &str, row: &Value, draft: bool) -> Result<Vec<String>> {
    if draft {
        return Ok(["requirements", "design", "tasks", "traceability"]
            .map(|file| format!("specs/{id}/{file}.md"))
            .to_vec());
    }
    let mut files = row["files_affected"]
        .as_array()
        .context("Falta el alcance de archivos")?
        .iter()
        .map(|s| s.as_str().map(str::to_owned).context("Ruta inválida"))
        .collect::<Result<Vec<_>>>()?;
    ensure!(!files.is_empty(), "No hay archivos autorizados");
    let trace = format!("specs/{id}/traceability.md");
    ensure!(
        !files
            .iter()
            .any(|s| s.to_lowercase().starts_with("specs/") && *s != trace),
        "La tarea no puede editar otras especificaciones"
    );
    if !files.contains(&trace) {
        files.push(trace);
    }
    if p.kind == Kind::Sdd {
        ensure!(
            !files.iter().any(|f| f.eq_ignore_ascii_case("rbx.json")),
            "rbx.json es exclusivo de Roblox"
        )
    }
    if p.kind == Kind::Roblox {
        trees::game_scope(&p.root, id, &mut files)?;
    }
    trees::validate_scope(&files)?;
    Ok(files)
}

struct Round {
    picks: Vec<Pick>,
    report: Value,
}
fn plan(p: &Project, draft: bool, workers: usize, quotas: &Value, work: &Value) -> Result<Round> {
    policy_check(p)?;
    roadmap::ready_to_draft(p)?;
    let rows = p.board()?;
    if !draft && p.kind == Kind::Sdd && rows.iter().any(|row| row["status"] == "spec_ready") {
        ensure!(trees::test_configured(&p.root)?,"Configura TEST_CMD con una suite real en init.config.sh antes de pedir código. Abre harness auto y elige Preparar la base local");
    }
    let snapshot = snapshot::fetch(p)?;
    ensure!(schedule::available(&snapshot,p.kind,&rows),"Hay trabajo o cobros sin conciliar en el coordinador original. Revisa harness team status y harness history");
    let cap = schedule::capacity(p.kind, &snapshot, p.power, workers);
    let preferences = roles::preferences(p)?;
    let priority = state::get(&state::dir(p)?.join("priorities.json"))?.unwrap_or(json!({}));
    let mut tasks = Vec::new();
    let mut blocked = json!({});
    let mut seen = BTreeSet::new();
    let mut occupied = BTreeSet::new();
    for row in &rows {
        let name = team::id(row["name"].as_str().unwrap_or_default())?;
        ensure!(
            seen.insert(name.to_ascii_lowercase()),
            "Nombres repetidos en el tablero"
        );
        if !work[name].is_null() {
            occupied.extend(routing::paths(row));
        }
    }
    let mut remaining = 0;
    for row in &rows {
        let id = row["name"].as_str().unwrap();
        if row["status"] == "done" {
            continue;
        }
        remaining += 1;
        let candidate = (|| -> Result<Task> {
            ensure!(work[id].is_null(), "Reserva pendiente. Revisa auto status");
            if draft {
                ensure!(row["status"] == "pending", "Ya tiene especificación");
                let paths = scope_files(p, id, row, true)?;
                let existing = paths
                    .iter()
                    .filter(|path| p.root.join(path).symlink_metadata().is_ok())
                    .count();
                ensure!(
                    existing != paths.len(),
                    "Borrador existente. Usa auto approve"
                );
                ensure!(
                    existing == 0,
                    "Borrador parcial. Revisa specs/{id} antes de continuar"
                );
            } else {
                ensure!(
                    row["status"] == "spec_ready" && roadmap::covered(p, id)?,
                    "Falta aprobación vigente del lote"
                );
                ensure!(
                    row.get("depends_on")
                        .is_none_or(|v| v.as_array().is_some_and(|deps| deps.iter().all(|d| rows
                            .iter()
                            .any(|r| r["name"] == *d && r["status"] == "done")))),
                    "Esperando dependencias"
                );
            }
            ensure!(
                !routing::paths(row)
                    .iter()
                    .any(|path| routing::overlaps(&occupied, path)),
                "Otra copia tiene archivos en común"
            );
            let files = scope_files(p, id, row, draft)?;
            let default = if draft {
                "claude"
            } else {
                routing::specialty(row, p.kind).0
            };
            let role = match default {
                "agy" | "antigravity" => "design",
                "opencode" => "test",
                _ if draft => "spec",
                _ => "implement",
            };
            let preferred = preferences[role].as_str().unwrap_or(default);
            let preferred = if preferred == "antigravity" {
                "agy"
            } else {
                preferred
            };
            let pri = priority[id]
                .as_u64()
                .unwrap_or_else(|| match row["priority"].as_str() {
                    Some("P0") => 0,
                    Some("P2") => 2,
                    Some("P3") => 3,
                    _ => 1,
                })
                .min(3) as u8;
            let small = (!draft
                && files.len() <= 2
                && row["acceptance_criteria"]
                    .as_array()
                    .is_some_and(|a| a.len() == 1))
                || draft;
            Ok(Task {
                id: id.into(),
                files,
                mode: if draft {
                    "spec".into()
                } else {
                    "implement".into()
                },
                preferred: preferred.into(),
                priority: pri,
                small,
            })
        })();
        match candidate {
            Ok(t) => tasks.push(t),
            Err(e) => blocked[id] = json!(e.to_string()),
        }
    }
    let pending = tasks.len();
    let picks = schedule::schedule(tasks, quotas, cap, &mut blocked);
    let report = json!({"preview":true,"draft":draft,"capacity":cap,"resources":snapshot["resources"],
        "remaining":remaining,"eligible":pending,"reasons":routing::resources(p.kind,&snapshot)["reasons"],"blocked":blocked,"quotas":quotas,
        "assignments":picks.iter().map(Pick::info).collect::<Vec<_>>()});
    Ok(Round { picks, report })
}

fn priority(p: &Project, id: &str, level: u8) -> Result<()> {
    let id = team::id(id)?;
    ensure!(
        p.board()?.iter().any(|r| r["name"] == id),
        "Tarea desconocida"
    );
    let root = state::dir(p)?;
    let _lock = state::lock(&root.join("priority.lock"))?;
    let path = root.join("priorities.json");
    let mut v = state::get(&path)?.unwrap_or(json!({}));
    ensure!(v.is_object(), "Prioridades locales inválidas");
    v[id] = json!(level);
    state::put(&path, &v)?;
    println!("Se usará P{level} para {id} en el siguiente reparto.");
    Ok(())
}

fn signal(p: &Project, stop: bool) -> Result<()> {
    let root = state::dir(p)?;
    let name = if stop { "stop" } else { "pause" };
    state::put(&root.join(name), &json!(true))?;
    println!(
        "{}",
        if stop {
            "Se solicitó detener los clientes. Las copias y reservas se conservan."
        } else {
            "Se solicitó una pausa al terminar el trabajo en curso."
        }
    );
    Ok(())
}
fn approve(p: &Project, ids: &[String]) -> Result<bool> {
    let root = state::dir(p)?;
    let _lock = state::lock(&root.join("run.lock"))?;
    ensure!(
        state::load(p)?["work"].as_object().unwrap().is_empty(),
        "Hay copias pendientes. Revisa auto status antes de cambiar el lote."
    );
    roadmap::batch(p, ids)
}

fn checkpoint(p: &Project, guide: bool) -> Result<i32> {
    let root = state::dir(p)?;
    let _lock = state::lock(&root.join("run.lock"))?;
    ensure!(
        state::load(p)?["work"].as_object().unwrap().is_empty(),
        "Hay copias pendientes. Revisa auto status"
    );
    if guide {
        prepare::guide(p)?;
    }
    crate::checkpoint::save(p)
}

pub(crate) use panel::hub;
pub fn run(p: &Project, opts: Options) -> Result<i32> {
    match opts.action {
        None if home::tty() => panel::hub(p),
        None => {
            println!("{}", state::load(p)?);
            Ok(0)
        }
        Some(Action::Checkpoint) => checkpoint(p, false),
        Some(Action::Setup(o)) => setup(p, o).map(|_| 0),
        Some(Action::Quota { json }) => {
            let q = readings(p)?;
            if json {
                println!("{q}")
            } else {
                panel::quotas(&q)
            }
            Ok(0)
        }
        Some(Action::Approve { ids }) => approve(p, &ids).map(|_| 0),
        Some(Action::Plan { json, draft }) => {
            let s = state::load(p)?;
            let preview = plan(p, draft, 4, &readings(p)?, &s["work"])?;
            if json {
                println!("{}", preview.report)
            } else {
                panel::preview(&preview.report)
            }
            Ok(0)
        }
        Some(Action::Draft(o)) => engine::run(p, o, "draft"),
        Some(Action::Run(o)) => engine::run(p, o, "run"),
        Some(Action::Resume(o)) => engine::run(p, o, "resume"),
        Some(Action::Status { json }) => {
            let s = state::load(p)?;
            if json {
                println!("{s}")
            } else {
                panel::status(p, &s)
            }
            Ok(0)
        }
        Some(Action::Watch) => panel::watch(p, None),
        Some(Action::Stop) => signal(p, true).map(|_| 0),
        Some(Action::Pause) => signal(p, false).map(|_| 0),
        Some(Action::Priority { id, level }) => priority(p, &id, level).map(|_| 0),
        Some(Action::Recover { id, reviewed }) => state::recover(p, &id, reviewed).map(|_| 0),
    }
}
