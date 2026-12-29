use super::*;
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::SystemTime;

const QUIET: Duration = Duration::from_secs(15 * 60);
const PROBE: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Alert {
    pub text: String,
    pub task: Option<usize>,
}

pub(super) struct View {
    pub project: Project,
    pub folder: String,
    pub monitor: Monitor,
    pub rows: Vec<Value>,
    pub index: usize,
    pub info: Vec<String>,
    pub live: bool,
    pub board_error: Option<String>,
    pub alerts: Vec<Alert>,
    pub dismissed: HashSet<String>,
    pub commands: Vec<Entry>,
    pub done: usize,
    pub active: usize,
    pub next: Instant,
    next_probe: Instant,
    probed: Instant,
    metadata: Option<(SystemTime, u64)>,
    last_change: Instant,
    finished: Option<Instant>,
    quiet: Duration,
    pending: Option<Receiver<Result<Value>>>,
    discard_snapshot: bool,
    failed: Option<String>,
}

impl View {
    pub fn new(p: &Project, live: bool, target: Target) -> Self {
        let now = Instant::now();
        let mut monitor = Monitor::default();
        monitor.target = target;
        let mut v = Self {
            project: p.clone(),
            folder: clean(&p.root.file_name().unwrap_or_default().to_string_lossy()),
            rows: vec![],
            monitor,
            index: 0,
            info: vec![],
            live,
            commands: entries(p.kind),
            alerts: vec![],
            board_error: None,
            failed: None,
            pending: None,
            discard_snapshot: false,
            done: 0,
            active: 0,
            next: now,
            next_probe: now,
            probed: now,
            metadata: None,
            last_change: now,
            finished: None,
            quiet: Duration::ZERO,
            dismissed: HashSet::new(),
        };
        v.board(now, true);
        v.refresh_alerts();
        v
    }
    pub fn priority(&self) -> (u8, std::cmp::Reverse<Instant>) {
        let rank = if self
            .alerts
            .iter()
            .any(|a| !a.text.starts_with("Sin cambios en el tablero"))
        {
            0
        } else if self.quiet >= QUIET {
            1
        } else if self.active != 0 {
            2
        } else if self.finished.is_some() {
            3
        } else {
            4
        };
        (rank, std::cmp::Reverse(self.last_change))
    }
    pub fn badge(&self) -> String {
        match self.priority().0 {
            0 => format!("!{}", self.alerts.len()),
            1 => "~".into(),
            2 => format!("▶{}", self.active),
            3 => "✓".into(),
            _ => "·".into(),
        }
    }
    fn board(&mut self, now: Instant, force: bool) -> bool {
        let previous = self.probed;
        self.probed = now;
        self.next_probe = now + PROBE;
        let elapsed = now.saturating_duration_since(previous);
        let mut dirty = false;
        if self
            .finished
            .is_some_and(|t| now.saturating_duration_since(t) >= QUIET)
        {
            self.finished = None;
            dirty = true;
        }
        // Count only observed time. Sleep or a foreground action does not imply inactivity.
        if self.active > 0 && elapsed <= PROBE * 2 {
            let quiet = self.quiet >= QUIET;
            self.quiet += elapsed;
            dirty |= quiet != (self.quiet >= QUIET);
        }
        let signature = std::fs::symlink_metadata(self.project.root.join("feature_list.json"))
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        if !force && signature == self.metadata {
            return dirty;
        }
        self.metadata = signature;
        match self.project.board() {
            Ok(rows) => {
                dirty |= self.board_error.take().is_some();
                if rows == self.rows {
                    return dirty;
                }
                let done = rows.iter().filter(|r| r["status"] == "done").count();
                if !self.rows.is_empty() && done > self.done {
                    self.finished = Some(now);
                }
                self.done = done;
                self.active = rows.iter().filter(|r| r["status"] == "in_progress").count();
                self.index = self
                    .rows
                    .get(self.index)
                    .and_then(|old| rows.iter().position(|r| r["name"] == old["name"]))
                    .unwrap_or_else(|| self.index.min(rows.len().saturating_sub(1)));
                self.rows = rows;
            }
            Err(e) => {
                let message = clean(&e.to_string());
                if self.board_error.as_ref() == Some(&message) {
                    return dirty;
                }
                self.rows.clear();
                self.done = 0;
                self.active = 0;
                self.index = 0;
                self.board_error = Some(message);
            }
        }
        self.quiet = Duration::ZERO;
        self.last_change = now;
        true
    }
    fn refresh_alerts(&mut self) {
        let mut all = vec![];
        let mut seen = HashSet::new();
        for (i, row) in self.rows.iter().enumerate() {
            let status = row["status"].as_str().unwrap_or_default();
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
                let text = format!("Tarea · {} · {status}", title(row));
                if seen.insert(text.clone()) {
                    all.push(Alert {
                        text,
                        task: Some(i),
                    });
                }
            }
        }
        for text in self
            .monitor
            .alerts()
            .into_iter()
            .chain(self.board_error.clone())
            .chain(self.failed.clone())
        {
            if !seen.insert(text.clone()) {
                continue;
            }
            let task = text
                .strip_prefix("Tarea · ")
                .and_then(|msg| msg.rsplit_once(" · "))
                .and_then(|(name, _)| {
                    self.rows
                        .iter()
                        .position(|r| r["name"] == name || r["external_id"] == name)
                });
            if task.is_some() && all.iter().any(|a| a.task == task) {
                continue;
            }
            all.push(Alert { text, task });
        }
        if self.quiet >= QUIET {
            let text = "Sin cambios en el tablero durante 15 min de actividad observada".to_owned();
            seen.insert(text.clone());
            all.push(Alert {
                text,
                task: self.rows.iter().position(|r| r["status"] == "in_progress"),
            });
        }
        self.dismissed.retain(|a| seen.contains(a));
        all.retain(|a| !self.dismissed.contains(&a.text));
        self.alerts = all;
    }
    pub fn dismiss(&mut self, text: String) {
        self.dismissed.insert(text);
        self.refresh_alerts();
    }
    pub fn toggle_live(&mut self) {
        self.live = !self.live;
        let target = self.monitor.target.clone();
        self.monitor = Monitor::default();
        self.monitor.target = target;
        self.discard_snapshot = self.pending.is_some();
        self.info.clear();
        self.failed = None;
        self.refresh_alerts();
        self.next = Instant::now();
    }
    pub fn waiting(&self) -> bool {
        self.pending.is_some()
    }
    pub fn wake(&self, now: Instant) -> Duration {
        let until = self
            .next_probe
            .min(self.next)
            .saturating_duration_since(now);
        if self.waiting() || self.monitor.busy() || until.is_zero() {
            Duration::from_millis(100)
        } else if self.monitor.watching() {
            until.min(Duration::from_millis(750))
        } else {
            until
        }
    }
    pub fn tick(&mut self, now: Instant, interval: Duration, free: bool, visible: bool) -> bool {
        let mut dirty = false;
        if self.live || self.monitor.busy() {
            dirty |= self.monitor.poll(&self.project, self.live);
        }
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(value) => Some(value),
                Err(TryRecvError::Disconnected) => {
                    Some(Err(anyhow::anyhow!("Lectura interrumpida")))
                }
                Err(TryRecvError::Empty) => None,
            };
            if result.is_some() && self.discard_snapshot {
                self.pending = None;
                self.discard_snapshot = false;
            } else if let Some(value) = result {
                self.pending = None;
                let (data, error) = match value {
                    Ok(v) => (v, None),
                    Err(e) => (Value::Null, Some(clean(&e.to_string()))),
                };
                self.info = if let Some(e) = &error {
                    vec![e.clone()]
                } else {
                    snapshot::lines(&data, self.project.kind)
                };
                self.failed = error;
                self.monitor.native(&self.project, data);
                dirty = true;
            }
        }
        let due = now >= self.next && (!self.live || (free && !self.waiting()));
        if now >= self.next_probe || due {
            dirty |= self.board(now, due);
        }
        if due {
            self.next = now + interval;
            if self.live {
                self.monitor.every_interval();
                let (tx, rx) = mpsc::channel();
                let project = self.project.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(snapshot::fetch(&project));
                });
                self.pending = Some(rx);
                if self.info.is_empty() {
                    self.info.push("Consultando…".into());
                    dirty = true;
                }
            }
            if visible {
                if let Some(page) = self
                    .monitor
                    .page
                    .filter(|p| matches!(p, Page::Sessions | Page::Git))
                {
                    self.monitor.open(&self.project, page, true);
                }
            }
        }
        if dirty {
            self.refresh_alerts();
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn incident_lifetime_and_sleep() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = Project {
            root: tmp.path().into(),
            kind: Kind::Sdd,
            power: None,
        };
        let board = p.root.join("feature_list.json");
        std::fs::write(&board, r#"[{"name":"Uno","status":"blocked"}]"#)?;
        let mut v = View::new(&p, false, Target::default());
        v.monitor
            .native(&p, json!({"tasks":[{"task":"Uno","status":"blocked"}]}));
        v.refresh_alerts();
        assert_eq!(v.alerts.len(), 1);
        v.dismiss(v.alerts[0].text.clone());
        assert!(v.alerts.is_empty());
        v.monitor.native(&p, Value::Null);
        std::fs::write(&board, r#"[{"name":"Uno","status":"in_progress"}]"#)?;
        let now = Instant::now();
        v.board(now, true);
        v.refresh_alerts();
        assert!(v.dismissed.is_empty());
        v.board(now + QUIET * 2, false);
        assert_eq!(v.quiet, Duration::ZERO);
        for i in 1..=300 {
            v.board(now + QUIET * 2 + PROBE * i, false);
        }
        v.refresh_alerts();
        assert_eq!(v.alerts.len(), 1);
        assert!(v.alerts[0].text.contains("15 min"));
        Ok(())
    }
}
