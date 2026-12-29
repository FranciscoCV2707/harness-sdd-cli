//! Background readers for the TUI. A project switch drops the previous receivers.
use crate::{
    factory, herdr, overview,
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
    Inbox,
    Agents,
    Route,
    Audit,
    Pace,
    Usage,
    Accounts,
    History,
}

impl Page {
    pub fn key(ch: char) -> Option<Self> {
        Some(match ch {
            'i' => Self::Inbox,
            'h' => Self::Agents,
            'p' => Self::Route,
            'f' => Self::Audit,
            'd' => Self::Pace,
            'u' => Self::Usage,
            'a' => Self::Accounts,
            'y' => Self::History,
            _ => return None,
        })
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Inbox => " Intervenciones ",
            Self::Agents => " Herdr ",
            Self::Route => " Reparto propuesto ",
            Self::Audit => " OpenFactory · auditoría ",
            Self::Pace => " OpenFactory · entregas ",
            Self::Usage => " OpenFactory · consumo local ",
            Self::Accounts => " OpenFactory · cuentas ",
            Self::History => " Historial local ",
        }
    }
    fn report(self) -> bool {
        matches!(
            self,
            Self::Audit | Self::Pace | Self::Usage | Self::Accounts | Self::History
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
            && self
                .cache
                .get(&page)
                .is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(300))
        {
            return;
        }
        let p = p.clone();
        self.report = Some((
            page,
            worker(move || match page {
                Page::History => crate::journal::summary(&p),
                Page::Audit => factory::audit(&p),
                Page::Pace => factory::pace(&p),
                Page::Usage => factory::usage(&p, 7),
                Page::Accounts => factory::accounts(&p),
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
    pub fn poll(&mut self, p: &Project) -> bool {
        let mut dirty = false;
        if cfg!(unix) && self.events.is_none() && self.target.session.is_some() {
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
                Ok(v) => factory::lines(&v),
                Err(e) => vec![clean(&format!("{e:#}"))],
            };
            self.cache.insert(page, (Instant::now(), lines));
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
    pub fn count(&self) -> usize {
        overview::inbox(&self.native, &self.herdr).len()
    }
    pub fn detail(&self, page: Page) -> Vec<String> {
        let mut lines = Vec::new();
        if matches!(page, Page::Agents | Page::Inbox) {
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
            } else {
                lines.push(
                    "Para ver Herdr indica --session NOMBRE o --machine y --remote-root.".into(),
                );
            }
        }
        match page {
            Page::Inbox => {
                if self.native.is_null() {
                    lines.push("Sin lectura nativa. Revisa el panel de tareas.".into());
                }
                let queue = overview::inbox(&self.native, &self.herdr);
                if queue.is_empty() && !self.native.is_null() {
                    lines.push("Sin avisos en los datos disponibles".into())
                }
                lines.extend(queue);
            }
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
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_blocked_agent_needs_focus() {
        let m = Monitor {
            herdr: json!({"agents":[{"pane_id":"w1:p1","agent_status":"blocked"},{"pane_id":"w1:p2","agent_status":"done"}],"blocked":1}),
            ..Default::default()
        };
        assert_eq!(m.count(), 1);
        assert!(m.detail(Page::Agents).join(" ").contains("enfocar"));
    }
}
