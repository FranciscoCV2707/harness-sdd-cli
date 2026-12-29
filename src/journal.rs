//! Per-user journal, outside Git. One writer, atomic replacements, bounded samples.
//! Activity counts describe observed states, never infer successful work or cost.
use crate::{project::Project, team};
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    env,
    fs::{self, File},
    io::{Read, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

pub fn base() -> Result<PathBuf> {
    let base = env::var_os("HARNESS_STATE_DIR")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|h| h.join(".harness-sdd-cli")))
        .context("Define HARNESS_STATE_DIR en una ruta absoluta de usuario")?;
    ensure!(
        base.is_absolute(),
        "HARNESS_STATE_DIR debe ser una ruta absoluta"
    );
    Ok(base)
}

// This is a filesystem index only. Always verify the full identity on read.
pub(crate) fn directory(p: &Project) -> Result<PathBuf> {
    let base = base()?;
    let root = p
        .root
        .to_str()
        .context("La ruta del proyecto debe ser UTF-8")?;
    let key = root.bytes().fold(0xcbf29ce484222325_u64, |v, b| {
        (v ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    let dir = base.join(format!("{}-{key:016x}", p.kind.label()));
    ensure!(
        !dir.starts_with(&p.root),
        "Guarda el historial fuera del proyecto"
    );
    Ok(dir)
}

fn load(p: &Project) -> Result<Value> {
    let file = directory(p)?.join("activity.json");
    let expected = p.description();
    if !file.try_exists()? {
        return Ok(
            json!({"schema":1,"project":expected,"samples":[],"starts":{},"agents":{},"cycles":0}),
        );
    }
    ensure!(fs::symlink_metadata(&file)?.is_file(), "Historial enlazado");
    let mut data = Vec::new();
    File::open(file)?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= 8 * 1024 * 1024, "Historial muy grande");
    let v: Value =
        serde_json::from_slice(&data).context("Historial dañado. No se reenviarán órdenes")?;
    ensure!(
        v["schema"] == 1
            && v["project"] == expected
            && v["samples"].is_array()
            && v["starts"].is_object()
            && v["agents"].is_object()
            && v["cycles"].is_u64(),
        "Historial inválido o de otro proyecto"
    );
    Ok(v)
}

pub struct Journal {
    _lock: File,
    dir: PathBuf,
    pub data: Value,
}

impl Journal {
    pub fn open(p: &Project) -> Result<Self> {
        let dir = directory(p)?;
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
            "Directorio de historial inseguro"
        );
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("exclusive.lock"))?;
        file.try_lock()
            .context("Ya hay un supervisor nocturno activo para este proyecto")?;
        Ok(Self {
            _lock: file,
            dir,
            data: load(p)?,
        })
    }
    pub fn save(&self) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(&self.dir)?;
        serde_json::to_writer(&mut tmp, &self.data)?;
        tmp.flush()?;
        ensure!(
            tmp.as_file().metadata()?.len() <= 8 * 1024 * 1024,
            "Historial lleno. Revisa los envíos pendientes"
        );
        tmp.as_file().sync_all()?;
        tmp.persist(self.dir.join("activity.json"))?;
        #[cfg(unix)]
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }
    pub fn record(&mut self, sample: &Value) -> Result<()> {
        self.append(sample)?;
        self.save()
    }
    fn append(&mut self, sample: &Value) -> Result<()> {
        let samples = self.data["samples"].as_array_mut().unwrap();
        samples.push(sample.clone());
        if samples.len() > 1440 {
            samples.drain(..samples.len() - 1440);
        }
        increment(&mut self.data["cycles"])?;
        for (name, count) in sample["agents"].as_object().into_iter().flatten() {
            if team::id(name).is_err() {
                continue;
            }
            let counters = &mut self.data["agents"][name];
            increment(&mut counters["observations"])?;
            for state in ["working", "blocked", "waiting", "unknown"] {
                if count[state].as_u64().unwrap_or(0) > 0 {
                    increment(&mut counters[state])?;
                }
            }
        }
        Ok(())
    }
}
fn increment(n: &mut Value) -> Result<()> {
    *n = json!(n
        .as_u64()
        .unwrap_or_default()
        .checked_add(1)
        .context("Contador agotado")?);
    Ok(())
}
pub fn history(p: &Project, clear: Option<&str>, reviewed: bool) -> Result<i32> {
    if let Some(task) = clear {
        let task = team::id(task)?;
        ensure!(
            reviewed,
            "Revisa team status y concilia el envío antes de usar --reviewed"
        );
        let mut journal = Journal::open(p)?;
        ensure!(
            journal.data["starts"]
                .as_object_mut()
                .unwrap()
                .remove(task)
                .is_some(),
            "No se encontró esa reserva local"
        );
        journal.save()?;
    }
    let mut data = load(p)?;
    data["summary"] = summarize(&data);
    println!("{data}");
    Ok(0)
}

pub fn summary(p: &Project) -> Result<Value> {
    Ok(summarize(&load(p)?))
}

fn summarize(data: &Value) -> Value {
    let entries = data["samples"].as_array().unwrap();
    let last = entries.iter().rev().find(|v| v["check"].is_i64());
    let mut completed = entries.iter().filter_map(|s| s["done"].as_i64());
    let delta = completed
        .clone()
        .next()
        .zip(completed.next_back())
        .map(|(a, b)| b.saturating_sub(a));
    let uncertain = data["starts"]
        .as_object()
        .unwrap()
        .values()
        .filter(|s| s["state"] != "submitted")
        .count();
    json!({"cycles":data["cycles"],"window":entries.len(),"done_change":delta,
           "paused":entries.iter().filter(|s|s.get("pause").is_some()).count(),
           "submitted":entries.iter().filter(|s|s["start"]["code"]==0).count(),
           "last_check":last.map(|v|&v["check"]),"checked_at":last.map(|v|&v["at"]),
           "uncertain":uncertain,"agents":data["agents"]})
}

pub fn lines(v: &Value) -> Vec<String> {
    let mut out = vec![
        format!("{} muestras · {} en la ventana", v["cycles"], v["window"]),
        format!(
            "Cambio en completadas · {}",
            v["done_change"]
                .as_i64()
                .map(|n| format!("{n:+}"))
                .unwrap_or_else(|| "sin datos".into())
        ),
        format!(
            "Envíos {} · inciertos {} · pausas {}",
            v["submitted"], v["uncertain"], v["paused"]
        ),
        format!(
            "Última prueba · {}",
            v["last_check"]
                .as_i64()
                .map(|n| format!("código {n}"))
                .unwrap_or_else(|| "sin datos".into())
        ),
    ];
    for (agent, sample) in v["agents"].as_object().into_iter().flatten() {
        if team::id(agent).is_ok() {
            out.push(format!(
                "{} · {} muestras activas · {} con bloqueo",
                agent,
                sample["working"].as_u64().unwrap_or(0),
                sample["blocked"].as_u64().unwrap_or(0)
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn day_of_samples_rolls_over_without_discarding_pending_sends() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut journal = Journal {
            _lock: File::create(tmp.path().join("lock"))?,
            dir: tmp.path().to_owned(),
            data: json!({"starts":{"motor":{"state":"uncertain"}},"cycles":0,"agents":{},"samples":[]}),
        };
        for minute in 0..1441 {
            journal.append(
                &json!({"at":minute*60,"done":minute/60,"agents":{"codex":{"working":1}}}),
            )?;
        }
        let summary = summarize(&journal.data);
        assert_eq!(summary["window"], 1440);
        assert_eq!(summary["cycles"], 1441);
        assert_eq!(summary["agents"]["codex"]["working"], 1441);
        assert_eq!(summary["done_change"], 24);
        assert_eq!(summary["uncertain"], 1);
        assert!(summary["last_check"].is_null());
        Ok(())
    }
}
