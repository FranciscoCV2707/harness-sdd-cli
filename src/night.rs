//! Bounded supervision. The native harness owns worktree, approvals and agent lifetime.
use crate::{
    herdr, insights,
    journal::{self, Journal},
    overview,
    project::{self, Kind, Project},
    roles, routing, snapshot, team,
};
use anyhow::{ensure, Context, Result};
use clap::Args;
use serde_json::{json, Value};
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Args)]
pub struct Night {
    /// Muestras totales. Por defecto solo observar una vez
    #[arg(long, default_value_t=1, value_parser=clap::value_parser!(u32).range(1..=10080))]
    cycles: u32,
    /// Segundos mínimos entre muestras
    #[arg(long, default_value_t=60, value_parser=clap::value_parser!(u64).range(5..=3600))]
    interval: u64,
    /// Observar también esta sesión local. Cualquier bloqueo detiene el reparto
    #[arg(long)]
    session: Option<String>,
    /// Ejecutar check al inicio y ante cambios locales, incluidos los que aún no tienen commit
    #[arg(long)]
    check: bool,
    /// Auditar localmente el tablero y los archivos
    #[arg(long)]
    audit: bool,
    /// Reintentos exclusivos de pruebas locales fallidas con el mismo código fuente
    #[arg(long,requires="check",default_value_t=0,value_parser=clap::value_parser!(u8).range(0..=3))]
    retries: u8,
    /// Pedir una propuesta SDD o un trabajador directo Roblox en tareas aprobadas
    #[arg(long, requires = "included")]
    dispatch: bool,
    /// Confirma cobertura y recargas desactivadas para todo el intervalo
    #[arg(long, requires = "dispatch")]
    included: bool,
    /// Tope de nuevos trabajos por invocación
    #[arg(long,default_value_t=1,value_parser=clap::value_parser!(u16).range(1..=32))]
    max_starts: u16,
}

pub fn one_proposal(p: &Project) -> Result<i32> {
    supervise(
        p,
        Night {
            cycles: 1,
            interval: 60,
            session: None,
            check: false,
            audit: true,
            retries: 0,
            dispatch: true,
            included: true,
            max_starts: 1,
        },
    )
}

fn command(p: &Project, jobs: u64) -> Command {
    let mut cmd = p.command();
    for key in [
        "CARGO_BUILD_JOBS",
        "RUST_TEST_THREADS",
        "CMAKE_BUILD_PARALLEL_LEVEL",
        "GOMAXPROCS",
    ] {
        let cap = std::env::var(key)
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&n| n > 0)
            .unwrap_or(jobs);
        cmd.env(key, cap.min(jobs).to_string());
    }
    cmd.stdin(Stdio::null());
    cmd
}

fn run(cmd: &mut Command) -> Result<i32> {
    // stdout is reserved for the journal's JSON Lines protocol. Keep native
    // diagnostics on stderr and preserve failures instead of replaying jobs.
    project::execute(cmd.stdout(Stdio::null()))
}

fn activity(v: &Value, h: &Value) -> Value {
    let mut result = json!({});
    let mut add = |name: &str, state: &str| {
        if team::id(name).is_err() {
            return;
        }
        let n = &mut result[name][state];
        *n = json!(n.as_u64().unwrap_or_default() + 1);
    };
    // Pick one source per observation. Do not double-count a pane and a native task.
    if let Some(agents) = h["agents"].as_array() {
        for a in agents {
            let state = match a["agent_status"].as_str() {
                Some("working") => "working",
                Some("blocked") => "blocked",
                Some("idle" | "done") => "waiting",
                _ => "unknown",
            };
            add(a["agent"].as_str().unwrap_or("other"), state);
        }
    } else {
        for t in v["tasks"].as_array().into_iter().flatten() {
            let status = t["status"].as_str().or_else(|| t["state"].as_str());
            let state = match status {
                Some("assigned" | "asignada" | "running") => "working",
                Some("attention" | "atención" | "unconfirmed" | "paused" | "pausa" | "stopped") => {
                    "blocked"
                }
                _ => "unknown",
            };
            if let Some(name) = t["agent"].as_str() {
                add(name, state);
            }
        }
    }
    result
}

fn dispatch(
    p: &Project,
    journal: &mut Journal,
    snapshot: &Value,
    plan: &Value,
    sample: &mut Value,
) -> Result<i32> {
    let rb = p.kind == Kind::Roblox;
    let eligible = |a: &str| routing::eligible(p.kind, snapshot, a);
    let billing = &snapshot["billing"];
    if journal.data["starts"]
        .as_object()
        .unwrap()
        .values()
        .any(|s| s["state"] != "submitted")
    {
        sample["pause"] = json!("Envío incierto. Revisa history y concilia antes de continuar");
        return Ok(3);
    }
    if (!billing.is_null() && (billing["pending"] != 0 || billing["reserved_tokens"] != 0))
        || (!rb && billing.is_null())
    {
        sample["pause"] = json!("Verifica el consumo y las reservas");
        return Ok(3);
    }
    if rb
        && (!eligible("codex")
            || !eligible("claude")
            || snapshot["plan"]["approved"] != true
            || snapshot["plan"]["applied"] != true)
    {
        sample["pause"] =
            json!("Crew necesita plan aprobado y cuotas manuales vigentes de Codex y Claude");
        return Ok(3);
    }
    let assignments = plan["assignments"].as_array().context("Reparto inválido")?;
    let candidate = assignments.iter().find(|a| {
        a["role"] == "implement"
            && a["agent"].as_str().is_some_and(eligible)
            && a["task"]
                .as_str()
                .is_some_and(|name| journal.data["starts"].get(name).is_none())
    });
    let Some(a) = candidate else {
        sample["pause"] = json!(
            "Sin implementación admisible sin reserva previa. Revisa route, history y team status"
        );
        return Ok(3);
    };
    let task = team::id(a["task"].as_str().context("Falta tarea")?)?;
    let agent = team::id(a["agent"].as_str().context("Falta cliente")?)?;
    let jobs = plan["resources"]["jobs"]
        .as_u64()
        .context("Falta capacidad")?;
    let mut args = if rb {
        vec![
            "crew",
            "start",
            "--workers",
            "1",
            "--first",
            agent,
            "--budget",
            "16000",
            "--direct",
        ]
    } else {
        vec![]
    };
    let mut expected = Value::Null;
    if rb {
        let preview = snapshot::query(command(p, jobs).args(&args), 30)?;
        let id = a["external_id"].as_str().context("Encargo sin ID")?;
        let matches = preview["jobs"][0]
            .as_str()
            .and_then(|s| s.strip_prefix(id))
            .and_then(|s| s.strip_prefix('-'))
            .is_some_and(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
        if preview["mode"] != "preview"
            || preview["agents"] != json!([agent])
            || preview["jobs"].as_array().map(Vec::len) != Some(1)
            || !matches
        {
            sample["pause"] = json!("Crew propuso otro encargo o no hay un trabajo aprobado");
            return Ok(3);
        }
        expected = preview["jobs"][0].clone();
        args.push("--execute");
    }
    // Before the first side effect, persist an intent. Crashes, timeouts and failed
    // sends must leave the task locked for human reconciliation.
    journal.data["starts"][task] =
        json!({"agent":agent,"at":journal::now()?,"job":expected,"state":"uncertain"});
    journal.save()?;
    sample["start"] = json!({"task":task,"agent":agent,"job":expected});
    let code = if rb {
        let response = snapshot::query(command(p, jobs).args(args), 600)?;
        let rec = &response;
        ensure!(
            rec["status"] == "proposed"
                && rec["slug"] == task
                && rec["id"] == expected
                && rec["agent"] == agent,
            "Reserva inesperada. Concilia el equipo antes de continuar"
        );
        0
    } else {
        let result = crate::proposal::request(p, task, agent, command(p, jobs))?;
        if result == 0 {
            sample["proposal"] = json!(["harness", "proposal", task]);
        }
        result
    };
    if code == 0 {
        journal.data["starts"][task]["state"] = json!("submitted");
    }
    sample["start"]["code"] = json!(code);
    Ok(code)
}

pub fn supervise(p: &Project, opts: Night) -> Result<i32> {
    ensure!(
        opts.dispatch == opts.included,
        "El reparto exige --dispatch --included"
    );
    let mut journal = Journal::open(p)?;
    let target = herdr::Target {
        session: opts.session.clone(),
        ..Default::default()
    };
    let mut started = 0;
    let mut last_audit = None;
    let mut audit_ok = true;
    let mut last_check = None;
    let mut status = 0;
    for i in 0..opts.cycles {
        let t = Instant::now();
        let read = || -> Result<(Value, Value)> {
            let v = snapshot::fetch(p)?;
            let h = if opts.session.is_some() {
                herdr::snapshot(p, &target)?
            } else {
                Value::Null
            };
            Ok((v, h))
        };
        let (v, h) = match read() {
            Ok(state) => state,
            Err(e) => {
                let sample = json!({"at":journal::now()?,"stale":true,"alerts":1,"pause":"Sin lectura actual del proyecto o de Herdr"});
                journal.record(&sample)?;
                println!("{sample}");
                if i + 1 == opts.cycles {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_secs(opts.interval));
                continue;
            }
        };
        let alerts = overview::inbox(&v, &h);
        let plan = routing::executable(p, &v)?;
        let hw = &plan["resources"];
        let board = p.board()?;
        let done = board.iter().filter(|r| r["status"] == "done").count();
        let mut sample = json!({"at":journal::now()?,"total":board.len(),"done":done,"agents":activity(&v,&h),
            "alerts":alerts.len(),"jobs":hw["jobs"],"tokens":v["billing"]["confirmed_tokens"].as_u64(),
            "pending_receipts":v["billing"]["pending"].as_u64()});
        let jobs = hw["jobs"].as_u64().unwrap_or_default();
        let low = roles::low_quota(&v, p.kind);
        if !low.is_empty() {
            sample["handoffs"] = json!(low);
        }
        let revision = if opts.check || opts.audit || opts.dispatch {
            Some(insights::fingerprint(p)?)
        } else {
            None
        };
        let state = (revision, board);
        let dispatch_now = opts.dispatch && started < opts.max_starts && done < state.1.len();
        let mut code = 0;
        if jobs == 0 && (opts.audit || opts.check || dispatch_now) {
            sample["pause"] = hw["reasons"].clone();
            code = 3;
        } else {
            if opts.audit && last_audit.as_ref() != Some(&state) {
                let audit = insights::audit(p)?;
                audit_ok =
                    audit["meets"] == true && audit["fingerprint"].as_str() == state.0.as_deref();
                sample["audit"] = json!({"met":audit["met"],"total":audit["rows"].as_array().map(Vec::len),"meets":audit_ok,"changed":audit["changed"],
                    "added":audit["added"].as_array().map(Vec::len),"modified":audit["modified"].as_array().map(Vec::len),
                    "deleted":audit["deleted"].as_array().map(Vec::len)});
                last_audit = Some(state.clone());
            }
            if opts.check && last_check.as_ref() != Some(&state) {
                let mut check = run(command(p, jobs).arg("check"))?;
                for attempt in 1..=opts.retries {
                    if check == 0 || check >= 128 || Some(insights::fingerprint(p)?) != state.0 {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(u64::from(attempt)));
                    let fresh = snapshot::fetch(p)?;
                    let limit = routing::resources(p.kind, &fresh)["jobs"]
                        .as_u64()
                        .unwrap_or(0);
                    if limit == 0 || Some(insights::fingerprint(p)?) != state.0 {
                        break;
                    }
                    sample["retries"] = json!(attempt);
                    check = run(command(p, jobs.min(limit)).arg("check"))?;
                }
                sample["check"] = json!(check);
                if check != 0 {
                    journal.record(&sample)?;
                    println!("{sample}");
                    return Ok(check);
                }
                if Some(insights::fingerprint(p)?) != state.0 {
                    sample["pause"] =
                        json!("El proyecto cambió durante las pruebas. Vuelve a comprobarlo");
                    sample["invalidated_check"] = sample["check"].take();
                    code = 3;
                } else {
                    last_check = Some(state.clone());
                }
            }
            if !audit_ok {
                sample["pause"] = json!("Auditoría local pendiente. Revisa harness audit");
                code = 3;
            }
            if dispatch_now && code == 0 {
                // A check or audit may take minutes. Re-read quota and resources
                // before starting and reject changes that invalidate the proposal.
                let (fresh, agents) = read()?;
                let fresh_plan = routing::executable(p, &fresh)?;
                if !alerts.is_empty()
                    || !low.is_empty()
                    || !roles::low_quota(&fresh, p.kind).is_empty()
                    || Some(insights::fingerprint(p)?) != state.0
                    || !overview::inbox(&fresh, &agents).is_empty()
                    || fresh_plan["resources"]["ready"] != true
                    || plan["assignments"] != fresh_plan["assignments"]
                {
                    sample["pause"] =
                        json!("Hay avisos, bloqueos o cambios en el reparto. Revisa inbox y route");
                    code = 3;
                } else {
                    code = dispatch(p, &mut journal, &fresh, &fresh_plan, &mut sample)?;
                    if code == 0 {
                        started += 1;
                    }
                }
            }
        }
        sample["elapsed_ms"] = json!(t.elapsed().as_millis());
        journal.record(&sample)?;
        println!("{sample}");
        if !sample["start"].is_null() && code != 0 {
            return Ok(code);
        }
        status = code;
        if i + 1 < opts.cycles {
            std::thread::sleep(Duration::from_secs(opts.interval).saturating_sub(t.elapsed()));
        }
    }
    Ok(status)
}
