//! Native dashboard. Every project keeps its own trust flag and background readers.
mod guide;
mod preferences;
mod project_view;
mod render;

use crate::{
    herdr::Target,
    menu::{entries, Action, Entry, CATEGORIES},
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

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Mode {
    Tasks,
    Categories,
    Actions,
    Find,
    Inbox,
    Sessions,
    Help,
}

/// Breadcrumbs retain the selected action and filter, never trust or a pending command.
struct Location {
    mode: Mode,
    choice: usize,
    category: usize,
    search: String,
    page: Option<Page>,
    scroll: u16,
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
    Live(Option<Page>),
    Script(Vec<String>),
    Cli(Vec<String>),
    Start(String),
    Attach(String),
    Stop(String),
}
impl Request {
    fn label(&self) -> String {
        match self {
            Self::Live(Some(page)) => format!("Leer datos en vivo · {}", page.title().trim()),
            Self::Live(None) => "Leer datos en vivo".into(),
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
    tabs: Vec<(Rect, Mode)>,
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
    category: usize,
    previous: Vec<Location>,
    input: Option<Input>,
    search: String,
    confirm: Option<Request>,
    scroll: u16,
    limit: u16,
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
            category: 0,
            previous: vec![],
            input: None,
            search: String::new(),
            confirm: None,
            scroll: 0,
            limit: 0,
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
        let category = CATEGORIES[self.category];
        let mut matches: Vec<_> = self
            .current()
            .commands
            .iter()
            .copied()
            .filter(|entry| {
                if self.mode == Mode::Find {
                    entry.matches(&self.search)
                } else {
                    entry.category == category
                }
            })
            .collect();
        if self.mode == Mode::Find && !self.search.trim().is_empty() {
            // Prefer action names, preserving catalogue order among ties.
            matches.sort_by_cached_key(|entry| !entry.name_matches(&self.search));
        }
        matches
    }
    fn selected_entry(&self) -> Option<Entry> {
        match self.mode {
            Mode::Actions | Mode::Find => self.matches().get(self.choice).copied(),
            _ => None,
        }
    }
    fn request_entry(&self, req: &Request) -> Option<Entry> {
        let key = match req {
            Request::Live(_) => 'l',
            Request::Cli(args) => match args[0].as_str() {
                "start" | "auto" => {
                    return self
                        .current()
                        .commands
                        .iter()
                        .copied()
                        .find(|e| matches!(e.action, Action::Cli([a]) if *a == args[0]))
                }
                "brief" => 'b',
                "handoff" => 'R',
                "roles" if args.get(1).is_some_and(|s| s != "list") => 'e',
                "goal" => 'G',
                _ => return self.selected_entry(),
            },
            Request::Script(_) => return self.selected_entry(),
            Request::Start(_) | Request::Attach(_) | Request::Stop(_) => return None,
        };
        self.key_entry(key)
    }
    fn key_entry(&self, ch: char) -> Option<Entry> {
        self.current()
            .commands
            .iter()
            .copied()
            .find(|e| matches!(e.action, Action::Key(key) if key==ch))
    }
    fn count(&self) -> usize {
        match self.mode {
            Mode::Tasks => self.current().rows.len(),
            Mode::Categories => CATEGORIES.len(),
            Mode::Actions | Mode::Find => self.matches().len(),
            Mode::Inbox => self.views.iter().map(|v| v.alerts.len()).sum(),
            Mode::Sessions => self.current().monitor.sessions.len(),
            Mode::Help => guide::TOPICS.len(),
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
        self.previous.clear();
        self.reset(mode);
    }
    fn descend(&mut self, mode: Mode) {
        if self.previous.len() >= 10 {
            self.previous.remove(0);
        }
        self.previous.push(Location {
            mode: self.mode,
            choice: self.choice,
            category: self.category,
            search: std::mem::take(&mut self.search),
            page: self.current().monitor.page,
            scroll: self.scroll,
        });
        self.reset(mode);
    }
    fn reset(&mut self, mode: Mode) {
        self.choice = 0;
        self.scroll = 0;
        self.mode = mode;
        self.input = None;
        self.search.clear();
        self.active().monitor.page = None;
    }
    fn back(&mut self) {
        if let Some(last) = self.previous.pop() {
            self.reset(last.mode);
            self.search = last.search;
            self.category = last.category;
            self.active().monitor.page = last.page;
            self.choice = last.choice.min(self.count().saturating_sub(1));
            self.scroll = last.scroll;
        } else {
            self.switch(Mode::Tasks);
        }
    }
    fn focus(&mut self, index: usize) {
        self.current = index;
        self.switch(Mode::Tasks);
    }
    fn open(&mut self, page: Page) {
        if !self.current().live
            && matches!(
                page,
                Page::Agents | Page::Accounts | Page::Route | Page::Git | Page::Audit
            )
        {
            self.scroll = 0;
            self.confirm = Some(Request::Live(Some(page)));
            return;
        }
        self.descend(if page == Page::Sessions {
            Mode::Sessions
        } else {
            Mode::Tasks
        });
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
            self.scroll = 0;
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
            Mode::Categories => {
                self.category = self.choice;
                self.descend(Mode::Actions);
            }
            Mode::Actions | Mode::Find => {
                if let Some(entry) = self.selected_entry() {
                    self.scroll = 0;
                    match entry.action {
                        Action::Script(args) => self.confirm = Some(Request::Script(owned(args))),
                        Action::Cli(args) => self.confirm = Some(Request::Cli(owned(args))),
                        Action::Key(ch) => self.shortcut(ch),
                    }
                }
            }
            Mode::Inbox => self.alert(false),
            Mode::Sessions => {
                self.scroll = 0;
                self.confirm = self.session_name().map(Request::Attach);
            }
            Mode::Help => self.descend(Mode::Categories),
            Mode::Tasks => self.descend(Mode::Categories),
        }
    }
    fn form(&mut self, input: Input) {
        if self.mode == Mode::Find {
            self.descend(Mode::Tasks);
        }
        self.input = Some(input);
        self.scroll = 0;
        self.search.clear();
    }
    fn toggle_live(&mut self) {
        self.switch(Mode::Tasks);
        self.active().toggle_live();
        self.notice = if self.current().live {
            "Lecturas activas. Pulsa l para detenerlas."
        } else {
            "Modo local. Lecturas en vivo detenidas."
        }
        .into();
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
            'i' => self.descend(Mode::Inbox),
            'x' if self.mode == Mode::Inbox => self.alert(true),
            'x' if self.mode == Mode::Sessions => {
                self.scroll = 0;
                self.confirm = self.session_name().map(Request::Stop);
            }
            '+' if self.mode == Mode::Sessions => self.form(Input::Shell),
            'G' => self.form(Input::Goal),
            'e' => self.form(Input::Role),
            'A' => {
                self.scroll = 0;
                self.confirm = Some(Request::Cli(owned(&["auto"])));
            }
            'P' => {
                self.scroll = 0;
                self.confirm = Some(Request::Cli(owned(&["start"])));
            }
            'b' => self.task("brief"),
            'R' => self.task("handoff"),
            '?' => self.descend(Mode::Help),
            'g' => {
                let v = self.active();
                v.monitor.focus_first(&v.project);
            }
            'l' if self.current().live => self.toggle_live(),
            'l' => {
                self.scroll = 0;
                self.confirm = Some(Request::Live(None));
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
                if self.mode == Mode::Find {
                    self.back();
                }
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
                    self.back();
                }
            }
            KeyCode::Enter => {
                if let Some(form) = self.input {
                    match form.args(&self.search) {
                        Ok(request) => {
                            self.scroll = 0;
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
                if self.input.is_none() {
                    self.choice = 0;
                }
                self.scroll = 0;
            }
            KeyCode::Char(ch) if !ch.is_control() && self.search.len() < 100 => {
                self.search.push(ch);
                if self.input.is_none() {
                    self.choice = 0;
                }
                self.scroll = 0;
            }
            _ => {}
        }
    }
    fn key(&mut self, key: KeyEvent) -> bool {
        self.notice.clear();
        if matches!(key.code, KeyCode::PageDown | KeyCode::PageUp) {
            self.page_scroll(key.code == KeyCode::PageDown);
            return true;
        }
        if self.input.is_some() || self.mode == Mode::Find {
            self.edit(key.code);
            return true;
        }
        match key.code {
            KeyCode::Char('q') => return false,
            KeyCode::Esc
                if self.mode == Mode::Tasks
                    && self.current().monitor.page.is_none()
                    && self.previous.is_empty() =>
            {
                return false
            }
            KeyCode::Esc | KeyCode::Left | KeyCode::Backspace => self.back(),
            KeyCode::Right if self.mode == Mode::Categories => self.activate(),
            KeyCode::F(1) => self.descend(Mode::Help),
            KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.descend(Mode::Find)
            }
            KeyCode::Char(ch) => self.shortcut(self.settings.remap(ch)),
            KeyCode::Up | KeyCode::Down => self.navigate(key.code == KeyCode::Down),
            KeyCode::Home => self.select(0),
            KeyCode::End => self.select(self.count().saturating_sub(1)),
            KeyCode::Tab | KeyCode::BackTab => {
                if matches!(self.mode, Mode::Actions | Mode::Categories) {
                    self.switch(Mode::Tasks);
                } else {
                    self.descend(Mode::Categories);
                }
            }
            KeyCode::Enter => self.activate(),
            _ => {}
        }
        true
    }
    fn page_scroll(&mut self, down: bool) {
        let by = self.hit.detail.height.saturating_sub(3).max(1);
        if down {
            self.scroll = self.scroll.saturating_add(by).min(self.limit);
        } else {
            self.scroll = self.scroll.saturating_sub(by);
        }
    }
    fn mouse(&mut self, mouse: MouseEvent) -> bool {
        use MouseEventKind::*;
        if self.input.is_some() || self.confirm.is_some() {
            if matches!(mouse.kind, ScrollUp | ScrollDown) {
                self.page_scroll(mouse.kind == ScrollDown);
                return true;
            }
            return false;
        }
        let point = Position::new(mouse.column, mouse.row);
        if mouse.kind == Down(MouseButton::Left) {
            if let Some((_, mode)) = self.hit.tabs.iter().find(|(area, _)| area.contains(point)) {
                self.notice.clear();
                match *mode {
                    Mode::Sessions => self.open(Page::Sessions),
                    Mode::Find if self.mode != Mode::Find => self.descend(Mode::Find),
                    Mode::Find => (),
                    mode => self.switch(mode),
                }
                return true;
            }
        }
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
                if self.mode == Mode::Tasks && idx == 0 && self.current().rows.is_empty() {
                    self.descend(Mode::Categories);
                } else if idx < self.count() {
                    if idx == self.selection() || self.mode == Mode::Categories {
                        self.select(idx);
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

fn invoke(
    p: &Project,
    term: &mut DefaultTerminal,
    req: Request,
    next: Option<&str>,
) -> Result<String> {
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
                if matches!(args[0].as_str(), "auto" | "start") {
                    if let Some(key) = std::env::var_os("HARNESS_GO_USAGE_KEY") {
                        command.env("HARNESS_GO_USAGE_KEY", key);
                    }
                }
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
            Ok(0) => next.map_or_else(
                || "Acción completada.".to_owned(),
                |tip| format!("Listo. {tip}"),
            ),
            Ok(code) => {
                format!("El comando terminó con código {code}. Revisa el mensaje anterior.")
            }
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
                if desk.confirm.is_some() && matches!(k.code, KeyCode::PageUp | KeyCode::PageDown) {
                    desk.page_scroll(k.code == KeyCode::PageDown);
                    continue;
                }
                if let Some(req) = desk.confirm.take() {
                    desk.scroll = 0;
                    if k.code == KeyCode::Char('s') && k.modifiers.is_empty() {
                        if let Request::Live(page) = req {
                            if let Some(page) = page {
                                desk.active().toggle_live();
                                desk.open(page);
                                desk.notice =
                                    "Datos en vivo activos. Pulsa l para detener las consultas."
                                        .into();
                            } else {
                                desk.toggle_live();
                            }
                            continue;
                        }
                        let after = desk.request_entry(&req).map(|e| e.next);
                        let launch = if let Request::Start(name) = &req {
                            Some(name.clone())
                        } else {
                            None
                        };
                        desk.notice = invoke(&desk.current().project, term, req, after)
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
                    } else {
                        desk.notice = "Acción cancelada.".into();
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
                Mode::Categories,
                Mode::Actions,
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
        assert!(matches!(desk.confirm.take(), Some(Request::Live(None))));
        assert!(!desk.current().live);
        desk.toggle_live();
        assert!(desk.current().live);
        desk.shortcut('n');
        assert!(!desk.current().live);
        desk.shortcut('v');
        assert!(matches!(
            desk.confirm.take(),
            Some(Request::Live(Some(Page::Git)))
        ));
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

    fn screen(desk: &mut Desk, width: u16, height: u16) -> Result<String> {
        let mut term = Terminal::new(TestBackend::new(width, height))?;
        term.draw(|frame| desk.draw(frame))?;
        Ok(term
            .backend()
            .buffer()
            .content
            .chunks(usize::from(width))
            .map(|row| row.iter().map(|cell| cell.symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n"))
    }

    #[test]
    fn categories_search_and_help_preserve_context() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let p = example(temp.path(), Kind::Sdd, "[]")?;
        let mut desk = Desk::new(&[p], false, Target::default());
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let home = screen(&mut desk, 80, 24)?;
        assert!(home.contains("Pulsa P"));
        desk.shortcut('P');
        assert_eq!(desk.confirm.take().unwrap().label(), "harness start");
        desk.key(key(KeyCode::Tab));
        assert_eq!(desk.mode, Mode::Categories);
        let categories = screen(&mut desk, 80, 24)?;
        for category in CATEGORIES {
            assert!(categories.contains(category.name()));
        }
        desk.key(key(KeyCode::Enter));
        desk.key(key(KeyCode::Down));
        let detail = screen(&mut desk, 80, 24)?;
        assert!(detail.contains("harness deps"));
        assert!(desk.confirm.is_none());
        desk.key(key(KeyCode::F(1)));
        assert_eq!(desk.mode, Mode::Help);
        assert!(screen(&mut desk, 80, 24)?.contains("Pulsa P"));
        desk.key(key(KeyCode::Esc));
        assert_eq!(desk.choice, 1);
        assert_eq!(desk.mode, Mode::Actions);
        desk.key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        for ch in "requisitos".chars() {
            desk.key(key(KeyCode::Char(ch)));
        }
        assert_eq!(
            desk.selected_entry().unwrap().action,
            Action::Cli(&["deps"])
        );
        desk.key(key(KeyCode::Enter));
        let confirm = screen(&mut desk, 80, 24)?;
        assert!(confirm.contains("confirmar"));
        assert_eq!(desk.confirm.take().unwrap().label(), "harness deps");
        desk.key(key(KeyCode::Esc));
        assert_eq!((desk.mode, desk.choice), (Mode::Actions, 1));
        desk.key(key(KeyCode::Left));
        assert_eq!(desk.mode, Mode::Categories);
        desk.key(key(KeyCode::Esc));
        assert_eq!(desk.mode, Mode::Tasks);
        assert!(desk.previous.is_empty());
        Ok(())
    }

    #[test]
    fn all_actions_show_context_for_both_harnesses() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        for kind in [Kind::Sdd, Kind::Roblox] {
            let p = example(tmp.path(), kind, "[]")?;
            let mut desk = Desk::new(&[p], false, Target::default());
            desk.switch(Mode::Categories);
            for (i, category) in CATEGORIES.iter().enumerate() {
                desk.select(i);
                desk.activate();
                assert!(desk.count() > 0, "{}", category.name());
                for j in 0..desk.count() {
                    desk.select(j);
                    let entry = desk.selected_entry().unwrap();
                    assert_eq!(entry.category, *category);
                    let wide = screen(&mut desk, 180, 38)?;
                    for info in [
                        entry.name,
                        entry.effect.label(),
                        "Cómo usarla",
                        "Después",
                        &entry.command(),
                    ] {
                        assert!(wide.contains(info), "{info} missing for {}", entry.name);
                    }
                    assert!(
                        desk.confirm.is_none()
                            && !desk.current().live
                            && !desk.current().monitor.busy()
                    );
                }
                desk.back();
                assert_eq!(desk.choice, i);
            }
        }
        Ok(())
    }

    #[test]
    fn mouse_tabs_and_paging_reach_last_line_on_small_screens() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = example(tmp.path(), Kind::Roblox, "[]")?;
        let mut desk = Desk::new(&[p], false, Target::default());
        let click = |area: Rect| MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: area.x,
            row: area.y,
            modifiers: KeyModifiers::NONE,
        };
        screen(&mut desk, 54, 13)?;
        desk.mouse(click(desk.hit.tabs[1].0));
        assert_eq!(desk.mode, Mode::Categories);
        screen(&mut desk, 54, 13)?;
        desk.mouse(click(desk.hit.list));
        assert_eq!(desk.mode, Mode::Actions);
        desk.select(
            desk.matches()
                .iter()
                .position(|item| item.action == Action::Cli(&["deps", "--install"]))
                .unwrap(),
        );
        let small = screen(&mut desk, 54, 13)?;
        assert!(desk.limit > 0 && small.contains("Re/Av Pág"));
        for _ in 0..100 {
            desk.page_scroll(true);
        }
        assert_eq!(desk.scroll, desk.limit);
        assert!(screen(&mut desk, 54, 13)?.contains("harness deps --install"));
        desk.activate();
        let confirm = screen(&mut desk, 54, 13)?;
        assert!(confirm.contains("harness deps --install"));
        assert!(confirm.contains("cancelar"));
        assert!(desk.confirm.is_some());
        Ok(())
    }
}
