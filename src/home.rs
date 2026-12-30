//! Local project picker and explicit bootstrap from pinned upstream sources.
use crate::{
    install, journal,
    project::{self, Kind, Power, Project},
    starter, tui,
};
use anyhow::{ensure, Context, Result};
use clap::Args;
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, MouseButton,
        MouseEventKind,
    },
    execute,
};
use ratatui::{
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, List, ListState, Paragraph},
};
use std::{
    fs::{self, File},
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Args, Default)]
pub struct New {
    /// Carpeta nueva. Omítela para usar el asistente
    destination: Option<PathBuf>,
    #[arg(long,value_parser=["web","desktop","mobile","rust","custom","roblox"])]
    stack: Option<String>,
    /// Clon local. Sin esta opción se ofrece descargar la revisión verificada
    #[arg(long)]
    source: Option<PathBuf>,
    /// Plan de Roblox en JSON
    #[arg(long)]
    plan: Option<PathBuf>,
    /// Aplicar la plantilla SDD general a un proyecto existente
    #[arg(long)]
    import: bool,
    /// Confirmar la descarga y la instalación sin abrir el panel
    #[arg(long)]
    yes: bool,
}

fn tty() -> bool {
    io::stdout().is_terminal() && io::stdin().is_terminal()
}
fn recent() -> Result<Vec<PathBuf>> {
    let file = journal::base()?.join("recent.json");
    if !file.try_exists()? {
        return Ok(vec![]);
    }
    let meta = fs::symlink_metadata(&file)?;
    ensure!(
        meta.is_file() && meta.len() <= 256 * 1024,
        "Lista de proyectos no válida"
    );
    let mut entries: Vec<PathBuf> = serde_json::from_slice(&fs::read(file)?)?;
    entries.retain(|d| d.is_absolute() && d.is_dir());
    entries.truncate(24);
    Ok(entries)
}
pub fn remember(projects: &[Project]) -> Result<()> {
    let dir = journal::base()?;
    fs::create_dir_all(&dir)?;
    ensure!(
        fs::symlink_metadata(&dir)?.is_dir(),
        "Ruta de estado no válida"
    );
    let actual = dir.canonicalize()?;
    ensure!(
        projects.iter().all(|p| !actual.starts_with(&p.root)),
        "Guarda la lista fuera de los proyectos"
    );
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("recent.lock"))?;
    lock.try_lock()?;
    let mut paths = recent()?;
    for p in projects.iter().rev() {
        paths.retain(|path| path != &p.root);
        paths.insert(0, p.root.clone());
    }
    paths.truncate(24);
    let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
    serde_json::to_writer_pretty(&mut temp, &paths)?;
    temp.flush()?;
    temp.persist(dir.join("recent.json"))?;
    Ok(())
}

fn choose(heading: &str, labels: &[String]) -> Result<Option<usize>> {
    ensure!(
        tty(),
        "Abre una terminal interactiva o proporciona los argumentos"
    );
    let mut terminal = ratatui::try_init()?;
    let result = (|| -> Result<Option<usize>> {
        execute!(io::stdout(), EnableMouseCapture)?;
        let mut state = ListState::default().with_selected(Some(0));
        let mut list_area = ratatui::layout::Rect::default();
        loop {
            terminal.draw(|f| {
                let [title, sub, body, footer] = Layout::vertical([
                    Constraint::Length(2),
                    Constraint::Length(1),
                    Constraint::Min(2),
                    Constraint::Length(1),
                ])
                .areas(f.area());
                f.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled(
                            "  HARNESS",
                            Style::new().fg(Color::Cyan).add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(format!("  SDD  /  {}", env!("CARGO_PKG_VERSION"))),
                    ])),
                    title,
                );
                f.render_widget(Paragraph::new(format!("  {heading}")), sub);
                let border = Block::bordered().border_style(Style::new().fg(Color::DarkGray));
                list_area = border.inner(body);
                let list = List::new(
                    labels
                        .iter()
                        .map(|name| format!("  {}", project::clean(name))),
                )
                .block(border)
                .highlight_symbol(" › ")
                .highlight_style(Style::new().fg(Color::Black).bg(Color::Cyan));
                f.render_stateful_widget(list, body, &mut state);
                f.render_widget(
                    Paragraph::new("  ↑ ↓  elegir    Enter / clic  abrir    Esc  salir")
                        .style(Style::new().fg(Color::Cyan)),
                    footer,
                );
            })?;
            let at = state.selected().unwrap_or(0);
            let next = match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press => match k.code {
                    KeyCode::Esc | KeyCode::Char('q') => return Ok(None),
                    KeyCode::Char('c') if k.modifiers.contains(event::KeyModifiers::CONTROL) => {
                        return Ok(None)
                    }
                    KeyCode::Enter => return Ok(Some(at)),
                    KeyCode::Up | KeyCode::Char('k') => (at + labels.len() - 1) % labels.len(),
                    KeyCode::Down | KeyCode::Char('j') => (at + 1) % labels.len(),
                    _ => continue,
                },
                Event::Mouse(m) => match m.kind {
                    MouseEventKind::ScrollDown => (at + 1).min(labels.len() - 1),
                    MouseEventKind::ScrollUp => at.saturating_sub(1),
                    MouseEventKind::Down(MouseButton::Left)
                        if list_area.contains((m.column, m.row).into()) =>
                    {
                        let i = state.offset() + usize::from(m.row - list_area.y);
                        if i < labels.len() {
                            return Ok(Some(i));
                        }
                        continue;
                    }
                    _ => continue,
                },
                _ => continue,
            };
            state.select(Some(next));
        }
    })();
    let _ = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

fn path_input(message: &str) -> Result<PathBuf> {
    ensure!(tty(), "Falta la ruta");
    eprint!("{message} · ");
    io::stderr().flush()?;
    let mut text = String::new();
    io::stdin().read_line(&mut text)?;
    let path = text.trim().trim_matches('"');
    ensure!(!path.is_empty(), "Se necesita una ruta");
    Ok(path.into())
}

pub fn open(base: &Path, path: Option<PathBuf>, all: bool, power: Option<Power>) -> Result<i32> {
    let mut paths = if all {
        recent()?
    } else if let Some(path) = path {
        vec![base.join(path)]
    } else {
        let saved = recent()?;
        let mut items = vec!["Abrir otra carpeta".into()];
        items.extend(saved.iter().map(|p| p.display().to_string()));
        match choose("Abrir un proyecto instalado", &items)? {
            None => return Ok(0),
            Some(0) => vec![base.join(path_input("Ruta del proyecto")?)],
            Some(n) => vec![saved[n - 1].clone()],
        }
    };
    let mut projects = vec![];
    for path in paths.drain(..) {
        let mut p = match Project::find(&path, None) {
            Ok(p) => p,
            Err(_) if all => continue,
            Err(e) => return Err(e),
        };
        p.power = power;
        if !projects.iter().any(|a: &Project| a.root == p.root) {
            projects.push(p);
        }
    }
    ensure!(
        !projects.is_empty(),
        "No hay proyectos recientes. Usa harness open RUTA"
    );
    remember(&projects)?;
    if !tty() {
        println!(
            "{}",
            serde_json::json!(projects
                .iter()
                .map(Project::description)
                .collect::<Vec<_>>())
        );
        return Ok(0);
    }
    tui::run(&projects, false, 60, Default::default())
}

pub fn home(base: &Path, power: Option<Power>) -> Result<i32> {
    let saved = recent()?;
    let mut items = vec![
        "Nuevo proyecto".into(),
        "Abrir carpeta con harness".into(),
        "Importar proyecto existente en SDD".into(),
        "Todos los recientes".into(),
    ];
    items.extend(
        saved
            .iter()
            .map(|path| format!("Reciente   {}", path.display())),
    );
    match choose("¿Con qué quieres trabajar?", &items)? {
        Some(0) => new(base, None, New::default(), power),
        Some(1) => open(base, Some(path_input("Ruta del proyecto")?), false, power),
        Some(2) => new(
            base,
            None,
            New {
                import: true,
                ..Default::default()
            },
            power,
        ),
        Some(3) => open(base, None, true, power),
        Some(i) => open(base, Some(saved[i - 4].clone()), false, power),
        None => Ok(0),
    }
}

fn origin(kind: Kind) -> (&'static str, &'static str) {
    match kind {
        Kind::Sdd => (
            "https://github.com/AlexisSM377/harness-ssd-template.git",
            "fd8b8ac04d90b9ff19d1b8a7df01c5d9798c19b7",
        ),
        Kind::Roblox => (
            "https://github.com/FranciscoCV2707/roblox-sdd-harness.git",
            "961e9d0aece4caeed28ea4bb9c7329408ace2ca2",
        ),
    }
}
fn download(kind: Kind, dst: &Path) -> Result<()> {
    let (url, rev) = origin(kind);
    for args in [
        &["init", "--quiet"][..],
        &["fetch", "--depth=1", "--no-tags", url, rev],
        &["checkout", "--detach", "--quiet", rev],
    ] {
        let mut git = Command::new("git");
        project::local(&mut git)
            .current_dir(dst)
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(["-c", "core.autocrlf=false"])
            .args(args);
        ensure!(
            project::execute(&mut git)? == 0,
            "No se pudo obtener la plantilla. Puedes usar --source con un clon local"
        );
    }
    Ok(())
}
pub fn new(base: &Path, kind: Option<Kind>, opts: New, power: Option<Power>) -> Result<i32> {
    let wizard = opts.destination.is_none();
    let stack = match opts.stack.as_deref() {
        Some(s) => s,
        None if opts.plan.is_some() || kind == Some(Kind::Roblox) => "roblox",
        None if opts.import || !wizard => "custom",
        None => {
            let options = [
                ("web", "Web · HTML, CSS y JavaScript"),
                ("desktop", "Escritorio · Python y Tk"),
                ("mobile", "Móvil · aplicación web instalable"),
                ("rust", "Rust · Cargo"),
                ("roblox", "Roblox · Luau"),
                ("custom", "Personalizado · SDD vacío"),
            ];
            let labels = options
                .iter()
                .map(|(_, s)| s.to_string())
                .collect::<Vec<_>>();
            let Some(idx) = choose("Elige el tipo de proyecto", &labels)? else {
                return Ok(0);
            };
            options[idx].0
        }
    };
    let adapter = if stack == "roblox" {
        Kind::Roblox
    } else {
        Kind::Sdd
    };
    ensure!(
        kind.is_none_or(|k| k == adapter),
        "El adaptador y el tipo de proyecto no coinciden"
    );
    ensure!(
        opts.plan.is_none() || adapter == Kind::Roblox,
        "--plan es exclusivo de Roblox"
    );
    ensure!(
        !opts.import || stack == "custom",
        "La importación conserva la estructura de la aplicación y usa SDD personalizado"
    );
    let destination = match opts.destination {
        Some(d) => d,
        None => path_input(if opts.import {
            "Carpeta existente"
        } else {
            "Ruta de la nueva carpeta"
        })?,
    };
    let target = base.join(&destination);
    if opts.import {
        ensure!(target.is_dir(), "Elige una carpeta existente");
    } else {
        ensure!(
            !target.try_exists()?,
            "La carpeta ya existe. Usa open o new --import"
        );
    }
    let (url, rev) = origin(adapter);
    println!("{} · {stack} · {}", adapter.label(), target.display());
    if let Some(s) = &opts.source {
        println!("Clon local · {}", s.display());
    } else {
        println!("Se descargará y ejecutará la plantilla {url} en {rev}");
    }
    if !opts.yes && !install::confirm("¿Instalar en esa carpeta?")? {
        return Ok(0);
    }
    #[cfg(windows)]
    if !crate::deps::prepare()? {
        return Ok(0);
    }
    let tmp;
    let source = if let Some(s) = opts.source {
        s
    } else {
        tmp = tempfile::tempdir()?;
        download(adapter, tmp.path())?;
        tmp.path().to_owned()
    };
    // Keep the actual folder name. The SDD shell config requires an ASCII identifier.
    let name = if adapter == Kind::Sdd {
        let raw = target
            .file_name()
            .context("Falta el nombre de la carpeta")?
            .to_string_lossy();
        let slug = raw
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_' && c != '.')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let name = slug.trim_start_matches(|c: char| !c.is_ascii_alphanumeric());
        Some(if name.is_empty() {
            "Proyecto".to_string()
        } else {
            name.to_string()
        })
    } else {
        None
    };
    let status = install::run(
        base,
        Some(adapter),
        &install::Install {
            destination,
            source,
            name,
            plan: opts.plan,
            dry_run: false,
            yes: true,
        },
    )?;
    if status != 0 {
        return Ok(status);
    }
    let p =
        Project::find(&target, Some(adapter)).context("La plantilla no terminó la instalación")?;
    if !opts.import {
        starter::scaffold(&p, stack)?;
    }
    remember(&[p])?;
    if opts.yes || !tty() {
        return Ok(0);
    }
    open(base, Some(target.canonicalize()?), false, power)
}

pub fn upgrade(apply: bool) -> Result<i32> {
    println!("Versión actual {} · instalador por usuario de https://github.com/FranciscoCV2707/harness-sdd-cli/releases/latest",env!("CARGO_PKG_VERSION"));
    if !apply {
        println!("Para instalar la versión publicada ejecuta harness upgrade --apply");
        return Ok(0);
    }
    #[cfg(windows)]
    let mut cmd = {
        let mut c = Command::new("powershell.exe");
        c.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("../install.ps1"),
        ]);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("sh");
        c.args(["-c", include_str!("../install.sh")]);
        c
    };
    project::local(&mut cmd)
        .env_remove("HARNESS_OFFLINE_DIR")
        .env_remove("HARNESS_VERSION");
    project::execute(&mut cmd)
}
