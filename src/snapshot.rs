use crate::project::{clean, Kind, Project};
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::io::Read;
use std::process::Stdio;
use std::thread;
use std::time::{Duration, Instant};

const LIMIT: u64 = 4 * 1024 * 1024;

pub fn fetch(p: &Project) -> Result<Value> {
    let op = match p.kind {
        Kind::Sdd => "status",
        Kind::Roblox => "panel",
    };
    #[cfg(windows)]
    let start = cpu_times();
    let timeout = if cfg!(windows) && p.kind == Kind::Sdd {
        60
    } else {
        15
    };
    let v = query(p.command().args([op, "--json"]), timeout)?;
    ensure!(
        v["tasks"].is_array() && v["resources"].is_object(),
        "Panel incompatible"
    );
    if p.kind == Kind::Sdd {
        ensure!(v["schema"] == 1, "Versión de panel SDD desconocida");
    }
    #[cfg(target_os = "macos")]
    let v = if p.kind == Kind::Roblox
        && v["resources"]["load_1m"].is_number()
        && v["resources"]["cpu_pct"].is_null()
        && v["resources"]["available_mib"].is_null()
    {
        let mut reading = v;
        let r = &mut reading["resources"];
        // The Roblox panel reports only the load average on Darwin. Use the
        // same per-core estimate and reclaimable memory as the SDD adapter.
        if let Some((load, cores)) = r["load_1m"].as_f64().zip(r["cores"].as_u64()) {
            if cores > 0 && load >= 0.0 {
                r["cpu_pct"] = serde_json::json!((100.0 * load / cores as f64).min(100.));
                r["cpu_estimate"] = Value::Bool(true);
            }
        }
        if let Ok(out) = crate::project::local(&mut std::process::Command::new("/usr/bin/vm_stat"))
            .env("LC_ALL", "C")
            .output()
        {
            if out.status.success() {
                if let Some(mib) = darwin_memory(&String::from_utf8_lossy(&out.stdout)) {
                    r["available_mib"] = serde_json::json!(mib);
                }
            }
        }
        reading
    } else {
        v
    };
    #[cfg(windows)]
    if p.kind == Kind::Sdd {
        let mut v = v;
        let r = &mut v["resources"];
        if let Some(((idle0, total0), (idle, total))) = start.zip(cpu_times()) {
            if total > total0 && idle >= idle0 && idle - idle0 <= total - total0 {
                let pct = 100.0 * (1. - (idle - idle0) as f64 / (total - total0) as f64);
                r["cpu_pct"] = serde_json::json!((pct * 10.).round() / 10.);
            }
        }
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: writable, initialized structure of the size expected by Win32.
        if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 {
            r["ram_available_mib"] = serde_json::json!(mem.ullAvailPhys / (1024 * 1024));
        }
        return Ok(v);
    }
    Ok(v)
}

#[cfg(any(target_os = "macos", test))]
fn darwin_memory(text: &str) -> Option<u64> {
    let bytes = text
        .lines()
        .next()?
        .split_once("page size of ")?
        .1
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?;
    if !matches!(bytes, 4096 | 16384 | 65536) {
        return None;
    }
    let pages = |field: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(field))?
            .trim()
            .trim_end_matches('.')
            .parse::<u64>()
            .ok()
    };
    pages("Pages free:")?
        .checked_add(pages("Pages inactive:")?)?
        .checked_mul(bytes)
        .map(|n| n / (1024 * 1024))
}

#[test]
fn apple_silicon_and_intel_ram() {
    for (size, expected) in [(4096, 4096), (16384, 16384)] {
        assert_eq!(darwin_memory(&format!("Mach Virtual Memory Statistics: (page size of {size} bytes)\nPages free: 1000000.\nPages inactive: 48576.\nPages active: 872.")),Some(expected));
    }
    assert_eq!(darwin_memory("unavailable"), None);
}

#[cfg(windows)]
fn cpu_times() -> Option<(u64, u64)> {
    use windows_sys::Win32::{Foundation::FILETIME, System::Threading::GetSystemTimes};
    let count =
        |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    let (mut idle, mut kernel, mut user) = Default::default();
    // SAFETY: distinct, live FILETIME outputs. Kernel time includes idle time.
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    (ok != 0).then(|| (count(idle), count(kernel) + count(user)))
}

/// Read one bounded JSON response. Never inherit stdin from the terminal.
pub fn query(cmd: &mut std::process::Command, seconds: u64) -> Result<Value> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("No se pudo iniciar la consulta. Comprueba la instalación y el PATH")?;
    let stream = child.stdout.take().context("Salida no disponible")?;
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut data = Vec::new();
        let result = stream.take(LIMIT + 1).read_to_end(&mut data).map(|_| data);
        let _ = tx.send(result);
    });
    let begin = Instant::now();
    let state = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        if begin.elapsed() > Duration::from_secs(seconds) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("Consulta agotada ({seconds} s)");
        }
        thread::sleep(Duration::from_millis(50));
    };
    ensure!(
        state.success(),
        "Consulta fallida ({state}). Ejecuta harness doctor"
    );
    let data = rx
        .recv_timeout(Duration::from_secs(1))
        .context("Salida incompleta")??;
    ensure!(data.len() as u64 <= LIMIT, "Respuesta mayor de 4 MiB");
    let v: Value = serde_json::from_slice(&data).context("Respuesta JSON inválida")?;
    Ok(v)
}

fn field(v: &Value) -> String {
    match v {
        Value::String(s) => clean(s),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => "—".to_string(),
    }
}

pub fn lines(v: &Value, kind: Kind) -> Vec<String> {
    let mut out = vec![];
    let r = &v["resources"];
    match kind {
        Kind::Sdd => {
            out.push(format!(
                "CPU {} · {} · RAM libre {} MiB",
                field(&r["cpu_count"]),
                if r["cpu_pct"].is_number() {
                    format!("uso {}%", field(&r["cpu_pct"]))
                } else {
                    format!("carga 1m {}", field(&r["load_1m"]))
                },
                field(&r["ram_available_mib"])
            ));
            out.push(format!(
                "Disco {} MiB · plazas {}/{}",
                field(&r["project_free_mib"]),
                field(&r["occupied"]),
                field(&r["limit"])
            ));
            if !r["pause_reason"].is_null() {
                out.push(format!("Pausa · {}", field(&r["pause_reason"])));
            }
        }
        Kind::Roblox => {
            out.push(format!(
                "CPU {}% · {} núcleos · RAM libre {} MiB",
                field(&r["cpu_pct"]),
                field(&r["cores"]),
                field(&r["available_mib"])
            ));
            out.push(format!(
                "Disco {} GiB · cobertura del plan {}%",
                field(&r["free_gib"]),
                field(&v["plan"]["percent"])
            ));
        }
    }
    let bill = &v["billing"];
    if bill.is_object() {
        out.push(format!(
            "Tokens confirmados {} · reservados {}",
            field(&bill["confirmed_tokens"]),
            field(&bill["reserved_tokens"])
        ));
        out.push(format!(
            "Recibos pendientes {} · confirmados {}",
            field(&bill["pending"]),
            field(&bill["confirmed"])
        ));
        if let Some(micro) = bill["billed_micro_usd"].as_u64() {
            out.push(format!(
                "Acreditado USD {:.6} · completo {}",
                micro as f64 / 1_000_000.0,
                field(&bill["complete"])
            ));
        }
    } else {
        out.push("Sin datos de facturación".to_string());
    }
    if let Some(clients) = v["subscriptions"].as_object() {
        for (name, item) in clients {
            let observed = item["windows"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|w| {
                    format!(
                        "{}% en {} min",
                        field(&w["remaining_percent"]),
                        field(&w["minutes"])
                    )
                })
                .collect::<Vec<_>>()
                .join(" · ");
            let limit = if observed.is_empty() {
                "sin lectura".to_owned()
            } else {
                observed
            };
            let marker = if item["blocked"] == true {
                " · bloqueada"
            } else {
                ""
            };
            out.push(format!(
                "{} · declarada {} · {}{}",
                clean(name),
                field(&item["declared"]),
                limit,
                marker
            ));
        }
    }
    for item in v["agents"].as_array().into_iter().flatten() {
        out.push(format!(
            "{} · {} · {} · restante {}%",
            field(&item["agent"]),
            field(&item["state"]),
            field(&item["source"]),
            field(&item["left"])
        ));
    }
    for task in v["tasks"].as_array().into_iter().flatten() {
        if task["agent"] != "-" {
            let key = if kind == Kind::Sdd { "status" } else { "state" };
            out.push(format!(
                "{} · {} · {}",
                field(&task["agent"]),
                field(&task["task"]),
                field(&task[key])
            ));
        }
    }
    for msg in v["warnings"].as_array().into_iter().flatten() {
        out.push(field(msg));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn report_does_not_invent_payment_or_quota() {
        let empty = json!({"resources":{}, "tasks":[], "billing":null});
        let message = lines(&empty, Kind::Roblox).join(" ");
        assert!(message.contains("Sin datos"));
        assert!(!message.contains("USD 0"));
        let input = json!({
            "resources":{"pause_reason":"disk"},
            "subscriptions":{"codex":{"declared":"incluida","windows":[]}},
            "billing":{"billed_micro_usd":125000, "pending":2, "complete":false},
            "warnings":["aviso\u{001b}[31m"]
        });
        let output = lines(&input, Kind::Sdd).join(" ");
        for expected in ["sin lectura", "USD 0.125000", "pendientes 2", "disk"] {
            assert!(output.contains(expected));
        }
        assert!(!output.contains('\u{001b}'));
    }
}
