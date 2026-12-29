//! Private local observations. They never grant permission to run an agent.
mod changes;
mod usage;

use crate::{
    journal,
    project::{self, Project},
};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

pub use changes::{audit, fingerprint};

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn read(path: &Path, max: u64) -> Result<Option<Vec<u8>>> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        m => m?,
    };
    ensure!(
        meta.is_file() && meta.len() <= max,
        "Archivo local no válido · {}",
        path.display()
    );
    let mut buf = Vec::new();
    File::open(path)?.take(max + 1).read_to_end(&mut buf)?;
    ensure!(buf.len() as u64 <= max, "Archivo local demasiado grande");
    Ok(Some(buf))
}

// A separate lock lets the user inspect progress during a night session.
struct Store {
    _lock: File,
    dir: PathBuf,
    identity: Value,
}

impl Store {
    fn open(p: &Project) -> Result<Self> {
        let dir = journal::directory(p)?;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        ensure!(
            fs::symlink_metadata(&dir)?.is_dir() && !dir.canonicalize()?.starts_with(&p.root),
            "El historial debe estar fuera del proyecto"
        );
        let lock = File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(dir.join("insights.lock"))?;
        lock.try_lock()
            .context("Ya se está guardando una lectura local")?;
        Ok(Self {
            _lock: lock,
            dir,
            identity: p.description(),
        })
    }

    fn load(&self, name: &str) -> Result<Value> {
        let Some(raw) = read(&self.dir.join(name), 32 * 1024 * 1024)? else {
            return Ok(Value::Null);
        };
        let mut data: Value = serde_json::from_slice(&raw)?;
        ensure!(
            data["schema"] == 1 && data["project"] == self.identity && data["value"].is_object(),
            "Historial no válido o de otro proyecto"
        );
        Ok(data["value"].take())
    }

    fn save(&self, name: &str, value: &Value) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(
            &mut tmp,
            &json!({"schema":1, "project":self.identity, "value":value}),
        )?;
        tmp.flush()?;
        ensure!(
            tmp.as_file().metadata()?.len() <= 32 * 1024 * 1024,
            "Historial demasiado grande"
        );
        tmp.as_file().sync_all()?;
        tmp.persist(self.dir.join(name))?;
        Ok(())
    }
}

pub fn goal(p: &Project, done: Option<u32>, tokens: Option<u64>, clear: bool) -> Result<Value> {
    ensure!(
        !clear || done.is_none() && tokens.is_none(),
        "Usa --clear por separado"
    );
    ensure!(done != Some(0), "Usa una meta de al menos una tarea");
    let store = Store::open(p)?;
    let previous = store.load("goal.json")?;
    let current = if clear {
        json!({})
    } else {
        json!({"done":done.map(u64::from).or_else(||previous["done"].as_u64()),
               "tokens":tokens.or_else(||previous["tokens"].as_u64())})
    };
    if clear || done.is_some() || tokens.is_some() {
        store.save("goal.json", &current)?;
    }
    Ok(current)
}

// Compare observed transitions, never infer completion from a deleted task,
// the first sample, a commit or an idle terminal.
fn pace(store: &Store, rows: &[Value]) -> Result<Value> {
    let now = journal::now()?;
    let today = now / 86400;
    let previous = store.load("pace.json")?;
    let mut statuses = BTreeMap::new();
    let (mut finished, mut reopened) = (0, 0);
    for task in rows {
        let key = digest(task["name"].as_str().unwrap().as_bytes());
        let done = task["status"] == "done";
        ensure!(
            statuses.insert(key.clone(), done).is_none(),
            "Hay nombres de tarea repetidos"
        );
        match previous["tasks"][&key].as_bool() {
            Some(false) if done => finished += 1,
            Some(true) if !done => reopened += 1,
            _ => {}
        }
    }
    let first = previous["first"].as_u64().unwrap_or(now);
    let mut days = BTreeMap::<u64, [u64; 2]>::new();
    for (key, v) in previous["days"].as_object().into_iter().flatten() {
        let day = key.parse::<u64>()?;
        if (today.saturating_sub(13)..=today).contains(&day) {
            days.insert(day, serde_json::from_value(v.clone())?);
        }
    }
    let entry = days.entry(today).or_default();
    entry[0] = entry[0].saturating_add(finished);
    entry[1] = entry[1].saturating_add(reopened);
    let window = |end: u64| {
        let mut count = [0u64; 2];
        let mut observed_days = 0;
        for (_, values) in days.range(end.saturating_sub(6)..=end) {
            observed_days += 1;
            count[0] = count[0].saturating_add(values[0]);
            count[1] = count[1].saturating_add(values[1]);
        }
        json!({"finished":count[0],"reopened":count[1],"observed_days":observed_days})
    };
    let out = json!({"since":first, "last_7_days":window(today),
         "previous_7_days":window(today.saturating_sub(7)), "partial":days.len()<14});
    let next = json!({"first":first,"days":days,"tasks":statuses});
    if next != previous {
        store.save("pace.json", &next)?;
    }
    Ok(out)
}

pub fn stats(p: &Project) -> Result<Value> {
    let store = Store::open(p)?;
    let rows = p.board()?;
    let done = rows.iter().filter(|r| r["status"] == "done").count() as u64;
    let goal = store.load("goal.json")?;
    let billing = usage::ledger(p, &store)?;
    let crew = usage::crew(p)?;
    let confirmed = billing["confirmed_tokens"].as_u64().unwrap();
    let reserved = billing["reserved_tokens"].as_u64().unwrap();
    let complete = billing["complete"] == true;
    let ceiling = goal["tokens"].as_u64();
    let reached = goal["done"].as_u64().map(|d| done >= d);
    let estimate = ceiling.map(|limit| confirmed.saturating_add(reserved) > limit);
    let ratio = if done > 0 && complete {
        Some(confirmed as f64 / done as f64)
    } else {
        None
    };
    Ok(
        json!({"done":done,"total":rows.len(),"billing":billing,"crew":crew,
        "goal":{"done":goal["done"],"tokens":ceiling,"done_reached":reached,
                "over_with_reserves":estimate,"tokens_met":ceiling.filter(|_|complete).map(|n|confirmed<=n)},
        "confirmed_per_done":ratio,"weekly":pace(&store,&rows)?,"night":journal::summary(p)?}),
    )
}

pub fn lines(report: &Value) -> Vec<String> {
    let mut lines = vec![format!(
        "Tareas completadas · {} de {}",
        report["done"], report["total"]
    )];
    if report["fingerprint"].is_string() {
        lines.push(format!(
            "Controles · {} de {} · {} bloqueos",
            report["met"],
            report["rows"].as_array().map_or(0, Vec::len),
            report["blocked"]
        ));
        lines.extend(
            report["issues"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(project::clean),
        );
        if report["baseline"] == true {
            lines.push("Primera auditoría guardada".into())
        }
        for (key, prefix) in [("added", "+"), ("modified", "~"), ("deleted", "-")] {
            for path in report[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                lines.push(format!("{prefix} {}", project::clean(path)));
            }
        }
        return lines;
    }
    let billing = &report["billing"];
    if billing["rounds"] == 0 {
        lines.push("Sin rondas registradas".into());
    } else {
        lines.push(format!(
            "Recibos · {} de {} · {} tokens confirmados",
            billing["confirmed"], billing["rounds"], billing["confirmed_tokens"]
        ));
        lines.push(format!(
            "Pendientes · {} · {} tokens reservados",
            billing["pending"], billing["reserved_tokens"]
        ));
    }
    if let Some(ratio) = report["confirmed_per_done"].as_f64() {
        lines.push(format!("Tokens por tarea completada · {ratio:.1}"));
    }
    if report["crew"]["tickets"].as_u64().unwrap_or(0) > 0 {
        lines.push(format!(
            "Crew · {} tokens registrados aparte · {} inciertos",
            report["crew"]["reported_tokens"], report["crew"]["uncertain"]
        ));
    }
    let weekly = &report["weekly"];
    lines.push(format!(
        "Últimos 7 días · {} cierres observados · {} reaperturas",
        weekly["last_7_days"]["finished"], weekly["last_7_days"]["reopened"]
    ));
    lines.push(format!(
        "Semana anterior · {} cierres observados{}",
        weekly["previous_7_days"]["finished"],
        if weekly["partial"] == true {
            " · datos parciales"
        } else {
            ""
        }
    ));
    let goal = &report["goal"];
    if let Some(n) = goal["done"].as_u64() {
        lines.push(format!("Meta · {n} tareas"));
    }
    if let Some(n) = goal["tokens"].as_u64() {
        let state = if goal["over_with_reserves"] == true {
            "exceso con reservas"
        } else if goal["tokens_met"] == true {
            "en margen"
        } else {
            "pendiente de recibos"
        };
        lines.push(format!("Meta de recibos · {n} tokens · {state}"));
    }
    lines
}
