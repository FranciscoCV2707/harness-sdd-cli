//! Recomendaciones locales. La reserva, la política de modelos y la aprobación
//! de cada ronda siguen en el coordinador nativo del proyecto.
use crate::project::{Kind, Project};
use anyhow::{ensure, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn reserved(kind: Kind, item: &Value) -> bool {
    kind == Kind::Sdd
        || item["agent"] != "-"
        || !matches!(
            item["state"].as_str(),
            Some("pending" | "spec_ready" | "done")
        )
}

/// Presupuesto de la máquina para *nuevos* trabajos. No se infiere de la cuota.
pub fn resources(kind: Kind, snapshot: &Value) -> Value {
    let r = &snapshot["resources"];
    let mut reasons = vec![];
    let (cores, ram, disk, places) = match kind {
        Kind::Sdd => {
            let free = r["limit"]
                .as_u64()
                .zip(r["occupied"].as_u64())
                .map_or(0, |(n, used)| n.saturating_sub(used));
            if r["can_start"] != true || !r["pause_reason"].is_null() || free == 0 {
                reasons.push("SDD en pausa o sin plazas");
            }
            (
                r["cpu_count"].as_u64(),
                r["ram_available_mib"].as_u64(),
                r["project_free_mib"].as_f64().map(|v| v / 1024.),
                free,
            )
        }
        Kind::Roblox => {
            let active = snapshot["tasks"].as_array().map_or(2, |tasks| {
                tasks.iter().filter(|task| reserved(kind, task)).count() as u64
            });
            let free = 2u64.saturating_sub(active);
            if free == 0 {
                reasons.push("Roblox sin plazas disponibles");
            }
            (
                r["cores"].as_u64(),
                r["available_mib"].as_u64(),
                r["free_gib"].as_f64(),
                free,
            )
        }
    };
    let cores = cores.unwrap_or(0);
    let cpu = match kind {
        Kind::Sdd => r["cpu_pct"].as_f64().or_else(|| {
            r["load_1m"]
                .as_f64()
                .map(|load| 100. * load / cores.max(1) as f64)
        }),
        Kind::Roblox => r["cpu_pct"].as_f64(),
    }
    .unwrap_or(-1.);
    let ram = ram.unwrap_or(0);
    let disk = disk.unwrap_or(0.);
    if cores == 0 || !(0.0..90.0).contains(&cpu) {
        reasons.push("CPU al 90 % o más, o sin lectura válida");
    }
    if ram < 2048 {
        reasons.push("RAM libre inferior a 2 GiB o sin lectura");
    }
    if disk < 2. {
        reasons.push("Disco libre inferior a 2 GiB o sin lectura");
    }
    // Reservar capacidad para el sistema. Los trabajos comparten CPU y memoria.
    let jobs = if reasons.is_empty() {
        let idle = ((1. - cpu / 100.) * cores as f64).floor() as u64;
        idle.saturating_sub(1)
            .clamp(1, 4)
            .min(ram / 2048)
            .min((disk / 2.) as u64)
    } else {
        0
    };
    json!({"ready": jobs>0, "jobs": jobs, "slots":jobs.min(places).min(2), "reasons":reasons})
}

fn percent(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| *n > 0. && *n <= 100.)
}

// Un porcentaje ausente queda en cero en el orden de preferencia, nunca
// representa un 100 %. La declaración vigente es obligatoria en ambos casos.
pub(crate) fn coverage(kind: Kind, snapshot: &Value, client: &str) -> Option<f64> {
    match kind {
        Kind::Sdd => {
            let q = &snapshot["subscriptions"][client];
            if q["declared"] != "incluida" || q["blocked"] == true {
                return None;
            }
            let windows = q["windows"].as_array()?;
            match q["observation"].as_str()? {
                "missing" if windows.is_empty() => Some(0.),
                "current" if !windows.is_empty() && q["blocked"] == false => {
                    windows.iter().try_fold(100_f64, |min, w| {
                        Some(min.min(percent(&w["remaining_percent"])?))
                    })
                }
                _ => None,
            }
        }
        Kind::Roblox => {
            let mut rows = snapshot["agents"]
                .as_array()?
                .iter()
                .filter(|a| a["agent"] == client);
            let q = rows.next()?;
            if rows.next().is_some() || q["state"] != "included" {
                return None;
            }
            if q["left"].is_null() {
                Some(0.)
            } else {
                percent(&q["left"])
            }
        }
    }
}

/// Comprobación previa al despacho. Crew exige declaración manual de ambos
/// clientes en el proyecto. El coordinador revalida la fecha y la sesión.
pub fn eligible(kind: Kind, snapshot: &Value, agent: &str) -> bool {
    if coverage(kind, snapshot, agent).is_none() {
        return false;
    }
    match kind {
        Kind::Sdd => matches!(agent, "codex" | "claude" | "opencode" | "kilo" | "agy"),
        Kind::Roblox => {
            matches!(agent, "codex" | "claude")
                && snapshot["agents"].as_array().is_some_and(|agents| {
                    agents.iter().any(|a| {
                        a["agent"] == agent
                            && matches!(
                                a["source"].as_str(),
                                Some("manual" | "manual + lectura local")
                            )
                    })
                })
        }
    }
}

pub(crate) fn specialty(row: &Value, kind: Kind) -> (&'static str, &'static str) {
    let text = format!(
        "{} {} {}",
        row["name"], row["description"], row["files_affected"]
    )
    .to_lowercase();
    let contains = |terms: &[&str]| {
        text.split(|c: char| !c.is_alphanumeric())
            .any(|s| terms.contains(&s))
    };
    if contains(&[
        "ui",
        "frontend",
        "diseño",
        "interfaz",
        "animation",
        "animación",
        "css",
        "tsx",
    ]) {
        (
            if kind == Kind::Sdd {
                "agy"
            } else {
                "antigravity"
            },
            "interfaz y diseño",
        )
    } else if contains(&["tests", "test", "pruebas", "qa", "modelado", "blender"]) {
        ("opencode", "pruebas y modelado")
    } else if row["status"] == "pending" || contains(&["docs", "documentación", "design", "spec"])
    {
        ("claude", "especificación y documentación")
    } else {
        ("codex", "implementación")
    }
}

// Una lista vacía, una ruta sin validar o un comodín raíz reserva el proyecto
// entero. La barra final distingue "src/a/" de "src/abc/".
pub(crate) fn paths(row: &Value) -> Vec<String> {
    let Some(files) = row["files_affected"].as_array().filter(|v| !v.is_empty()) else {
        return vec![String::new()];
    };
    files
        .iter()
        .map(|v| {
            let mut path = String::new();
            for part in v.as_str().unwrap_or("").replace('\\', "/").split('/') {
                if part.contains(['*', '?', '[']) {
                    break;
                }
                match part {
                    ".." => return String::new(),
                    "." | "" => continue,
                    _ => {
                        path.push_str(&part.to_lowercase());
                        path.push('/');
                    }
                }
            }
            path
        })
        .collect()
}

pub(crate) fn overlaps(occupied: &BTreeSet<String>, path: &str) -> bool {
    occupied.contains("")
        || path
            .match_indices('/')
            .any(|(i, _)| occupied.contains(&path[..=i]))
        || occupied
            .range::<str, _>((std::ops::Bound::Included(path), std::ops::Bound::Unbounded))
            .next()
            .is_some_and(|other| other.starts_with(path))
}

pub fn plan(p: &Project, snapshot: &Value) -> Result<Value> {
    distribute(p, snapshot, false)
}

pub fn executable(p: &Project, snapshot: &Value) -> Result<Value> {
    distribute(p, snapshot, true)
}

fn distribute(p: &Project, snapshot: &Value, native_only: bool) -> Result<Value> {
    let preferences = crate::roles::preferences(p)?;
    let board = p.board()?;
    let mut rows = BTreeMap::new();
    for row in &board {
        let name = crate::team::id(row["name"].as_str().unwrap_or(""))?;
        ensure!(
            rows.insert(name, row).is_none(),
            "Nombre de tarea duplicado"
        );
    }
    let mut occupied = BTreeSet::new();
    let mut busy = BTreeSet::new();
    let mut pool: BTreeMap<_, _> = ["codex", "claude", "opencode", "kilo", "agy", "antigravity"]
        .into_iter()
        .filter(|&agent| match p.kind {
            Kind::Sdd => agent != "antigravity",
            Kind::Roblox => !matches!(agent, "kilo" | "agy"),
        })
        .filter(|agent| {
            !native_only
                || (matches!(*agent, "codex" | "claude") && eligible(p.kind, snapshot, agent))
        })
        .filter_map(|agent| coverage(p.kind, snapshot, agent).map(|left| (agent, left)))
        .filter(|(_, left)| !native_only || *left == 0. || *left >= 10.)
        .collect();
    let tasks = snapshot["tasks"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("Falta el inventario de tareas"))?;
    for entry in tasks.iter().filter(|t| reserved(p.kind, t)) {
        busy.insert(entry["task"].as_str().unwrap_or(""));
        if let Some(agent) = entry["agent"].as_str() {
            pool.remove(agent.trim_end_matches(|c: char| c.is_ascii_digit()));
        }
    }
    for &name in &busy {
        if !rows.contains_key(name) {
            occupied.insert(String::new());
        }
    }
    for (&name, row) in &rows {
        if row["status"] == "in_progress" || busy.contains(name) {
            busy.insert(name);
            occupied.extend(paths(row));
        }
    }
    let hw = resources(p.kind, snapshot);
    let mut assignments = vec![];
    let mut blocked = vec![];
    let mut queue: Vec<_> = rows
        .iter()
        .filter(|(_, row)| row["status"] != "done")
        .collect();
    queue.sort_by_key(|(_, row)| match row["priority"].as_str() {
        Some("P0") => 0,
        Some("P1") => 1,
        Some("P2") => 2,
        _ => 3,
    });
    for (&name, row) in queue {
        let spec = row["status"] == "pending";
        let files = paths(row);
        let deps_ok = match row.get("depends_on") {
            None => true,
            Some(deps) => deps.as_array().is_some_and(|deps| {
                deps.iter().all(|dep| {
                    dep.as_str()
                        .and_then(|d| rows.get(d))
                        .is_some_and(|other| other["status"] == "done")
                })
            }),
        };
        let reason = if busy.contains(name) {
            "ya en curso o reservada"
        } else if native_only && spec {
            "solo se ejecutan implementaciones aprobadas"
        } else if !spec && row["status"] != "spec_ready" {
            "estado no apto"
        } else if !deps_ok {
            "dependencias pendientes o inválidas"
        } else if p.kind == Kind::Sdd
            && spec
            && p.root
                .join("specs")
                .join(name)
                .join("requirements.md")
                .exists()
        {
            "especificación pendiente de aprobación"
        } else if p.kind == Kind::Roblox
            && !spec
            && (snapshot["plan"]["approved"] != true || snapshot["plan"]["applied"] != true)
        {
            "falta aplicar y aprobar el plan"
        } else if hw["ready"] != true {
            "recursos insuficientes o sin confirmar"
        } else if assignments.len() as u64 >= hw["slots"].as_u64().unwrap_or(0) {
            "sin plazas"
        } else if files.iter().any(|path| overlaps(&occupied, path)) {
            "archivos compartidos o alcance desconocido"
        } else if pool.is_empty() {
            "sin cliente libre con cuota incluida declarada"
        } else {
            let (default, topic) = specialty(row, p.kind);
            let role = if spec { "spec" } else { "implement" };
            let area = match default {
                "agy" | "antigravity" => "design",
                "opencode" => "test",
                _ => role,
            };
            let explicit = preferences[area].as_str().or(preferences[role].as_str());
            let preferred = explicit.unwrap_or(default);
            let (&agent, &left) = pool
                .iter()
                .max_by_key(|(&agent, &left)| (left >= 10., agent == preferred, left as u64))
                .unwrap();
            pool.remove(agent);
            occupied.extend(files);
            let why = if Some(agent) == explicit {
                "preferencia de este proyecto"
            } else if agent == preferred {
                topic
            } else {
                "alternativa por disponibilidad y cuota"
            };
            assignments.push(json!({"task":name,"name":name,"agent":agent,"reason":why,
                "slot":assignments.len()+1, "external_id":row["external_id"],
                "role":role, "preference":explicit,
                "remaining_percent":(left>0.).then_some(left)}));
            continue;
        };
        blocked.push(json!({"task":name,"reason":reason}));
    }
    Ok(json!({"resources":hw,"assignments":assignments,"blocked":blocked,"advisory":true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(kind: Kind) -> Value {
        match kind {
            Kind::Sdd => json!({
                "resources": {"limit":5,"occupied":0,"can_start":true,"cpu_count":8,
                    "load_1m":1,"ram_available_mib":8192,"project_free_mib":12288},
                "subscriptions": {
                    "codex":{"declared":"incluida","observation":"current","blocked":false,
                        "windows":[{"remaining_percent":92},{"remaining_percent":25}]},
                    "claude":{"declared":"incluida","observation":"missing","windows":[]}
                }, "tasks":[]
            }),
            Kind::Roblox => json!({
                "resources":{"cores":8,"available_mib":8192,"cpu_pct":10,"free_gib":10.0},
                "agents":[{"agent":"codex","state":"included","left":90,"source":"manual"},
                    {"agent":"antigravity","state":"included","left":22,"source":"manual"}],
                "plan":{"approved":true,"applied":true}, "tasks":[]
            }),
        }
    }

    fn route(kind: Kind, board: Value, snapshot: &Value) -> Result<Value> {
        let tmp = tempfile::tempdir()?;
        std::fs::write(tmp.path().join("feature_list.json"), board.to_string())?;
        plan(
            &Project {
                root: tmp.path().to_owned(),
                kind,
                power: None,
            },
            snapshot,
        )
    }

    #[test]
    fn hardware_budget_never_assumes_free_resources() {
        let mut s = sample(Kind::Sdd);
        assert_eq!(resources(Kind::Sdd, &s)["jobs"], 4);
        s["resources"]["ram_available_mib"] = json!(2048);
        assert_eq!(resources(Kind::Sdd, &s)["jobs"], 1);
        for (key, bad) in [
            ("can_start", json!(false)),
            ("pause_reason", json!("disk")),
            ("occupied", json!(5)),
            ("cpu_count", json!(null)),
            ("load_1m", json!(7.2)),
            ("project_free_mib", json!(2047)),
            ("ram_available_mib", json!(0)),
        ] {
            let mut v = s.clone();
            v["resources"][key] = bad;
            let hw = resources(Kind::Sdd, &v);
            assert_eq!(hw["ready"], false, "{key}");
            assert_eq!(hw["slots"], 0);
        }
        let mut rb = sample(Kind::Roblox);
        rb["resources"]["free_gib"] = json!(3.9);
        assert_eq!(resources(Kind::Roblox, &rb)["jobs"], 1);
        rb["resources"]["cpu_pct"] = json!(90);
        assert_eq!(resources(Kind::Roblox, &rb)["jobs"], 0);
    }

    #[test]
    fn declarations_do_not_override_observed_limits() {
        let mut s = sample(Kind::Sdd);
        assert_eq!(coverage(Kind::Sdd, &s, "codex"), Some(25.));
        assert!(!eligible(Kind::Sdd, &s, "kilo"));
        s["subscriptions"]["codex"]["windows"][1]["remaining_percent"] = json!(0);
        assert!(!eligible(Kind::Sdd, &s, "codex"));
        s["subscriptions"]["claude"]["observation"] = json!("unavailable");
        assert!(!eligible(Kind::Sdd, &s, "claude"));
        let mut rb = sample(Kind::Roblox);
        assert!(eligible(Kind::Roblox, &rb, "codex"));
        assert!(!eligible(Kind::Roblox, &rb, "antigravity"));
        rb["agents"][0]["source"] = json!("Herdr");
        assert!(!eligible(Kind::Roblox, &rb, "codex"));
        rb["agents"][0]["state"] = json!("unknown");
        assert_eq!(coverage(Kind::Roblox, &rb, "codex"), None);
    }

    #[test]
    fn serializes_shared_files_reservations_and_dependencies() -> Result<()> {
        let rows = json!([
            {"name":"aaa","priority":"P2","status":"spec_ready","files_affected":["src/Net/main.rs"]},
            {"name":"net","priority":"P0","status":"spec_ready","files_affected":["./src/net/**"]},
            {"name":"lib","status":"pending","files_affected":["src/lib"]},
            {"name":"extra","status":"spec_ready","depends_on":["net"]}
        ]);
        let mut s = sample(Kind::Sdd);
        let v = route(Kind::Sdd, rows.clone(), &s)?;
        assert_eq!(v["assignments"][0]["task"], "net");
        assert_eq!(v["assignments"][0]["agent"], "codex");
        assert_eq!(v["assignments"][1]["agent"], "claude");
        assert_eq!(v["assignments"][1]["role"], "spec");
        assert!(v["assignments"][1]["remaining_percent"].is_null());
        assert_eq!(v["blocked"].as_array().unwrap().len(), 2);
        s["tasks"] = json!([{"task":"aaa","status":"unconfirmed","agent":"codex"}]);
        let v = route(Kind::Sdd, rows, &s)?;
        assert_eq!(v["assignments"].as_array().unwrap().len(), 1);
        assert_eq!(v["assignments"][0]["task"], "lib");
        assert!(v["blocked"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("compartidos"));
        Ok(())
    }

    #[test]
    fn roblox_approval_and_specialty() -> Result<()> {
        let mut s = sample(Kind::Roblox);
        let board = json!([{"name":"ui","external_id":"RBX-003","status":"spec_ready"}]);
        let v = route(Kind::Roblox, board.clone(), &s)?;
        assert_eq!(v["assignments"][0]["agent"], "antigravity");
        assert_eq!(v["assignments"][0]["external_id"], "RBX-003");
        let tmp = tempfile::tempdir()?;
        std::fs::write(tmp.path().join("feature_list.json"), board.to_string())?;
        let native = executable(
            &Project {
                root: tmp.path().to_owned(),
                kind: Kind::Roblox,
                power: None,
            },
            &s,
        )?;
        assert_eq!(native["assignments"][0]["agent"], "codex");
        s["plan"]["approved"] = json!(false);
        assert_eq!(route(Kind::Roblox, board, &s)?["assignments"], json!([]));
        Ok(())
    }
}
