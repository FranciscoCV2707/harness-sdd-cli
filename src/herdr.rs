//! Optional Herdr adapter. Events only invalidate state. We never read pane output,
//! send prompts, acknowledge approvals or infer completed work from an idle agent.
use crate::project::{clean, local, Project};
use crate::snapshot::query;
use anyhow::{ensure, Context, Result};
use clap::{Args, Subcommand};
use serde_json::{json, Value};
use std::io::Write;
#[cfg(any(unix, test))]
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
#[cfg(unix)]
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};
#[cfg(any(unix, test))]
use std::sync::mpsc::{SyncSender, TrySendError};
use std::time::Duration;
#[cfg(unix)]
use std::{
    os::unix::net::UnixStream,
    sync::{Arc, Mutex},
};

#[derive(Args, Default, Clone)]
pub struct Target {
    /// Sesión local de Herdr, p. ej. roblox
    #[arg(long, conflicts_with = "machine")]
    pub session: Option<String>,
    /// Perfil SSH guardado en Herdr. Usa la sesión asociada al perfil
    #[arg(long, requires = "remote_root")]
    pub machine: Option<String>,
    /// Ruta absoluta de este proyecto en la máquina indicada
    #[arg(long, requires = "machine")]
    pub remote_root: Option<String>,
}

#[derive(Subcommand)]
pub enum Herdr {
    /// Sesiones locales conocidas por Herdr
    Sessions,
    /// Consultar agentes solo de esta raíz y sus worktrees
    Status {
        #[command(flatten)]
        target: Target,
        #[arg(long)]
        json: bool,
    },
    /// Observar cambios en JSON por línea. Ctrl+C finaliza la observación
    Watch {
        #[command(flatten)]
        target: Target,
        #[arg(long, default_value_t=60, value_parser=clap::value_parser!(u64).range(5..=3600))]
        interval: u64,
        #[arg(long,value_parser=clap::value_parser!(u64).range(1..))]
        count: Option<u64>,
    },
    /// Dar foco al panel de un agente, sin introducir texto
    Focus {
        pane: String,
        #[command(flatten)]
        target: Target,
    },
}

fn valid_session(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && name.len() <= 64
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

impl Target {
    fn command(&self) -> Result<Command> {
        let mut cmd = Command::new("herdr");
        local(&mut cmd);
        match (&self.session, &self.machine, &self.remote_root) {
            (Some(name), None, None) => {
                ensure!(valid_session(name), "Nombre de sesión inválido");
                cmd.args(["--session", name]);
            }
            (None, Some(machine), Some(root)) => {
                ensure!(
                    !machine.trim().is_empty()
                        && !machine.starts_with('-')
                        && !machine.chars().any(char::is_control),
                    "Perfil inválido"
                );
                ensure!(
                    remote_path(root).is_some(),
                    "Usa una ruta remota absoluta del proyecto"
                );
                cmd.args(["--machine", machine]);
            }
            (None, None, None) => (),
            _ => anyhow::bail!("Usa --session o bien --machine con --remote-root"),
        }
        Ok(cmd)
    }
}

// Never resolve a remote path on the client. Require an absolute, unambiguous
// project path and match whole path components, including drive on Windows.
fn remote_path(raw: &str) -> Option<String> {
    let path = if raw.starts_with('/') {
        raw.to_owned()
    } else if raw.as_bytes().first()?.is_ascii_alphabetic()
        && matches!(raw.get(1..3), Some(":\\" | ":/"))
    {
        raw.replace('\\', "/")
    } else {
        return None;
    };
    let path = path.trim_end_matches('/');
    (!path.is_empty()
        && !path.ends_with(':')
        && !path.contains("//")
        && !path.chars().any(char::is_control)
        && !path.split('/').any(|c| matches!(c, "." | "..")))
    .then(|| path.to_owned())
}

fn local_match(root: &Path, cwd: &str) -> bool {
    let path = Path::new(cwd);
    if !path.is_absolute() {
        return false;
    }
    let Ok(path) = path.canonicalize() else {
        return false;
    };
    path.starts_with(root)
        && !path.ancestors().take_while(|d| *d != root).any(|d| {
            d.join(".git").exists()
                || d.join("init.config.sh").is_file()
                || d.join("harness.py").is_file()
        })
}

fn belongs(p: &Project, target: &Target, agent: &Value, workspaces: &[Value]) -> bool {
    let Some(cwd) = agent["foreground_cwd"]
        .as_str()
        .or_else(|| agent["cwd"].as_str())
    else {
        return false;
    };
    let tree = workspaces
        .iter()
        .find(|w| agent["workspace_id"].is_string() && agent["workspace_id"] == w["workspace_id"])
        .map(|w| &w["worktree"])
        .filter(|w| w.is_object());
    let linked = tree.and_then(|w| Some((w["repo_root"].as_str()?, w["checkout_path"].as_str()?)));
    if let Some(remote) = &target.remote_root {
        let Some(root) = remote_path(remote) else {
            return false;
        };
        let checkout = match linked {
            Some((repo, checkout)) if remote_path(repo).as_ref() == Some(&root) => {
                remote_path(checkout)
            }
            _ if tree.is_some() => None,
            _ => Some(root),
        };
        return checkout
            .zip(remote_path(cwd))
            .is_some_and(|(base, path)| path == base || path.starts_with(&(base + "/")));
    }
    // SDD opens linked worktrees outside the project directory. Only use the
    // checkout reported by the server for this very repository and workspace.
    match linked {
        Some((repo, checkout))
            if Path::new(repo).is_absolute()
                && Path::new(checkout).is_absolute()
                && Path::new(repo).canonicalize().ok().as_ref() == Some(&p.root) =>
        {
            Path::new(checkout)
                .canonicalize()
                .is_ok_and(|d| local_match(&d, cwd))
        }
        _ if tree.is_some() => false,
        _ => local_match(&p.root, cwd),
    }
}

fn valid_pane(id: &str) -> bool {
    let Some((ws, n)) = id.strip_prefix('w').and_then(|s| s.split_once(":p")) else {
        return false;
    };
    [ws, n].iter().all(|s| {
        !s.is_empty()
            && s.len() <= 16
            && s.bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_uppercase())
    })
}

fn scoped(p: &Project, target: &Target, response: &Value) -> Result<Value> {
    let data = &response["result"]["snapshot"];
    let raw = data["agents"]
        .as_array()
        .context("Herdr no devolvió la lista de agentes")?;
    let workspaces = data["workspaces"]
        .as_array()
        .context("Respuesta de Herdr sin espacios de trabajo")?;
    let mut agents = vec![];
    let mut seen = std::collections::HashSet::new();
    for a in raw {
        let id = a["pane_id"]
            .as_str()
            .context("Falta identificador de panel")?;
        ensure!(
            valid_pane(id) && seen.insert(id),
            "Panel de Herdr inválido o ambiguo"
        );
        if !belongs(p, target, a, workspaces) {
            continue;
        }
        let label = |key: &str| {
            a[key]
                .as_str()
                .map(|s| clean(s).chars().take(80).collect::<String>())
        };
        let state = a["agent_status"]
            .as_str()
            .filter(|s| matches!(*s, "idle" | "working" | "blocked" | "done"))
            .unwrap_or("unknown");
        agents.push(
            json!({"pane_id":id, "name":label("name"),"agent":label("agent"),"agent_status":state}),
        );
    }
    let blocked = agents
        .iter()
        .filter(|a| a["agent_status"] == "blocked")
        .count();
    Ok(json!({"agents":agents,"blocked":blocked}))
}

pub fn snapshot(p: &Project, target: &Target) -> Result<Value> {
    let v = query(target.command()?.args(["api", "snapshot"]), 15)
        .context("No se pudo consultar Herdr. Revisa la sesión o el perfil SSH")?;
    scoped(p, target, &v)
}

pub fn lines(v: &Value) -> Vec<String> {
    let agents = v["agents"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut out = vec![format!(
        "Herdr · {} agentes · {} requieren atención",
        agents.len(),
        v["blocked"]
    )];
    for a in agents {
        let status = match a["agent_status"].as_str() {
            Some("blocked") => "pregunta o aprobación",
            Some("working") => "trabajando",
            Some("done") => "en espera · turno por revisar",
            Some("idle") => "en espera",
            _ => "estado incierto",
        };
        let name = a["name"]
            .as_str()
            .or_else(|| a["agent"].as_str())
            .unwrap_or("agente");
        out.push(format!(
            "{} · {} · {status}",
            a["pane_id"].as_str().unwrap_or("?"),
            clean(name)
        ));
    }
    out
}

pub fn focus(p: &Project, target: &Target, pane: &str) -> Result<i32> {
    ensure!(valid_pane(pane), "Indica el panel, p. ej. w1:p1");
    let v = snapshot(p, target)?;
    ensure!(
        v["agents"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["pane_id"] == pane)),
        "El panel no pertenece a un agente de este proyecto"
    );
    let response = query(target.command()?.args(["agent", "focus", pane]), 15)?;
    ensure!(
        response["result"]["agent"]["pane_id"] == pane,
        "Herdr no confirmó el foco del panel solicitado"
    );
    Ok(0)
}

pub fn run(p: &Project, op: Herdr) -> Result<i32> {
    match op {
        Herdr::Sessions => {
            let v = query(
                Target::default()
                    .command()?
                    .args(["session", "list", "--json"]),
                15,
            )?;
            let sessions = v["sessions"]
                .as_array()
                .context("Lista de sesiones incompatible")?
                .iter()
                .map(|s| json!({"name":s["name"],"running":s["running"]}))
                .collect::<Vec<_>>();
            println!("{}", json!({"sessions":sessions}));
        }
        Herdr::Status { target, json } => {
            let v = snapshot(p, &target)?;
            if json {
                println!("{v}")
            } else {
                println!("{}", lines(&v).join("\n"))
            }
        }
        Herdr::Watch {
            target,
            interval,
            count,
        } => {
            let events = if cfg!(unix) && target.machine.is_none() {
                Some(watch(p, &target)?)
            } else {
                None
            };
            let mut output = std::io::stdout().lock();
            let mut last_ok = false;
            for i in 0..count.unwrap_or(u64::MAX) {
                let wait = Duration::from_secs(if i == 0 { 3 } else { interval });
                let source = match &events {
                    Some(rx) => match rx.recv_timeout(wait) {
                        Ok(true) => "events",
                        Ok(false) => "reconnecting",
                        Err(mpsc::RecvTimeoutError::Timeout) => "poll",
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            anyhow::bail!("Observador interrumpido")
                        }
                    },
                    None => {
                        if i != 0 {
                            std::thread::sleep(wait);
                        }
                        "poll"
                    }
                };
                let mut v = match snapshot(p, &target) {
                    Ok(state) => {
                        last_ok = true;
                        state
                    }
                    Err(_) => {
                        last_ok = false;
                        json!({"stale":true,"error":"Herdr no disponible"})
                    }
                };
                v["source"] = json!(source);
                writeln!(output, "{v}")?;
                output.flush()?;
            }
            ensure!(last_ok, "No hay una lectura reciente de Herdr");
        }
        Herdr::Focus { target, pane } => return focus(p, &target, &pane),
    }
    Ok(0)
}

// Resolve the endpoint through Herdr itself. This preserves XDG/APPDATA paths,
// release vs development names and named sessions. Never read it from a repo.
#[cfg(unix)]
fn endpoint(target: &Target) -> Result<PathBuf> {
    if target.session.is_none() {
        if let Some(path) = std::env::var_os("HERDR_SOCKET_PATH") {
            return Ok(path.into());
        }
    }
    let name = target
        .session
        .clone()
        .or_else(|| std::env::var("HERDR_SESSION").ok())
        .unwrap_or_else(|| "default".into());
    let v = query(
        Target::default()
            .command()?
            .args(["session", "list", "--json"]),
        15,
    )?;
    let sessions = v["sessions"]
        .as_array()
        .context("Sesiones de Herdr incompatibles")?;
    let mut matches = sessions.iter().filter(|s| s["name"] == name);
    let path = matches
        .next()
        .and_then(|s| s["socket_path"].as_str())
        .context("Sin socket de Herdr")?;
    ensure!(matches.next().is_none(), "Nombre de sesión ambiguo");
    Ok(path.into())
}

#[cfg(any(unix, test))]
fn subscriptions(p: &Project, target: &Target, response: &Value) -> Result<Value> {
    let s = &response["result"]["snapshot"];
    let mut subs = vec![
        json!({"type":"pane.agent_detected"}),
        json!({"type":"pane.exited"}),
        json!({"type":"pane.moved"}),
        json!({"type":"pane.closed"}),
        json!({"type":"worktree.opened"}),
        json!({"type":"worktree.created"}),
        json!({"type":"worktree.removed"}),
    ];
    let workspaces = s["workspaces"]
        .as_array()
        .context("Sin espacios de Herdr")?;
    for pane in s["panes"].as_array().context("Sin paneles de Herdr")? {
        if belongs(p, target, pane, workspaces) {
            let id = pane["pane_id"]
                .as_str()
                .filter(|s| valid_pane(s))
                .context("Panel desconocido")?;
            subs.push(json!({"type":"pane.agent_status_changed","pane_id":id}));
        }
    }
    Ok(json!({"id":"sdd","method":"events.subscribe","params":{"subscriptions":subs}}))
}

#[cfg(any(unix, test))]
fn read_event(input: &mut impl BufRead) -> Result<Value> {
    let mut buf = vec![];
    input.take(1024 * 1024 + 1).read_until(b'\n', &mut buf)?;
    ensure!(
        buf.last() == Some(&b'\n') && buf.len() <= 1024 * 1024,
        "Evento incompleto o demasiado grande"
    );
    let event: Value = serde_json::from_slice(&buf)?;
    ensure!(
        event.get("error").is_none(),
        "Se perdieron eventos o la suscripción no es válida"
    );
    Ok(event)
}

#[cfg(any(unix, test))]
fn observe(
    mut socket: impl Read + Write,
    request: &Value,
    tx: &SyncSender<bool>,
    disconnected: &mut bool,
) -> Result<()> {
    writeln!(socket, "{request}")?;
    socket.flush()?;
    let mut stream = BufReader::new(socket);
    let ack = read_event(&mut stream)?;
    ensure!(
        ack["id"] == "sdd" && ack["result"]["type"] == "subscription_started",
        "Herdr no confirmó la suscripción"
    );
    // Invalidate even on the first ack, so a snapshot on a separate connection
    // covers transitions that occurred while subscribing.
    tx.send(true)?;
    *disconnected = false;
    loop {
        let event = read_event(&mut stream)?;
        // A changed pane set needs new IDs. Never replay cached event payloads.
        if event["event"] != "pane.agent_status_changed" {
            return Ok(());
        }
        match tx.try_send(true) {
            Ok(()) | Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => return Ok(()),
        }
    }
}

#[cfg(unix)]
#[derive(Default)]
struct Subscription {
    closed: bool,
    socket: Option<UnixStream>,
}

/// Dropping an observer interrupts even a completely idle subscription.
pub struct Events {
    rx: Receiver<bool>,
    #[cfg(unix)]
    active: Arc<Mutex<Subscription>>,
    #[cfg(unix)]
    worker: std::thread::Thread,
}

impl std::ops::Deref for Events {
    type Target = Receiver<bool>;
    fn deref(&self) -> &Self::Target {
        &self.rx
    }
}

#[cfg(unix)]
impl Drop for Events {
    fn drop(&mut self) {
        let mut state = self.active.lock().unwrap();
        state.closed = true;
        self.worker.unpark();
        if let Some(socket) = state.socket.take() {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
    }
}

#[cfg(not(unix))]
pub fn watch(_p: &Project, _target: &Target) -> Result<Events> {
    anyhow::bail!("En Windows se usa el estado periódico de Herdr")
}

/// Each true requests a fresh snapshot on a separate connection. False marks
/// stale state until a new subscription or an independent poll succeeds.
#[cfg(unix)]
pub fn watch(p: &Project, target: &Target) -> Result<Events> {
    ensure!(
        target.machine.is_none(),
        "Usa consultas periódicas para perfiles SSH"
    );
    target.command()?;
    let p = p.clone();
    let target = target.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let active = Arc::new(Mutex::new(Subscription::default()));
    let shared = active.clone();
    let handle = std::thread::Builder::new()
        .name("herdr-events".into())
        .spawn(move || {
            let mut delay = 1;
            let mut disconnected = false;
            while !shared.lock().unwrap().closed {
                let result = (|| -> Result<()> {
                    let state = query(target.command()?.args(["api", "snapshot"]), 15)?;
                    let request = subscriptions(&p, &target, &state)?;
                    let path = endpoint(&target)?;
                    ensure!(path.is_absolute(), "Se requiere un socket absoluto");
                    let socket = UnixStream::connect(&path)?;
                    socket.set_write_timeout(Some(Duration::from_secs(3)))?;
                    {
                        let mut state = shared.lock().unwrap();
                        ensure!(!state.closed, "El panel se cerró");
                        state.socket = Some(socket.try_clone()?);
                    }
                    observe(socket, &request, &tx, &mut disconnected)
                })();
                shared.lock().unwrap().socket.take();
                if !disconnected && tx.send(false).is_err() {
                    break;
                }
                disconnected = true;
                if result.is_ok() {
                    delay = 1;
                    std::thread::park_timeout(Duration::from_millis(200));
                } else {
                    std::thread::park_timeout(Duration::from_secs(delay));
                    delay = (delay * 2).min(30);
                }
            }
        })?;
    Ok(Events {
        rx,
        active,
        worker: handle.thread().clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Kind;
    use std::io::Cursor;

    fn project(root: &Path) -> Project {
        Project {
            kind: Kind::Sdd,
            root: root.canonicalize().unwrap(),
            power: None,
        }
    }

    #[test]
    fn session_and_machine_selectors_are_separate() {
        for name in ["../other", "..", "--remote", "bad name", ""] {
            assert!(Target {
                session: Some(name.into()),
                ..Default::default()
            }
            .command()
            .is_err());
        }
        for bad in [
            "not-absolute",
            "/app/../foreign",
            "//foreign/path",
            "/",
            "C:\\",
        ] {
            assert!(remote_path(bad).is_none());
        }
        let mut target = Target {
            machine: Some("equipo de trabajo".into()),
            remote_root: Some("C:\\apps\\faro".into()),
            ..Default::default()
        };
        let cmd = target.command().unwrap();
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            ["--machine", "equipo de trabajo"]
        );
        target.session = Some("roblox".into());
        assert!(target.command().is_err());
    }

    #[test]
    fn remote_scope_respects_project_and_worktree() {
        let p = project(Path::new("."));
        let t = Target {
            machine: Some("remote".into()),
            remote_root: Some("/app".into()),
            ..Default::default()
        };
        let agents = json!([
            {"pane_id":"w1:p1","cwd":"/app","foreground_cwd":"/app/src","agent_status":"done","title":"private"},
            {"pane_id":"w1:p2","cwd":"/app","foreground_cwd":"/app-other","agent_status":"blocked"},
            {"pane_id":"w1:p3","cwd":"/app/../other","agent_status":"blocked"},
            {"pane_id":"w2:p1","workspace_id":"w2","cwd":"/tmp/linked","agent_status":"blocked","tokens":{"secret":"private"}},
            {"pane_id":"w2:p2","workspace_id":"w2","cwd":"/app/other","agent_status":"working"}
        ]);
        let raw = json!({"result":{"snapshot":{"agents":agents,"panes":agents,
            "workspaces":[{"workspace_id":"w2","worktree":{"repo_root":"/app","checkout_path":"/tmp/linked"}}]}}});
        let v = scoped(&p, &t, &raw).unwrap();
        assert_eq!(v["blocked"], 1);
        assert_eq!(v["agents"].as_array().unwrap().len(), 2);
        assert!(!v.to_string().contains("private"));
        assert!(lines(&v).join(" ").contains("por revisar"));
        let request = subscriptions(&p, &t, &raw).unwrap();
        assert!(!request.to_string().contains("w1:p2"));
        assert!(request.to_string().contains("w2:p1"));
        assert_eq!(request["method"], "events.subscribe");
    }

    #[test]
    fn nested_projects_and_duplicate_panels_are_not_accepted() {
        let tmp = tempfile::tempdir().unwrap();
        let p = project(tmp.path());
        let nested = p.root.join("other");
        std::fs::create_dir_all(nested.join(".git")).unwrap();
        assert!(!belongs(
            &p,
            &Target::default(),
            &json!({"cwd":nested}),
            &[]
        ));
        let row = json!({"pane_id":"w1:p1","cwd":p.root,"agent_status":"working"});
        let state = json!({"result":{"snapshot":{"agents":[row,row],"workspaces":[]}}});
        assert!(scoped(&p, &Target::default(), &state).is_err());
    }

    struct Duplex(Cursor<Vec<u8>>, Vec<u8>);
    impl Read for Duplex {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            self.0.read(buf)
        }
    }
    impl Write for Duplex {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.1.write(buf)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn bursts_coalesce_and_loss_forces_resubscription() {
        let ack = json!({"id":"sdd","result":{"type":"subscription_started"}});
        let update = json!({"event":"pane.agent_status_changed","data":{"pane_id":"w1:p1","agent_status":"done"}});
        let lost = json!({"id":"sdd","error":{"code":"events_lost"}});
        let mut io = Duplex(
            Cursor::new(format!("{ack}\n{update}\n{update}\n{lost}\n").into_bytes()),
            vec![],
        );
        let request = json!({"id":"sdd","method":"events.subscribe"});
        let (tx, rx) = mpsc::sync_channel(2);
        assert!(observe(&mut io, &request, &tx, &mut false).is_err());
        assert_eq!(rx.try_iter().collect::<Vec<_>>(), [true, true]);
        assert_eq!(String::from_utf8(io.1).unwrap(), format!("{request}\n"));
        let mut next = Duplex(
            Cursor::new(format!("{ack}\n{{\"event\":\"pane.exited\"}}\n").into_bytes()),
            vec![],
        );
        observe(&mut next, &request, &tx, &mut false).unwrap();
        assert!(rx.try_recv().unwrap());
        assert!(read_event(&mut Cursor::new(vec![b'a'; 1024 * 1024 + 1])).is_err());
    }
}
