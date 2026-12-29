//! One monitor per project. Render from cached snapshots, never from live subprocess output.
use crate::{
    herdr, insights, overview,
    project::{clean, Project},
    routing,
};
use anyhow::Result;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    Git,
    Sessions,
    Agents,
    Route,
    Audit,
    Usage,
    Accounts,
    History,
}

impl Page {
    pub fn key(ch: char) -> Option<Self> {
        Some(match ch {
            'v' => Self::Git,
            't' => Self::Sessions,
            'h' => Self::Agents,
            'p' => Self::Route,
            'f' => Self::Audit,
            'd' | 'u' => Self::Usage,
            'a' => Self::Accounts,
            'y' => Self::History,
            _ => return None,
        })
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Git => " Git · cambios ",
            Self::Sessions => " Terminales ",
            Self::Agents => " Agentes ",
            Self::Route => " Reparto propuesto ",
            Self::Audit => " Auditoría local ",
            Self::Usage => " Metas · ritmo · consumo local ",
            Self::Accounts => " Cuotas del proyecto ",
            Self::History => " Historial local ",
        }
    }
    fn report(self) -> bool {
        matches!(
            self,
            Self::Audit | Self::Git | Self::Usage | Self::Sessions | Self::History
        )
    }
}

fn worker<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Receiver<Result<T>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}

fn read<T>(rx: &Receiver<Result<T>>) -> Option<Result<T>> {
    match rx.try_recv() {
        Ok(v) => Some(v),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(anyhow::anyhow!("Lectura interrumpida"))),
    }
}

type Feed = Receiver<Result<Value>>;
#[derive(Default)]
pub struct Monitor {
    pub page: Option<Page>,
    pub target: herdr::Target,
    events: Option<herdr::Events>,
    connected: bool,
    herdr: Value,
    native: Value,
    error: Option<String>,
    pending: Option<Feed>,
    refresh: bool,
    last: Option<Instant>,
    report: Option<(Page, Feed)>,
    pub sessions: Vec<Value>,
    cache: HashMap<Page, (Instant, Vec<String>)>,
    plan: Vec<String>,
    focus: Option<Receiver<Result<i32>>>,
    notice: Option<String>,
}
impl Monitor {
    fn enabled(&self) -> bool {
        self.target.session.is_some() || self.target.machine.is_some()
    }
    pub fn native(&mut self, p: &Project, v: Value) {
        self.plan = if v.is_null() {
            Vec::new()
        } else {
            routing::plan(p, &v)
                .map(|r| plan_lines(&r))
                .unwrap_or_else(|e| vec![clean(&e.to_string())])
        };
        self.native = v;
    }
    pub fn every_interval(&mut self) {
        self.refresh = self.enabled();
    }
    pub fn open(&mut self, p: &Project, page: Page, force: bool) {
        self.page = Some(page);
        if !page.report() || self.report.is_some() {
            return;
        }
        if !force
            && self.cache.get(&page).is_some_and(|(t, _)| {
                t.elapsed()
                    < Duration::from_secs(if matches!(page, Page::Git | Page::Sessions) {
                        2
                    } else {
                        60
                    })
            })
        {
            return;
        }
        let p = p.clone();
        self.report = Some((
            page,
            worker(move || match page {
                Page::History => crate::journal::summary(&p),
                Page::Audit => insights::audit(&p),
                Page::Usage => insights::stats(&p),
                Page::Git => diff(&p).map(Value::String),
                Page::Sessions => crate::terminal::list(&p).map(Value::Array),
                _ => unreachable!(),
            }),
        ));
    }
    pub fn focus_first(&mut self, p: &Project) {
        if self.page != Some(Page::Agents) || self.focus.is_some() {
            return;
        }
        let Some(id) = self.herdr["agents"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|v| v["agent_status"] == "blocked")
            .and_then(|v| v["pane_id"].as_str())
        else {
            return;
        };
        let (p, target, id) = (p.clone(), self.target.clone(), id.to_string());
        self.focus = Some(worker(move || herdr::focus(&p, &target, &id)));
        self.notice = Some("Enfocando el primer panel bloqueado…".into());
    }
    pub fn poll(&mut self, p: &Project, live: bool) -> bool {
        let mut dirty = false;
        if live && cfg!(unix) && self.events.is_none() && self.target.session.is_some() {
            self.events = herdr::watch(p, &self.target).ok();
        }
        if let Some(connected) = self.events.as_ref().and_then(|rx| rx.try_iter().last()) {
            self.connected = connected;
            if connected {
                self.refresh = true;
            } else {
                self.pending = None;
                self.herdr = Value::Null;
            }
            dirty = true;
        }
        if let Some(result) = self.pending.as_ref().and_then(read) {
            self.pending = None;
            match result {
                Ok(data) => {
                    self.herdr = data;
                    self.error = None;
                }
                Err(e) => {
                    self.herdr = Value::Null;
                    self.error = Some(clean(&e.to_string()));
                }
            }
            dirty = true;
        }
        // Bursts collapse to one read. An event arriving during a read triggers a follow-up.
        if self.refresh
            && self.pending.is_none()
            && self
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(750))
        {
            let (p, target) = (p.clone(), self.target.clone());
            self.pending = Some(worker(move || herdr::snapshot(&p, &target)));
            self.last = Some(Instant::now());
            self.refresh = false;
        }
        if let Some((page, result)) = self
            .report
            .as_ref()
            .and_then(|(page, rx)| read(rx).map(|r| (*page, r)))
        {
            self.report = None;
            let lines = match result {
                Ok(v) if page == Page::History => crate::journal::lines(&v),
                Ok(Value::Array(sessions)) if page == Page::Sessions => {
                    self.sessions = sessions;
                    vec![]
                }
                Ok(Value::String(text)) if page == Page::Git => {
                    text.lines().map(String::from).collect()
                }
                Ok(v) => insights::lines(&v),
                Err(e) => vec![clean(&format!("{e:#}"))],
            };
            self.cache.insert(page, (Instant::now(), lines));
            if let Some(shown) = self.page.filter(|&shown| shown != page) {
                self.open(p, shown, false);
            }
            dirty = true;
        }
        if let Some(out) = self.focus.as_ref().and_then(read) {
            self.focus = None;
            self.notice = Some(match out {
                Ok(_) => "Panel enfocado en Herdr".into(),
                Err(e) => clean(&e.to_string()),
            });
            dirty = true;
        }
        dirty
    }
    pub fn alerts(&self) -> Vec<String> {
        let mut items = overview::inbox(&self.native, &self.herdr);
        items.extend(self.error.clone());
        items
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.report.is_some() || self.focus.is_some() || self.refresh
    }
    pub fn watching(&self) -> bool {
        self.events.is_some()
    }
    pub fn detail(&self, page: Page) -> Vec<String> {
        let mut lines = Vec::new();
        if page == Page::Agents {
            if let Some(e) = &self.error {
                lines.push(e.clone());
            } else if self.enabled() {
                lines.push(
                    if self.connected {
                        "Herdr · eventos activos"
                    } else if self.target.machine.is_some() {
                        "Herdr · lectura SSH periódica"
                    } else {
                        "Herdr · lectura periódica, eventos sin conectar"
                    }
                    .into(),
                );
                if self.herdr.is_null() {
                    lines.push("Sin estado actual de Herdr".into());
                }
            }
        }
        match page {
            Page::Accounts => lines.push("Cuotas declaradas y observadas por el harness".into()),
            Page::Agents => {
                if !self.herdr.is_null() {
                    lines.extend(herdr::lines(&self.herdr));
                }
                if self.herdr["blocked"].as_u64().unwrap_or(0) > 0 {
                    lines.push("g · enfocar el primer bloqueo en Herdr".into());
                }
                if let Some(s) = &self.notice {
                    lines.push(s.clone());
                }
            }
            Page::Route => {
                if self.plan.is_empty() {
                    lines.push("Se necesita una lectura nativa".into());
                }
                lines.extend(self.plan.clone());
            }
            _ => {
                if let Some((other, _)) = &self.report {
                    if *other == page {
                        lines.push("Consultando…".into());
                    } else {
                        lines.push("Otra consulta está en curso. Pulsa r al finalizar.".into());
                    }
                }
                if let Some((_, data)) = self.cache.get(&page) {
                    lines.extend(data.clone());
                    lines.push("r · volver a consultar".into());
                }
            }
        }
        lines
    }
}
fn plan_lines(plan: &Value) -> Vec<String> {
    let hw = &plan["resources"];
    let mut out = vec![format!(
        "{} plazas · {} procesos de compilación",
        hw["slots"], hw["jobs"]
    )];
    for r in hw["reasons"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        out.push(clean(r));
    }
    for group in ["assignments", "blocked"] {
        for item in plan[group].as_array().into_iter().flatten() {
            out.push(format!(
                "{} → {} · {}",
                item["task"].as_str().unwrap_or("?"),
                item["agent"].as_str().unwrap_or("espera"),
                item["reason"].as_str().unwrap_or("?")
            ));
        }
    }
    out
}
/// Local, bounded Git view. Only activated by the CLI or a trusted dashboard.
pub fn diff(p: &Project) -> Result<String> {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let mut output = String::new();
    for (title, args) in [
        (
            "Estado",
            &["status", "--short", "--branch", "--ignore-submodules=all"][..],
        ),
        (
            "En el índice",
            &[
                "diff",
                "--cached",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--ignore-submodules=all",
                "--",
            ],
        ),
        (
            "Sin preparar",
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--ignore-submodules=all",
                "--",
            ],
        ),
    ] {
        let mut child = crate::project::local(&mut Command::new("git"))
            .current_dir(&p.root)
            .args([
                "--no-optional-locks",
                "--no-pager",
                "-c",
                "core.fsmonitor=false",
            ])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdout = child.stdout.take().expect("piped");
        const LIMIT: u64 = 128 * 1024;
        let rx = worker(move || {
            let mut bytes = vec![];
            stdout.take(LIMIT + 1).read_to_end(&mut bytes)?;
            Ok(bytes)
        });
        let start = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if start.elapsed() > Duration::from_secs(5) {
                let _ = child.kill();
                let _ = child.wait();
                anyhow::bail!("Git tardó demasiado")
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        let mut bytes = rx.recv_timeout(Duration::from_secs(1))??;
        let truncated = bytes.len() > LIMIT as usize;
        anyhow::ensure!(
            status.success() || truncated,
            "No se pudo consultar Git. Verifica el repositorio"
        );
        bytes.truncate(LIMIT as usize);
        output.push_str(&format!("── {title}\n"));
        if bytes.is_empty() {
            output.push_str("Sin cambios\n");
        }
        for line in String::from_utf8_lossy(&bytes).lines().take(2000) {
            output.push_str(&clean(line));
            output.push('\n');
        }
        if truncated || bytes.iter().filter(|&&b| b == b'\n').count() >= 2000 {
            output.push_str("… Abre Git para ver el resto\n");
        }
    }
    Ok(output)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn git_view_covers_staged_unstaged_and_untracked_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let p = Project {
            root: root.into(),
            kind: crate::project::Kind::Sdd,
            power: None,
        };
        let git = |args: &[&str]| {
            let status = crate::project::local(&mut std::process::Command::new("git"))
                .current_dir(root)
                .args(args)
                .status()
                .unwrap();
            assert!(status.success());
        };
        git(&["init", "-q"]);
        std::fs::write(root.join("file"), "staged content\n")?;
        git(&["add", "file"]);
        std::fs::write(root.join("file"), "worktree change\u{1b}[31m\n")?;
        std::fs::write(root.join("untracked"), "private text\n")?;
        let output = diff(&p)?;
        assert!(output.contains("+staged content"));
        assert!(output.contains("+worktree change"));
        assert!(output.contains("?? untracked"));
        assert!(!output.contains("private text") && !output.contains('\u{1b}'));
        Ok(())
    }
    #[test]
    fn only_blocked_agent_needs_focus() {
        let m = Monitor {
            herdr: json!({"agents":[{"pane_id":"w1:p1","agent_status":"blocked"},{"pane_id":"w1:p2","agent_status":"done"}],"blocked":1}),
            ..Default::default()
        };
        assert_eq!(m.alerts().len(), 1);
        assert!(m.detail(Page::Agents).join(" ").contains("enfocar"));
    }
}
