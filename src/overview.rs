//! The fleet is passive. No project found by directory discovery can run a command.
use crate::project::{clean, Project};
use anyhow::Result;
use serde_json::{json, Value};
use std::path::Path;

fn describe(p: &Project) -> Result<Value> {
    let rows = p.board()?;
    let done = rows.iter().filter(|v| v["status"] == "done").count();
    let active = rows.iter().filter(|v| v["status"] == "in_progress").count();
    let mut count = serde_json::Map::new();
    for task in &rows {
        let key = clean(task["status"].as_str().unwrap_or("?"));
        let n = count.entry(key).or_insert(json!(0));
        *n = json!(n.as_u64().unwrap_or(0) + 1);
    }
    let mut result = json!({"total":rows.len(),"done":done,"active":active,"by_status":count});
    if let Ok(history) = crate::journal::summary(p) {
        if history["cycles"] != 0 || history["uncertain"] != 0 {
            result["history"] = history;
        }
    }
    Ok(result)
}

pub fn fleet(base: &Path) -> Result<i32> {
    let mut projects = crate::maintenance::discover(base)?;
    for item in &mut projects {
        let path = Path::new(item["root"].as_str().unwrap());
        let report = Project::find(path, None).and_then(|p| describe(&p));
        match report {
            Ok(v) => item["board"] = v,
            Err(e) => item["error"] = json!(clean(&e.to_string())),
        }
    }
    println!("{}", json!(projects));
    Ok(0)
}

// Each item carries a source so an idle terminal can never masquerade as a passing test.
pub fn inbox(native: &Value, herdr: &Value) -> Vec<String> {
    let mut rows = Vec::new();
    for agent in herdr["agents"].as_array().into_iter().flatten() {
        let pane = agent["pane_id"].as_str().unwrap_or("?");
        let status = agent["agent_status"].as_str().unwrap_or("unknown");
        let message = match status {
            "blocked" => "pregunta o aprobación",
            "unknown" => "estado incierto",
            _ => continue,
        };
        rows.push(format!("Herdr · {} · {message}", clean(pane)));
    }
    for task in native["tasks"].as_array().into_iter().flatten() {
        let status = task["status"]
            .as_str()
            .or_else(|| task["state"].as_str())
            .unwrap_or("");
        if matches!(
            status,
            "unconfirmed"
                | "attention"
                | "stopped"
                | "atención"
                | "pausa"
                | "paused"
                | "blocked"
                | "failed"
                | "review"
                | "needs_review"
        ) {
            let name = clean(task["task"].as_str().unwrap_or("?"));
            rows.push(format!("Tarea · {name} · {status}"));
        }
    }
    if let Some(why) = native["resources"]["pause_reason"].as_str() {
        rows.push(format!("Recursos · {}", clean(why)));
    }
    if let Some(n) = native["billing"]["pending"].as_u64().filter(|&n| n > 0) {
        rows.push(format!("Consumo · {n} recibos por conciliar"));
    }
    for (name, q) in native["subscriptions"].as_object().into_iter().flatten() {
        if q["blocked"] == true || q["declared"] == "agotada" || q["observation"] == "unavailable" {
            rows.push(format!("Cuota · revisar {}", clean(name)));
        }
    }
    for a in native["agents"].as_array().into_iter().flatten() {
        if a["state"] == "exhausted" || a["left"] == 0 {
            rows.push(format!(
                "Cuota · agotada en {}",
                clean(a["agent"].as_str().unwrap_or("?"))
            ));
        }
    }
    for msg in native["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        rows.push(format!("Aviso · {}", clean(msg)));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separates_agent_and_task_states() {
        let v = json!({"tasks":[{"task":"a","status":"unconfirmed"},{"task":"b","state":"pausa"}],"billing":{"pending":2},"agents":[{"agent":"abc","state":"exhausted"}]});
        let h = json!({"agents":[{"agent_status":"blocked","pane_id":"w1:p1"},{"agent_status":"done","pane_id":"w1:p2"}]});
        let items = inbox(&v, &h);
        assert_eq!(items.len(), 5);
        assert!(items[0].contains("w1:p1"));
        assert!(!items.join(" ").contains("w1:p2"));
    }
}
