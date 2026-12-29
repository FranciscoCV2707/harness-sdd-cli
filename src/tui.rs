//! Native dashboard. Every project keeps its own trust flag and background readers.
mod preferences;
mod project_view;
mod render;

use crate::{
    herdr::Target,
    menu::{entries, Action, Entry},
    monitor::{Monitor, Page},
    project::{self, clean, title, Kind, Project},
    snapshot, terminal,
};
use anyhow::{ensure, Result};
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
        KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    },
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use preferences::Settings;
use project_view::{Alert, View};
use ratatui::{
    layout::{Position, Rect},
    DefaultTerminal,
};
use serde_json::Value;
use std::{
    io::{self, IsTerminal, Write},
    process::Command,
    time::{Duration, Instant},
};

#[derive(PartialEq, Eq, Clone, Copy)]
enum Mode {
    Tasks,
    Actions,
    Find,
    Inbox,
    Sessions,
    Help,
}

#[derive(Clone, Copy)]
enum Input {
    Role,
    Goal,
    Shell,
}
impl Input {
    fn args(self, text: &str) -> Result<Request> {
        let parts = text.split_whitespace().collect::<Vec<_>>();
        let args = match (self, parts.as_slice()) {
            (Self::Role, [role, "auto"]) => vec!["roles", "clear", crate::team::id(role)?],
            (Self::Role, [role, client]) => vec![
                "roles",
                "set",
                crate::team::id(role)?,
                crate::team::id(client)?,
            ],
            (Self::Goal, ["borrar"]) => vec!["goal", "--clear"],
            (Self::Goal, [done, tokens])
                if done.parse::<u32>().is_ok() && tokens.parse::<u64>().is_ok() =>
            {
                vec!["goal", "--done", done, "--tokens", tokens]
            }
            (Self::Shell, [name]) => return Ok(Request::Start(crate::team::id(name)?.to_owned())),
            _ => anyhow::bail!("Formato inválido. Sigue el ejemplo."),
        };
        Ok(Request::Cli(owned(&args)))
    }
    fn help(self) -> &'static str {
        match self {
            Self::Role => "Rol y cliente · ej. implement codex o review auto",
            Self::Goal => "Tareas y tokens · ej. 5 200000 o borrar",
            Self::Shell => "Nueva terminal · nombre, ej. pruebas",
        }
    }
}

enum Request {
    Script(Vec<String>),
    Cli(Vec<String>),
    Start(String),
    Attach(String),
    Stop(String),
}
impl Request {
    fn label(&self) -> String {
        match self {
            Self::Script(args) => format!("Proyecto → {}", args.join(" ")),
            Self::Cli(args) => format!("harness {}", args.join(" ")),
            Self::Start(s) => format!("Iniciar terminal {s}"),
            Self::Attach(s) => format!("Conectar terminal {s}"),
            Self::Stop(s) => format!("Cerrar terminal {s} y su trabajo activo"),
        }
    }
}

fn owned(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| s.to_string()).collect()
}

#[derive(Default)]
struct HitAreas {
    sidebar: Rect,
    side_start: usize,
    list: Rect,
    list_start: usize,
    detail: Rect,
    body: Rect,
    wide: bool,
}

struct Desk {
    views: Vec<View>,
    current: usize,
    order: Vec<usize>,
    settings: Settings,
    mode: Mode,
    choice: usize,
    input: Option<Input>,
    search: String,
    confirm: Option<Request>,
    scroll: u16,
    hit: HitAreas,
    dragging: bool,
    notice: String,
}

impl Desk {
    fn new(projects: &[Project], live: bool, target: Target) -> Self {
        let views = projects
            .iter()
            .map(|p| View::new(p, live, target.clone()))
            .collect();
        let mut desk = Self {
            views,
            current: 0,
            order: (0..projects.len()).collect(),
            settings: Settings::read(&projects[0]).unwrap_or_default(),
            mode: Mode::Tasks,
            choice: 0,
            input: None,
            search: String::new(),
            confirm: None,
            scroll: 0,
            hit: HitAreas::default(),
            dragging: false,
            notice: String::new(),
        };
        desk.sort();
        desk
    }
    fn sort(&mut self) {
        if self.settings.alphabetical {
            self.order
                .sort_by_cached_key(|&i| self.views[i].folder.to_lowercase());
        } else {
            self.order.sort_by_key(|&i| self.views[i].priority());
        }
    }
    fn save(&mut self) {
        if let Err(e) = self.settings.save(&self.views[0].project) {
            self.notice = clean(&e.to_string());
        }
    }
    fn current(&self) -> &View {
        &self.views[self.current]
    }
    fn active(&mut self) -> &mut View {
        &mut self.views[self.current]
    }
    fn queue(&self) -> Vec<(usize, &Alert)> {
        self.order
            .iter()
            .flat_map(|&i| self.views[i].alerts.iter().map(move |alert| (i, alert)))
            .collect()
    }
    fn matches(&self) -> Vec<Entry> {
        fn normalize(text: &str) -> String {
            text.to_lowercase()
                .replace('á', "a")
                .replace('é', "e")
                .replace('í', "i")
                .replace('ó', "o")
                .replace('ú', "u")
        }
        let terms = normalize(&self.search);
        self.current()
            .commands
            .iter()
            .copied()
            .filter(|(name, action)| {
                if self.mode != Mode::Find {
                    return true;
                }
                let mut tags = normalize(name);
                tags.push(' ');
                match action {
                    Action::Cli(args) | Action::Script(args) => tags.push_str(&args.join(" ")),
                    Action::Key('v') => tags.push_str("diff"),
                    Action::Key('u') => tags.push_str("stats usage"),
                    Action::Key('G') => tags.push_str("goal"),
                    Action::Key('R') => tags.push_str("handoff"),
                    Action::Key('i') => tags.push_str("inbox"),
                    Action::Key('h') => tags.push_str("agents"),
                    Action::Key('b') => tags.push_str("brief"),
                    Action::Key('a') => tags.push_str("budget"),
                    Action::Key('p') => tags.push_str("route"),
                    _ => {}
                }
                terms.split_whitespace().all(|t| tags.contains(t))
            })
            .collect()
    }
    fn count(&self) -> usize {
        match self.mode {
            Mode::Tasks => self.current().rows.len(),
            Mode::Actions | Mode::Find => self.matches().len(),
            Mode::Inbox => self.views.iter().map(|v| v.alerts.len()).sum(),
            Mode::Sessions => self.current().monitor.sessions.len(),
            Mode::Help => 0,
        }
    }
    fn selection(&self) -> usize {
        if self.mode == Mode::Tasks {
            self.current().index
        } else {
            self.choice
        }
    }
    fn select(&mut self, index: usize) {
        let selected = index.min(self.count().saturating_sub(1));
        if self.mode == Mode::Tasks {
            self.active().index = selected;
        } else {
            self.choice = selected;
        }
        self.scroll = 0;
    }
    fn navigate(&mut self, down: bool) {
        let n = self.count();
        if n == 0 {
            return;
        }
        let i = self.selection();
        self.select(if down { (i + 1) % n } else { (i + n - 1) % n });
    }
    fn switch(&mut self, mode: Mode) {
        self.choice = 0;
        self.scroll = 0;
        self.mode = mode;
        self.input = None;
        self.search.clear();
        self.active().monitor.page = None;
    }
    fn focus(&mut self, index: usize) {
        self.current = index;
        self.switch(Mode::Tasks);
    }
    fn open(&mut self, page: Page) {
        self.switch(if page == Page::Sessions {
            Mode::Sessions
        } else {
            Mode::Tasks
        });
        if !self.current().live
            && matches!(
                page,
                Page::Agents | Page::Accounts | Page::Route | Page::Git | Page::Audit
            )
        {
            self.notice = "Pulsa l para confiar en este proyecto y repite la acción.".into();
            return;
        }
        let v = self.active();
        v.monitor.open(&v.project, page, false);
    }
    fn task(&mut self, op: &str) {
        let view = self.current();
        let id = view.rows.get(view.index).and_then(|row| {
            if view.project.kind == Kind::Roblox {
                row["external_id"].as_str().or_else(|| row["name"].as_str())
            } else {
                row["name"].as_str()
            }
        });
        if let Some(name) = id.filter(|name| crate::team::id(name).is_ok()) {
            self.confirm = Some(Request::Cli(owned(&[op, name])));
        } else {
            self.notice = "Selecciona una tarea con identificador válido".into();
        }
    }
    fn alert(&mut self, dismiss: bool) {
        let Some((i, alert)) = self.queue().get(self.choice).copied() else {
            return;
        };
        let task = alert.task;
        if dismiss {
            let text = alert.text.clone();
            self.views[i].dismiss(text);
            self.sort();
            self.select(self.choice);
        } else {
            let detail = alert.text.clone();
            self.focus(i);
            if let Some(task) = task {
                self.select(task);
            } else if self.current().live {
                self.open(Page::Agents);
            }
            self.notice = detail;
        }
    }
    fn session_name(&self) -> Option<String> {
        self.current()
            .monitor
            .sessions
            .get(self.choice)?
            .get("name")?
            .as_str()
            .map(String::from)
    }
    fn activate(&mut self) {
        match self.mode {
            Mode::Actions | Mode::Find => {
                if let Some((_, action)) = self.matches().get(self.choice).copied() {
                    self.switch(Mode::Tasks);
                    match action {
                        Action::Script(args) => self.confirm = Some(Request::Script(owned(args))),
                        Action::Cli(args) => self.confirm = Some(Request::Cli(owned(args))),
                        Action::Key(ch) => self.shortcut(ch),
                    }
                }
            }
            Mode::Inbox => self.alert(false),
            Mode::Sessions => self.confirm = self.session_name().map(Request::Attach),
            Mode::Help => self.switch(Mode::Tasks),
            Mode::Tasks => self.switch(Mode::Actions),
        }
    }
    fn shortcut(&mut self, ch: char) {
        if let Some(page) = Page::key(ch) {
            self.open(page);
            return;
        }
        match ch {
            ' ' => self.switch(Mode::Tasks),
            'n' => self.focus((self.current + 1) % self.views.len()),
            'j' | 'k' => self.navigate(ch == 'j'),
            'i' => self.switch(Mode::Inbox),
            'x' if self.mode == Mode::Inbox => self.alert(true),
            'x' if self.mode == Mode::Sessions => {
                self.confirm = self.session_name().map(Request::Stop)
            }
            '+' if self.mode == Mode::Sessions => self.input = Some(Input::Shell),
            'G' => self.input = Some(Input::Goal),
            'e' => self.input = Some(Input::Role),
            'b' => self.task("brief"),
            'R' => self.task("handoff"),
            '?' => self.switch(Mode::Help),
            'g' => {
                let v = self.active();
                v.monitor.focus_first(&v.project);
            }
            'l' => {
                self.switch(Mode::Tasks);
                self.active().toggle_live();
            }
            'r' => {
                let now = Instant::now();
                if self.mode == Mode::Inbox {
                    for v in &mut self.views {
                        v.next = now;
                    }
                }
                let v = self.active();
                v.next = now;
                if let Some(page) = v.monitor.page {
                    v.monitor.open(&v.project, page, true);
                }
            }
            'm' | 'o' | 'z' | '[' | ']' => {
                match ch {
                    'm' => self.settings.theme = (self.settings.theme + 1) % 3,
                    'o' => {
                        self.settings.alphabetical = !self.settings.alphabetical;
                        self.sort();
                    }
                    'z' => self.settings.sidebar = !self.settings.sidebar,
                    '[' => self.settings.split = (self.settings.split - 5).max(25),
                    _ => self.settings.split = (self.settings.split + 5).min(70),
                }
                self.save();
            }
            _ => {}
        }
    }
    fn edit(&mut self, key: KeyCode) {
        match key {
            KeyCode::Esc => {
                self.input = None;
                self.search.clear();
                if self.mode == Mode::Find {
                    self.switch(Mode::Tasks);
                }
            }
            KeyCode::Enter => {
                if let Some(form) = self.input {
                    match form.args(&self.search) {
                        Ok(request) => {
                            self.confirm = Some(request);
                            self.input = None;
                            self.search.clear();
                        }
                        Err(e) => self.notice = clean(&e.to_string()),
                    }
                } else {
                    self.activate();
                }
            }
            KeyCode::Up | KeyCode::Down if self.input.is_none() => {
                self.navigate(key == KeyCode::Down)
            }
            KeyCode::Backspace => {
                self.search.pop();
                self.choice = 0;
            }
            KeyCode::Char(ch) if !ch.is_control() && self.search.len() < 100 => {
                self.search.push(ch);
                self.choice = 0;
            }
            _ => {}
        }
    }
    fn key(&mut self, key: KeyEvent) -> bool {
        self.notice.clear();
        if self.input.is_some() || self.mode == Mode::Find {
            self.edit(key.code);
            return true;
        }
        match key.code {
            KeyCode::Char('q') => return false,
            KeyCode::Esc if self.mode == Mode::Tasks && self.current().monitor.page.is_none() => {
                return false
            }
            KeyCode::Esc => self.switch(Mode::Tasks),
            KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.switch(Mode::Find)
            }
            KeyCode::Char(ch) => self.shortcut(self.settings.remap(ch)),
            KeyCode::Up | KeyCode::Down => self.navigate(key.code == KeyCode::Down),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_add(5),
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(5),
            KeyCode::Tab | KeyCode::BackTab => self.switch(if self.mode == Mode::Actions {
                Mode::Tasks
            } else {
                Mode::Actions
            }),
            KeyCode::Enter => self.activate(),
            _ => {}
        }
        true
    }
    fn mouse(&mut self, mouse: MouseEvent) -> bool {
        use MouseEventKind::*;
        if self.input.is_some() || self.confirm.is_some() {
            return false;
        }
        let point = Position::new(mouse.column, mouse.row);
        let h = &self.hit;
        match mouse.kind {
            Down(MouseButton::Left) if h.sidebar.contains(point) => {
                let idx = h.side_start + usize::from(point.y - h.sidebar.y);
                if let Some(&p) = self.order.get(idx) {
                    self.focus(p);
                }
            }
            Down(MouseButton::Left) if h.list.contains(point) => {
                let idx = h.list_start + usize::from(point.y - h.list.y);
                if idx < self.count() {
                    if idx == self.selection() {
                        self.activate();
                    } else {
                        self.select(idx);
                    }
                }
            }
            Down(MouseButton::Left) if h.body.contains(point) => {
                self.dragging = if h.wide {
                    point.x.abs_diff(h.detail.x) <= 1
                } else {
                    point.y.abs_diff(h.detail.y) <= 1
                };
            }
            Drag(MouseButton::Left) if self.dragging => {
                let (offset, total) = if h.wide {
                    (point.x.saturating_sub(h.body.x), h.body.width)
                } else {
                    (point.y.saturating_sub(h.body.y), h.body.height)
                };
                self.settings.split =
                    (100 * u32::from(offset) / u32::from(total.max(1))).clamp(25, 70) as u16;
            }
            Up(_) if self.dragging => {
                self.dragging = false;
                self.save();
            }
            ScrollDown | ScrollUp => {
                let down = mouse.kind == ScrollDown;
                if h.detail.contains(point) {
                    self.scroll = if down {
                        self.scroll.saturating_add(3)
                    } else {
                        self.scroll.saturating_sub(3)
                    };
                } else if h.sidebar.contains(point) {
                    let index = self.order.iter().position(|i| *i == self.current).unwrap();
                    let n = self.order.len();
                    self.focus(
                        self.order[if down {
                            (index + 1) % n
                        } else {
                            (index + n - 1) % n
                        }],
                    );
                } else {
                    self.navigate(down);
                }
            }
            _ => return false,
        }
        true
    }
}

fn invoke(p: &Project, term: &mut DefaultTerminal, req: Request) -> Result<String> {
    match &req {
        Request::Start(name) => {
            terminal::start(p, name)?;
            return Ok(format!("{name} activa · Enter para conectar"));
        }
        Request::Stop(name) => {
            terminal::stop(p, name)?;
            return Ok(format!("{name} cerrada"));
        }
        _ => {}
    }
    disable_raw_mode()?;
    crossterm::execute!(
        io::stdout(),
        event::DisableBracketedPaste,
        DisableMouseCapture,
        LeaveAlternateScreen,
        crossterm::cursor::Show
    )?;
    let result = (|| -> Result<String> {
        let status = match req {
            Request::Attach(name) => {
                terminal::attach(p, &name)?;
                return Ok("De vuelta en el panel".into());
            }
            Request::Script(args) => p.run(&args.iter().map(String::as_str).collect::<Vec<_>>()),
            Request::Cli(args) => {
                let mut command = Command::new(std::env::current_exe()?);
                project::local(&mut command).arg("-C").arg(&p.root);
                if !matches!(args[0].as_str(), "open" | "new") {
                    command.args(["--kind", p.kind.label()]);
                    if let Some(power) = p.power {
                        use clap::ValueEnum;
                        command
                            .arg("--power")
                            .arg(power.to_possible_value().unwrap().get_name());
                    }
                }
                project::execute(command.args(args))
            }
            _ => unreachable!(),
        };
        let message = match status {
            Ok(code) => format!("Salida del harness · {code}"),
            Err(e) => clean(&format!("{e:#}")),
        };
        print!("\n{message}\nPulsa Intro para volver ");
        io::stdout().flush()?;
        io::stdin().read_line(&mut String::new())?;
        Ok(message)
    })();
    enable_raw_mode()?;
    crossterm::execute!(
        io::stdout(),
        EnterAlternateScreen,
        EnableMouseCapture,
        event::EnableBracketedPaste
    )?;
    term.clear()?;
    result
}

fn session(term: &mut DefaultTerminal, mut desk: Desk, interval: Duration) -> Result<()> {
    let mut dirty = true;
    let mut cursor = 0;
    loop {
        let now = Instant::now();
        let mut busy = desk.views.iter().filter(|v| v.waiting()).count();
        let mut wait = Duration::from_secs(3);
        let mut changed = false;
        // Rotate the first available slot so slow projects cannot starve other views.
        let first = cursor;
        let count = desk.views.len();
        for offset in 0..count {
            let i = (first + offset) % count;
            let v = &mut desk.views[i];
            let was_waiting = v.waiting();
            changed |= v.tick(now, interval, busy < 2, desk.current == i);
            if !was_waiting && v.waiting() {
                cursor = (i + 1) % count;
                busy += 1;
            }
            wait = wait.min(v.wake(now));
        }
        if changed {
            desk.sort();
            desk.choice = desk.choice.min(desk.count().saturating_sub(1));
            dirty = true;
        }
        if dirty {
            term.draw(|frame| desk.draw(frame))?;
            dirty = false;
        }
        if !event::poll(wait)? {
            continue;
        }
        match event::read()? {
            Event::Resize(_, _) => {
                desk.confirm = None;
                desk.dragging = false;
                dirty = true;
            }
            Event::Mouse(mouse) => {
                dirty = desk.mouse(mouse);
            }
            Event::Key(k) if k.kind == KeyEventKind::Press => {
                if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
                    break;
                }
                dirty = true;
                let (width, height) = crossterm::terminal::size()?;
                if width < 54 || height < 13 {
                    desk.confirm = None;
                    if matches!(k.code, KeyCode::Char('q') | KeyCode::Esc) {
                        break;
                    }
                    continue;
                }
                if let Some(req) = desk.confirm.take() {
                    if k.code == KeyCode::Char('s') && k.modifiers.is_empty() {
                        let launch = if let Request::Start(name) = &req {
                            Some(name.clone())
                        } else {
                            None
                        };
                        desk.notice = invoke(&desk.current().project, term, req)
                            .unwrap_or_else(|e| clean(&format!("{e:#}")));
                        let v = desk.active();
                        v.next = Instant::now();
                        if let Some(page) = v.monitor.page {
                            v.monitor.open(&v.project, page, true);
                        }
                        if let Some(name) = launch {
                            desk.choice = desk
                                .current()
                                .monitor
                                .sessions
                                .iter()
                                .filter(|s| s["name"].as_str().is_some_and(|s| s < name.as_str()))
                                .count();
                        }
                    }
                    continue;
                }
                if !desk.key(k) {
                    break;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn run(projects: &[Project], live: bool, interval: u64, target: Target) -> Result<i32> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "La TUI requiere una terminal"
    );
    ensure!(!projects.is_empty(), "Selecciona un proyecto");
    let desk = Desk::new(projects, live, target);
    let mut term = ratatui::init();
    let result = crossterm::execute!(
        io::stdout(),
        EnableMouseCapture,
        event::EnableBracketedPaste
    )
    .map_err(anyhow::Error::from)
    .and_then(|_| session(&mut term, desk, Duration::from_secs(interval)));
    let _ = crossterm::execute!(
        io::stdout(),
        event::DisableBracketedPaste,
        DisableMouseCapture
    );
    ratatui::restore();
    result?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};
    use std::fs;

    fn example(dir: &std::path::Path, kind: Kind, board: &str) -> Result<Project> {
        fs::create_dir_all(dir)?;
        fs::write(dir.join("feature_list.json"), board)?;
        Ok(Project {
            root: dir.into(),
            kind,
            power: None,
        })
    }

    #[test]
    fn narrow_wide_navigation_and_alert_focus() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let first = example(&temp.path().join("app"), Kind::Sdd, "[]")?;
        let second = example(
            &temp.path().join("game"),
            Kind::Roblox,
            r#"[{"name":"uno","status":"done"},{"name":"dos","status":"blocked","external_id":"L-2"}]"#,
        )?;
        let mut desk = Desk::new(&[first, second], false, Target::default());
        assert_eq!(desk.order, [1, 0]);
        desk.navigate(true);
        for (width, height) in [(20, 5), (54, 13), (98, 24), (182, 45)] {
            let mut term = Terminal::new(TestBackend::new(width, height))?;
            for mode in [
                Mode::Help,
                Mode::Sessions,
                Mode::Find,
                Mode::Tasks,
                Mode::Inbox,
            ] {
                desk.switch(mode);
                term.draw(|frame| desk.draw(frame))?;
            }
        }
        desk.activate();
        assert_eq!(desk.current, 1);
        assert_eq!(desk.selection(), 1);
        desk.shortcut('b');
        assert_eq!(desk.confirm.take().unwrap().label(), "harness brief L-2");
        desk.navigate(true);
        assert_eq!(desk.selection(), 0);
        desk.navigate(false);
        assert_eq!(desk.selection(), 1);
        desk.shortcut('l');
        desk.shortcut('n');
        assert!(!desk.current().live);
        desk.shortcut('v');
        assert!(desk.current().monitor.page.is_none());
        assert!(!desk.current().monitor.busy());
        Ok(())
    }

    #[test]
    fn forms_use_typed_arguments() {
        assert_eq!(
            Input::Goal.args("12 40000").unwrap().label(),
            "harness goal --done 12 --tokens 40000"
        );
        assert_eq!(
            Input::Role.args("review auto").unwrap().label(),
            "harness roles clear review"
        );
        assert!(Input::Role.args("review --help").is_err());
        assert!(Input::Shell.args("../tmp").is_err());
    }

    #[test]
    fn mouse_split_and_menu_notices() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let p = example(temp.path(), Kind::Roblox, "[]")?;
        let mut desk = Desk::new(&[p], false, Target::default());
        let mut term = Terminal::new(TestBackend::new(120, 24))?;
        term.draw(|frame| desk.draw(frame))?;
        let ev = |kind, column| MouseEvent {
            kind,
            column,
            row: 6,
            modifiers: KeyModifiers::NONE,
        };
        desk.mouse(ev(
            MouseEventKind::Down(MouseButton::Left),
            desk.hit.detail.x,
        ));
        desk.mouse(ev(MouseEventKind::Drag(MouseButton::Left), 72));
        assert_eq!(desk.settings.split, 60);
        desk.switch(Mode::Find);
        desk.search = "roles".into();
        desk.activate();
        assert!(matches!(desk.confirm, Some(Request::Cli(_))));
        assert!(!desk.mouse(ev(MouseEventKind::Down(MouseButton::Left), 0)));
        Ok(())
    }
}
