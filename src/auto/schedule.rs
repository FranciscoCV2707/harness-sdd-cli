//! Pure planner. The percentages are headroom in the most restrictive window,
//! not estimates of how many tokens a task will cost.
use crate::{
    project::{Kind, Power},
    routing,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub const FLOOR: f64 = 15.;
pub fn left(q: &Value) -> Option<f64> {
    q["remaining"].as_f64().filter(|n| (0.0..=100.).contains(n))
}

pub fn capacity(kind: Kind, s: &Value, power: Option<Power>, max: usize) -> usize {
    let stats = routing::resources(kind, s);
    if stats["ready"] != true {
        return 0;
    }
    let r = &s["resources"];
    let places = if kind == Kind::Sdd {
        r["limit"]
            .as_u64()
            .unwrap_or(0)
            .saturating_sub(r["occupied"].as_u64().unwrap_or(0))
    } else {
        4
    };
    let profile = match power {
        Some(Power::Eco) => 1,
        Some(Power::Balanced) => 2,
        _ => 4,
    };
    max.min(profile)
        .min(places as usize)
        .min(stats["jobs"].as_u64().unwrap_or_default() as usize)
}

#[derive(Clone, Debug)]
pub struct Task {
    pub id: String,
    pub files: Vec<String>,
    pub mode: String,
    pub preferred: String,
    pub priority: u8,
    pub small: bool,
}
impl Task {
    pub fn is_draft(&self) -> bool {
        self.mode != "implement"
    }
    pub fn cost(&self) -> f64 {
        if self.small {
            FLOOR
        } else if self.priority <= 1 {
            30.
        } else {
            60.
        }
    }
}
#[derive(Clone, Debug)]
pub struct Pick {
    pub task: Task,
    pub agent: String,
}
impl Pick {
    pub fn info(&self) -> Value {
        json!({"task":self.task.id,"mode":self.task.mode,"agent":self.agent,
        "files":self.task.files,"priority":self.task.priority,"minimum":self.task.cost()})
    }
}

pub fn available(snapshot: &Value, kind: Kind, board: &[Value]) -> bool {
    // The other coordinators have separate reservation stores. Never share the
    // checkout or account with one of their live / unresolved submissions.
    !board.iter().any(|r| r["status"] == "in_progress")
        && snapshot["tasks"]
            .as_array()
            .is_some_and(|rows| !rows.iter().any(|r| routing::reserved(kind, r)))
        && ["pending", "reserved_tokens"]
            .iter()
            .all(|k| snapshot["billing"][k].is_null() || snapshot["billing"][k] == 0)
}

pub fn eligible_agents(quotas: &Value, minimum: f64) -> Vec<(String, f64)> {
    let mut free = Vec::new();
    if let Some(rows) = quotas.as_object() {
        for (id, q) in rows {
            if let Some(pct) = left(q).filter(|n| *n >= minimum) {
                free.push((id.to_owned(), pct));
            }
        }
    }
    free.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    free
}
pub fn schedule(
    mut tasks: Vec<Task>,
    quotas: &Value,
    limit: usize,
    blocked: &mut Value,
) -> Vec<Pick> {
    let mut selected = vec![];
    let mut paths = BTreeSet::new();
    let mut pool = eligible_agents(quotas, FLOOR);
    tasks.sort_by_key(|t| (t.priority, !t.small));
    for t in tasks {
        if selected.len() >= limit {
            blocked[&t.id] = json!("En espera de capacidad");
            continue;
        }
        let batch = routing::paths(&json!({"files_affected":t.files}));
        if batch
            .iter()
            .any(|s| s.is_empty() || routing::overlaps(&paths, s))
        {
            blocked[&t.id] = json!("Archivos compartidos con otra tarea");
            continue;
        }
        // A preference can break a close tie but cannot spend a protected window.
        let best = pool
            .iter()
            .enumerate()
            .filter(|(_, (_, n))| *n >= t.cost())
            .max_by_key(|(_, (name, n))| {
                (
                    (*n * 10.) as u32 + if *name == t.preferred { 100 } else { 0 },
                    *name == t.preferred,
                )
            })
            .map(|(i, _)| i);
        if let Some(i) = best {
            let (agent, _) = pool.remove(i);
            selected.push(Pick { task: t, agent });
            paths.extend(batch);
        } else {
            blocked[&t.id] = json!(format!(
                "Sin cliente libre con al menos {} % incluido",
                t.cost()
            ));
        }
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    fn task(name: &str, file: &str) -> Task {
        Task {
            id: name.into(),
            files: vec![file.into()],
            mode: "implement".into(),
            preferred: "claude".into(),
            priority: 1,
            small: false,
        }
    }
    #[test]
    fn four_independent_tasks_and_windows_pressure() {
        let q = json!({"claude":{"remaining":95},"agy":{"remaining":61},"opencode":{"remaining":88},"codex":{"remaining":68}});
        let mut blocked = json!({});
        let tasks = ["a", "b", "c", "d"].map(|v| task(v, v)).to_vec();
        let picks = schedule(tasks, &q, 4, &mut blocked);
        assert_eq!(picks.len(), 4);
        assert_eq!(picks[0].agent, "claude");
        assert_eq!(picks[1].agent, "opencode");
        let s = json!({"resources":{"can_start":true,"cpu_pct":5,"limit":6,"occupied":0,
            "cpu_count":16,"ram_available_mib":16000,"project_free_mib":23000},"tasks":[]});
        assert_eq!(capacity(Kind::Sdd, &s, None, 4), 4);
        assert_eq!(capacity(Kind::Sdd, &s, Some(Power::Eco), 4), 1);
        assert!(available(&s, Kind::Sdd, &[]));
        for v in [json!(95), Value::Null] {
            let mut s = s.clone();
            s["resources"]["cpu_pct"] = v;
            assert_eq!(capacity(Kind::Sdd, &s, None, 4), 0);
        }
    }
    #[test]
    fn conservative_limits_priority_and_paths() {
        let q = json!({"claude":{"remaining":20},"agy":{"remaining":14},"opencode":{"remaining":70},"codex":{}});
        let mut blocked = json!({});
        let mut small = task("short", "app/b");
        small.small = true;
        small.priority = 2;
        let picks = schedule(
            vec![
                small,
                task("api", "app/A"),
                task("dup", "App/a"),
                task("large", "c"),
            ],
            &q,
            4,
            &mut blocked,
        );
        assert_eq!(picks.len(), 2);
        assert_eq!(picks[0].agent, "opencode");
        assert_eq!(picks[1].agent, "claude");
        assert!(blocked["dup"].as_str().unwrap().contains("compartidos"));
        assert!(blocked["large"].is_string());
        for v in [json!(-1), json!(110), json!("80"), Value::Null] {
            assert_eq!(left(&json!({"remaining":v})), None);
        }
    }
}
