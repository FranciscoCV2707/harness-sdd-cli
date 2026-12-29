use crate::herdr::Target;
use crate::menu::{entries, Entry};
use crate::monitor::{Monitor, Page};
use crate::project::{clean, title, Project};
use crate::snapshot;
use anyhow::{ensure, Result};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Gauge, List, ListState, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};
use serde_json::Value;
use std::io::{self, IsTerminal, Write};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

const MINT: Color = Color::Rgb(91, 225, 185);
const BLUE: Color = Color::Rgb(144, 184, 255);
const GOLD: Color = Color::Rgb(255, 203, 110);

struct View {
    monitor: Monitor,
    rows: Vec<Value>,
    index: usize,
    commands: Vec<Entry>,
    choice: usize,
    actions: bool,
    confirm: Option<Vec<String>>,
    live: bool,
    scroll: u16,
    info: Vec<String>,
    error: Option<String>,
}

impl View {
    fn new(p: &Project, live: bool) -> Self {
        let mut view = Self {
            monitor: Monitor::default(),
            rows: vec![],
            index: 0,
            commands: entries(p.kind),
            choice: 0,
            actions: false,
            confirm: None,
            live,
            scroll: 0,
            info: vec![],
            error: None,
        };
        view.read(p);
        view
    }

    fn read(&mut self, p: &Project) {
        match p.board() {
            Ok(rows) => {
                self.index = self.index.min(rows.len().saturating_sub(1));
                self.rows = rows;
                self.error = None;
            }
            Err(err) => {
                self.rows.clear();
                self.index = 0;
                self.error = Some(clean(&err.to_string()));
            }
        }
    }

    fn navigate(&mut self, down: bool) {
        let (i, n) = if self.actions {
            (&mut self.choice, self.commands.len())
        } else {
            (&mut self.index, self.rows.len())
        };
        if n != 0 {
            *i = if down { (*i + 1) % n } else { (*i + n - 1) % n };
        }
        self.scroll = 0;
    }

    fn draw(&self, frame: &mut Frame, p: &Project) {
        let area = frame.area();
        if area.width < 54 || area.height < 13 {
            frame.render_widget(Paragraph::new("Amplía a 54×13 · q salir"), area);
            return;
        }
        let [head, bar, body, foot] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(6),
            Constraint::Length(3),
        ])
        .areas(area);
        let folder = p.root.file_name().unwrap_or_default().to_string_lossy();
        frame.render_widget(
            Line::from(vec![
                Span::styled(
                    " HARNESS ",
                    Style::default()
                        .fg(Color::Black)
                        .bg(MINT)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("  {} / {}  ", p.kind.label(), clean(&folder)),
                    Style::default().fg(BLUE),
                ),
                Span::styled(
                    if self.live {
                        "● EN VIVO"
                    } else {
                        "○ LOCAL"
                    },
                    Style::default().fg(GOLD),
                ),
                Span::styled(
                    if self.live {
                        format!("  · {} avisos", self.monitor.count())
                    } else {
                        String::new()
                    },
                    Style::default().fg(GOLD),
                ),
            ]),
            head,
        );
        let done = self
            .rows
            .iter()
            .filter(|row| row["status"] == "done")
            .count();
        let total = self.rows.len();
        frame.render_widget(
            Gauge::default()
                .gauge_style(Style::default().fg(MINT).bg(Color::DarkGray))
                .ratio(done as f64 / total.max(1) as f64)
                .label(format!("{done} / {total} completadas")),
            bar,
        );
        let [left, right] = Layout::default()
            .direction(if body.width >= 86 {
                Direction::Horizontal
            } else {
                Direction::Vertical
            })
            .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
            .areas(body);
        let (heading, pos, items) = if self.actions {
            (
                " Acciones ",
                self.choice,
                self.commands
                    .iter()
                    .map(|(s, _)| s.to_string())
                    .collect::<Vec<_>>(),
            )
        } else {
            (
                " Tareas ",
                self.index,
                self.rows
                    .iter()
                    .map(|r| {
                        format!(
                            "{:12} {}",
                            clean(r["status"].as_str().unwrap_or("?")),
                            title(r)
                        )
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let list = List::new(items)
            .block(
                Block::bordered()
                    .title(heading)
                    .border_style(Style::default().fg(BLUE)),
            )
            .highlight_style(Style::default().fg(Color::Black).bg(BLUE))
            .highlight_symbol(" › ");
        let mut state = ListState::default().with_selected(Some(pos));
        frame.render_stateful_widget(list, left, &mut state);
        let mut detail = vec![];
        if let Some(err) = &self.error {
            detail.push(format!("Aviso · {err}"));
        }
        if self.actions {
            let (name, args) = self.commands[self.choice];
            detail.push(name.to_string());
            detail.push(format!("Ejecutar → {}", args.join(" ")));
            detail.push("Se usará el código de este proyecto.".into());
        } else if let Some(row) = self.rows.get(self.index) {
            let prefix = row["external_id"]
                .as_str()
                .map(|s| format!("{} · ", clean(s)))
                .unwrap_or_default();
            detail.push(format!("{prefix}{}", title(row)));
            if let Some(text) = row["description"].as_str() {
                detail.push(clean(text));
            }
            if let Some(deps) = row["depends_on"].as_array().filter(|v| !v.is_empty()) {
                detail.push(format!("Depende de {}", Value::Array(deps.clone())));
            }
        } else if self.error.is_none() {
            detail.push("Todavía no hay tareas. Pulsa Tab para ver las acciones.".into());
        }
        detail.push(String::new());
        if self.live {
            detail.extend(self.info.iter().cloned());
        } else {
            detail.push(
                "Pulsa l para consultar agentes y recursos en un proyecto de confianza.".into(),
            );
        }
        let mut heading = " Detalle ";
        if let Some(page) = self.monitor.page {
            heading = page.title();
            detail = self.monitor.detail(page);
        }
        let text = Paragraph::new(detail.join("\n"))
            .block(
                Block::bordered()
                    .title(heading)
                    .border_style(Style::default().fg(MINT)),
            )
            .scroll((self.scroll, 0))
            .wrap(Wrap { trim: false });
        frame.render_widget(text, right);
        let tip = if let Some(args) = &self.confirm {
            format!("s confirmar · Esc cancelar\nEjecutar {}", args.join(" "))
        } else {
            if self.live {
                " Tab tareas/acciones · n proyecto · l local · q salir\n i avisos · h Herdr · p reparto · y historial · r leer\n f auditoría · d ritmo · u uso · a consultar cuentas".into()
            } else {
                " Tab tareas/acciones · ↑↓ elegir · Enter abrir\n l en vivo · r refrescar · b encargo · n proyecto\n Re/Av Pág detalle · q salir".into()
            }
        };
        frame.render_widget(Paragraph::new(tip).style(Style::default().fg(GOLD)), foot);
    }
}

fn invoke(p: &Project, terminal: &mut DefaultTerminal, args: &[&str]) -> Result<()> {
    disable_raw_mode()?;
    crossterm::execute!(io::stdout(), LeaveAlternateScreen, crossterm::cursor::Show)?;
    match p.run(args) {
        Ok(code) => println!("\nSalida del harness · {code}"),
        Err(e) => eprintln!("{e:#}"),
    }
    print!("Pulsa Intro para volver ");
    io::stdout().flush()?;
    io::stdin().read_line(&mut String::new())?;
    enable_raw_mode()?;
    crossterm::execute!(io::stdout(), EnterAlternateScreen)?;
    terminal.clear()?;
    Ok(())
}

fn session(
    terminal: &mut DefaultTerminal,
    projects: &[Project],
    mut view: View,
    interval: u64,
) -> Result<()> {
    let mut current = 0;
    let mut next = Instant::now();
    let mut pending: Option<Receiver<Result<Value>>> = None;
    let mut dirty = true;
    loop {
        let p = &projects[current];
        if view.live {
            dirty |= view.monitor.poll(p);
        }
        if let Some(rx) = &pending {
            match rx.try_recv() {
                Ok(value) => {
                    if view.live {
                        view.info = match value {
                            Ok(v) => {
                                let lines = snapshot::lines(&v, p.kind);
                                view.monitor.native(p, v);
                                lines
                            }
                            Err(e) => {
                                view.monitor.native(p, Value::Null);
                                vec![clean(&e.to_string())]
                            }
                        };
                    }
                    pending = None;
                    dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    pending = None;
                    view.info = vec!["La consulta se interrumpió".into()];
                    dirty = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        if Instant::now() >= next {
            view.read(p);
            if view.live && pending.is_none() {
                view.monitor.every_interval();
                let (tx, rx) = channel();
                let project = p.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(snapshot::fetch(&project));
                });
                pending = Some(rx);
                if view.info.is_empty() {
                    view.info.push("Consultando…".into());
                }
            }
            next = Instant::now() + Duration::from_secs(interval);
            dirty = true;
        }
        if dirty {
            terminal.draw(|frame| view.draw(frame, p))?;
            dirty = false;
        }
        let wait = if pending.is_some() || view.live {
            Duration::from_millis(150)
        } else {
            Duration::from_secs(1)
        };
        if !event::poll(wait)? {
            continue;
        }
        dirty = true;
        let key = match event::read()? {
            Event::Resize(_, _) => {
                view.confirm = None;
                continue;
            }
            Event::Key(k) => k,
            _ => continue,
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            break;
        }
        let (width, height) = crossterm::terminal::size()?;
        if width < 54 || height < 13 {
            view.confirm = None;
            if matches!(key.code, KeyCode::Char('q') | KeyCode::Esc) {
                break;
            }
            continue;
        }
        if let Some(args) = view.confirm.take() {
            if key.code == KeyCode::Char('s') {
                let values = args.iter().map(String::as_str).collect::<Vec<_>>();
                invoke(p, terminal, &values)?;
                next = Instant::now();
            }
            continue;
        }
        if view.live {
            if let KeyCode::Char(ch) = key.code {
                if let Some(page) = Page::key(ch) {
                    view.monitor.open(p, page, false);
                    view.scroll = 0;
                    continue;
                }
            }
            if key.code == KeyCode::Char('g') {
                view.monitor.focus_first(p);
                continue;
            }
            if key.code == KeyCode::Char('r') {
                if let Some(page) = view.monitor.page {
                    view.monitor.open(p, page, true);
                }
            }
        }
        if matches!(
            key.code,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Enter | KeyCode::Char('b')
        ) {
            view.monitor.page = None;
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => break,
            KeyCode::Char('n') if projects.len() > 1 => {
                current = (current + 1) % projects.len();
                let mut next_view = View::new(&projects[current], view.live);
                next_view.monitor.target = view.monitor.target.clone();
                view = next_view;
                terminal.clear()?;
                pending = None;
                next = Instant::now();
            }
            KeyCode::Up | KeyCode::Char('k') => view.navigate(false),
            KeyCode::Down | KeyCode::Char('j') => view.navigate(true),
            KeyCode::Tab | KeyCode::BackTab => {
                view.actions = !view.actions;
                view.scroll = 0;
            }
            KeyCode::Enter if view.actions => {
                view.confirm = Some(
                    view.commands[view.choice]
                        .1
                        .iter()
                        .map(|s| s.to_string())
                        .collect(),
                );
            }
            KeyCode::Enter => {
                view.actions = true;
                view.scroll = 0;
            }
            KeyCode::Char('b') if !view.actions => {
                if let Some(row) = view.rows.get(view.index) {
                    let key = if p.kind == crate::project::Kind::Roblox {
                        row["external_id"].as_str().or_else(|| row["name"].as_str())
                    } else {
                        row["name"].as_str()
                    };
                    if let Some(id) = key.filter(|s| crate::team::id(s).is_ok()) {
                        let args = match p.kind {
                            crate::project::Kind::Sdd => vec!["context", id],
                            crate::project::Kind::Roblox => vec![
                                "brief",
                                id,
                                "--agent",
                                "codex",
                                "--role",
                                "spec",
                                "--offline",
                            ],
                        };
                        view.confirm = Some(args.into_iter().map(String::from).collect());
                    } else {
                        view.error =
                            Some("La tarea no tiene un identificador válido para brief".into());
                    }
                }
            }
            KeyCode::PageDown => view.scroll = view.scroll.saturating_add(4),
            KeyCode::PageUp => view.scroll = view.scroll.saturating_sub(4),
            KeyCode::Char('r') => next = Instant::now(),
            KeyCode::Char('l') => {
                view.live = !view.live;
                view.info.clear();
                let target = view.monitor.target.clone();
                view.monitor = Monitor::default();
                view.monitor.target = target;
                pending = None;
                next = Instant::now();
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
    let mut terminal = ratatui::init();
    let mut view = View::new(&projects[0], live);
    view.monitor.target = target;
    let result = session(&mut terminal, projects, view, interval);
    ratatui::restore();
    result?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Kind;
    use ratatui::{backend::TestBackend, Terminal};
    use serde_json::json;

    #[test]
    fn narrow_wide_empty_and_navigation() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let p = Project {
            power: None,
            root: temp.path().to_owned(),
            kind: Kind::Roblox,
        };
        let mut v = View::new(&p, false);
        v.navigate(false);
        for (w, h) in [(20, 5), (60, 16), (110, 30)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h))?;
            terminal.draw(|f| v.draw(f, &p))?;
            v.rows = vec![
                json!({"name":"uno","status":"done"}),
                json!({"name":"dos","status":"pending"}),
            ];
            v.index = 0;
            v.navigate(false);
            assert_eq!(v.index, 1);
            v.actions = true;
            terminal.draw(|f| v.draw(f, &p))?;
            v.actions = false;
        }
        Ok(())
    }
}
