//! Local state is never trusted as a path or approval. The session journal is
//! fsynced before spawning; interrupted submissions are never silently replayed.
use crate::{
    journal,
    project::{self, Project},
    team,
};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub fn dir(p: &Project) -> Result<PathBuf> {
    let base = journal::base()?;
    let here = journal::directory(p)?;
    let path = here.join("auto");
    for root in [&base, &here, &path] {
        ensure!(
            !root.starts_with(&p.root),
            "HARNESS_STATE_DIR debe estar fuera del proyecto"
        );
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(root)?;
        ensure!(
            fs::symlink_metadata(root)?.is_dir() && !root.canonicalize()?.starts_with(&p.root),
            "Estado de usuario inseguro"
        );
    }
    Ok(path)
}

pub fn put(path: &Path, v: &Value) -> Result<()> {
    let mut t = tempfile::NamedTempFile::new_in(path.parent().context("Ruta incompleta")?)?;
    serde_json::to_writer(&mut t, v)?;
    t.flush()?;
    ensure!(
        t.as_file().metadata()?.len() <= 8 * 1024 * 1024,
        "Historial lleno"
    );
    t.as_file().sync_all()?;
    t.persist(path)?;
    #[cfg(unix)]
    File::open(path.parent().unwrap())?.sync_all()?;
    Ok(())
}
pub fn get(path: &Path) -> Result<Option<Value>> {
    let m = match path.symlink_metadata() {
        Err(ref err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        m => m?,
    };
    ensure!(
        m.is_file() && m.len() <= 8 * 1024 * 1024,
        "Estado inválido o enlazado"
    );
    Ok(Some(serde_json::from_reader(
        File::open(path)?.take(8 * 1024 * 1024),
    )?))
}
pub fn load(p: &Project) -> Result<Value> {
    let value=get(&dir(p)?.join("progress.json"))?.unwrap_or_else(||json!({
        "schema":1,"project":p.description(),"phase":"idle","work":{},"quotas":{},"events":[],"calls":0,
        "completed":0,"drafts":0,"updated":0,"round":0
    }));
    ensure!(
        value["schema"] == 1
            && value["project"] == p.description()
            && value["work"].is_object()
            && value["events"].is_array(),
        "Estado automático ajeno o ilegible"
    );
    Ok(value)
}

pub fn persist(root: &Path, state: &mut Value, phase: &str, message: &str) -> Result<()> {
    let now = journal::now()?;
    state["updated"] = json!(now);
    state["phase"] = json!(phase);
    if !message.is_empty() {
        let line: String = project::clean(message).chars().take(480).collect();
        let events = state["events"].as_array_mut().unwrap();
        while events.len() >= 120 {
            events.remove(0);
        }
        events.push(json!({"at":now,"message":line}));
        eprintln!("{line}");
    }
    put(&root.join("progress.json"), state)
}

pub fn lock(path: &Path) -> Result<File> {
    if let Ok(m) = path.symlink_metadata() {
        ensure!(m.is_file(), "Bloqueo redirigido")
    }
    let f = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    f.try_lock().context("Ya hay una sesión activa")?;
    Ok(f)
}

pub fn policy(p: &Project) -> Result<Value> {
    let v = get(&dir(p)?.join("policy.json"))?
        .context("Configura tus cuentas con harness auto setup")?;
    let now = journal::now()?;
    let clients = v["clients"]
        .as_array()
        .context("Selección de cuentas inválida")?;
    ensure!(
        v["project"] == p.description()
            && v["included_only"] == true
            && v["expires"]
                .as_u64()
                .is_some_and(|t| t > now && t - now <= 86400)
            && (1..=4).contains(&clients.len())
            && clients.iter().all(|c| c
                .as_str()
                .is_some_and(|id| crate::providers::IDS.contains(&id))),
        "Autorización de cuenta inválida o caducada. Repite harness auto setup"
    );
    Ok(v)
}

pub fn work_path(root: &Path, entry: &Value) -> Result<PathBuf> {
    let token = entry["tree"]
        .as_str()
        .context("Falta el directorio de esta tarea")?;
    ensure!(
        token.len() == 20 && token.bytes().all(|b| b.is_ascii_hexdigit()),
        "Identificador local inválido"
    );
    let work = root.join(token);
    ensure!(
        work.symlink_metadata()?.is_dir()
            && work.canonicalize()?.parent() == Some(&root.canonicalize()?),
        "Copia de trabajo ausente o redirigida"
    );
    Ok(work)
}

pub fn recover(p: &Project, id: &str, reviewed: bool) -> Result<()> {
    let id = team::id(id)?;
    let root = dir(p)?;
    let _lock = lock(&root.join("run.lock"))?;
    let mut s = load(p)?;
    let entry = &s["work"][id];
    ensure!(entry.is_object(), "No hay reserva para esa tarea");
    let folder = work_path(&root, entry)?;
    println!("Copia conservada · {}", folder.display());
    ensure!(reviewed,"Comprueba el estado de clientes, Git y la cuota. Para liberar la tarea usa harness auto recover {id} --reviewed. No borra la copia.");
    for &name in &crate::providers::IDS {
        let mut lease = Lease::acquire(name)?;
        if let Some(record) = get(&lease.marker)? {
            if record["project"] == p.description() && record["task"] == id {
                lease.finish()?;
            }
        }
    }
    s["work"].as_object_mut().unwrap().remove(id);
    persist(
        &root,
        &mut s,
        "paused",
        &format!(
            "Reserva de {id} liberada tras revisión. Se conserva {}",
            folder.display()
        ),
    )
}

/// Interprocess account lease plus a durable intent. A kernel lock alone
/// cannot distinguish a crashed sender from a successfully completed request.
pub struct Lease {
    _file: File,
    marker: PathBuf,
}
impl Lease {
    pub fn acquire(name: &str) -> Result<Self> {
        Self::acquire_in(&journal::base()?, name)
    }
    pub(super) fn acquire_in(root: &Path, name: &str) -> Result<Self> {
        ensure!(crate::providers::IDS.contains(&name), "Cliente inválido");
        let f = lock(&root.join(format!("account-{name}.lock")))?;
        Ok(Self {
            _file: f,
            marker: root.join(format!("account-{name}.json")),
        })
    }
    pub fn free(&self) -> Result<()> {
        if let Some(v) = get(&self.marker)? {
            bail!(
                "Solicitud anterior incierta. Revisa {} en su proyecto original y usa auto recover",
                v["task"]
            )
        }
        Ok(())
    }
    pub fn begin(&self, p: &Project, id: &str) -> Result<()> {
        self.free()?;
        put(
            &self.marker,
            &json!({"project":p.description(),"task":id,"started":journal::now()?}),
        )
    }
    pub fn finish(&mut self) -> Result<()> {
        fs::remove_file(&self.marker)?;
        Ok(())
    }
}
