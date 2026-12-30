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
    widgets::{Block, BorderType, List, ListState, Paragraph, Wrap},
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

pub(crate) fn tty() -> bool {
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

pub(crate) type Hint = (&'static str, &'static str);

const START: &[Hint]=&[
    ("Empieza desde cero. Elige una IA, cuéntale tu idea y revisa el plan antes de programar.", "Pulsa Intro. Puedes usar una sola cuenta o practicar sin IA. Te guiaré hasta la primera tarea."),
    ("Crea una aplicación o un juego desde una plantilla. Si falta Git o Python en Windows, te ofreceré instalarlo.", "Elige un tipo de proyecto, escribe el nombre de una carpeta nueva y confirma la descarga."),
    ("Busca la carpeta de un proyecto que ya tenga SDD o Roblox.", "Escribe o pega su ruta. Se abrirá el tablero local. Pulsa Tab para elegir qué hacer."),
    ("Detecta Git, Bash y Python. En Windows x64 puedes instalar lo que falte para ambos harness.", "Revisa las descargas antes de aceptar. Después elige Nuevo proyecto."),
    ("Aprende a crear tu primer proyecto y a moverte por el panel sin ejecutar comandos.", "Elige un tema con las flechas. Pulsa Esc para volver al inicio."),
    ("Añade SDD a una aplicación que ya existe. La plantilla escribirá archivos en esa carpeta.", "Guarda tus cambios y revisa el destino. Si ya tiene un harness, elige Abrir proyecto."),
    ("Abre todos los proyectos recientes disponibles en un solo panel.", "Pulsa n para cambiar de proyecto y Espacio para volver a las tareas."),
    ("Comprueba qué clientes tienes instalados y elige tu cuenta preferida.", "La sesión se inicia en el cliente oficial. Luego vuelve a Empezar con una idea."),
];
const STACK: &[Hint] = &[
    (
        "Una lista de tareas para el navegador. Incluye HTML, CSS y JavaScript.",
        "Abre ARRANQUE.md para servir la aplicación. Las pruebas de JavaScript usan Node.js.",
    ),
    (
        "Crea una ventana de escritorio en Python con una lista de tareas.",
        "Lee ARRANQUE.md para abrirla y probarla. La interfaz necesita Tkinter.",
    ),
    (
        "Crea una aplicación web que puedes instalar desde el navegador y usar sin conexión.",
        "Sirve la carpeta app siguiendo ARRANQUE.md y ábrela desde el navegador.",
    ),
    (
        "Crea una utilidad de consola para contar palabras y caracteres, con sus pruebas.",
        "Para compilar la aplicación necesitarás Rust y Cargo. Lee ARRANQUE.md.",
    ),
    (
        "Crea un juego con un borrador de diseño. Puedes preparar las herramientas aquí mismo.",
        "Elige una carpeta nueva. Después revisa el plan y las tareas antes de compilar.",
    ),
    (
        "Instala la plantilla general para tu propio lenguaje, sin aplicación de ejemplo.",
        "Configura las pruebas del proyecto en init.config.sh y usa harness check.",
    ),
];
const FIRST_STEPS: &[Hint]=&[
    ("En Inicio, elige Empezar con una idea. Selecciona la IA que ya usas o practica sin cuenta.", "Inicia sesión en el cliente oficial y comprueba que tu plan incluya el uso. No necesitas conectar las cuatro IA."),
    ("Elige un tipo de proyecto y escribe una ruta nueva como MiJuego. Revisa las herramientas recomendadas.", "Confirma la descarga de la plantilla. En Windows se te ofrecerá instalar lo que falte."),
    ("Cuenta tu idea y conversa con la IA. Cuando te guste el plan, dile «Guarda el plan» y sal del cliente.", "Lee la propuesta y decide si quieres aplicar las tareas. En Roblox aprueba también el diseño."),
    ("Pulsa P en el tablero. Elige Trabajar en una tarea para preparar sus requisitos y pruebas.", "Revisa la especificación antes de programar. Vuelve a P para continuar o verificar el resultado."),
];

pub(crate) fn choose(heading: &str, labels: &[String], hints: &[Hint]) -> Result<Option<usize>> {
    choose_from(heading, labels, hints, 0)
}
pub(crate) fn choose_from(
    heading: &str,
    labels: &[String],
    hints: &[Hint],
    initial: usize,
) -> Result<Option<usize>> {
    ensure!(
        tty(),
        "Abre una terminal interactiva o proporciona los argumentos"
    );
    let mut terminal = ratatui::try_init()?;
    let result = (|| -> Result<Option<usize>> {
        execute!(io::stdout(), EnableMouseCapture)?;
        let mut state = ListState::default().with_selected(Some(initial));
        let mut list_area = ratatui::layout::Rect::default();
        loop {
            terminal.draw(|f| {
                let area = f.area();
                let base = Color::Rgb(11, 20, 35);
                let panel = Color::Rgb(17, 30, 48);
                let text = Color::Rgb(227, 236, 248);
                let muted = Color::Rgb(164, 187, 212);
                let aqua = Color::Rgb(70, 220, 202);
                let blue = Color::Rgb(129, 180, 255);
                let bold = |c| Style::new().fg(c).add_modifier(Modifier::BOLD);
                let frame = |title: &str| {
                    Block::bordered()
                        .border_type(BorderType::Rounded)
                        .style(Style::new().bg(panel).fg(text))
                        .border_style(Style::new().fg(Color::Rgb(67, 93, 122)))
                        .title(Span::styled(format!(" {title} "), bold(blue)))
                };
                f.render_widget(Block::default().style(Style::new().bg(base)), area);
                let [title, body, footer] = Layout::vertical([
                    Constraint::Length(2),
                    Constraint::Min(2),
                    Constraint::Length(2),
                ])
                .margin(1)
                .areas(area);
                f.render_widget(
                    Paragraph::new(Line::from(vec![
                        Span::styled("  HARNESS  ", bold(base).bg(aqua)),
                        Span::styled(
                            format!("  SDD   /   {}   ", env!("CARGO_PKG_VERSION")),
                            bold(muted),
                        ),
                        Span::styled(heading, bold(text)),
                    ])),
                    title,
                );
                let [options, info] = if area.width >= 86 {
                    Layout::horizontal([Constraint::Percentage(42), Constraint::Min(38)])
                        .spacing(1)
                        .areas(body)
                } else {
                    Layout::vertical([
                        Constraint::Length((body.height / 2).clamp(4, 9)),
                        Constraint::Min(3),
                    ])
                    .areas(body)
                };
                let at = state.selected().unwrap_or(0);
                let (about, next) = hints.get(at).copied().unwrap_or((
                    "Abre este proyecto reciente en modo local.",
                    "Usa Tab para ver las acciones y ? para consultar las instrucciones.",
                ));
                let border = frame("Elige una opción");
                list_area = border.inner(options);
                let list = List::new(
                    labels
                        .iter()
                        .map(|name| format!(" {}", project::clean(name))),
                )
                .block(border)
                .highlight_symbol(" › ")
                .highlight_style(bold(base).bg(aqua));
                f.render_stateful_widget(list, options, &mut state);
                let mut lines = vec![Line::styled(project::clean(&labels[at]), bold(aqua))];
                if info.height >= 11 {
                    lines.push(Line::default());
                }
                lines.push(Line::styled(about, Style::new().fg(text)));
                if info.height >= 11 {
                    lines.push(Line::default());
                }
                lines.push(Line::styled(
                    "Siguiente paso",
                    bold(Color::Rgb(243, 195, 111)),
                ));
                lines.push(Line::styled(next, Style::new().fg(muted)));
                f.render_widget(
                    Paragraph::new(lines)
                        .block(
                            frame("Cómo funciona")
                                .padding(ratatui::widgets::Padding::horizontal(1)),
                        )
                        .wrap(Wrap { trim: true }),
                    info,
                );
                f.render_widget(
                    Paragraph::new(if area.width >= 72 {
                        "  ↑ ↓  Elegir     Intro o clic  Abrir     Esc  Volver     q  Salir"
                    } else {
                        " ↑↓ Elegir   Intro Abrir   Esc Volver"
                    })
                    .style(bold(aqua)),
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
        match choose(
            "Abrir un proyecto",
            &items,
            &[(
                "Selecciona otra carpeta con SDD o Roblox.",
                "Escribe la ruta y pulsa Intro.",
            )],
        )? {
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
    loop {
        let saved = recent()?;
        let mut items = vec![
            "Empezar con una idea".into(),
            "Nuevo proyecto".into(),
            "Abrir proyecto".into(),
            "Preparar equipo".into(),
            "Cómo empezar".into(),
            "Importar aplicación a SDD".into(),
            "Todos los recientes".into(),
            "Configurar mis IA".into(),
        ];
        items.extend(
            saved
                .iter()
                .map(|path| format!("Reciente   {}", project::native(path).display())),
        );
        match choose("Inicio", &items, START)? {
            Some(0) => return crate::assistant::start(base, None, power),
            Some(7) => {
                crate::assistant::clients::run(base, Default::default())?;
            }
            Some(1) => return new(base, None, New::default(), power),
            Some(2) => return open(base, Some(path_input("Ruta del proyecto")?), false, power),
            Some(3) => {
                let result = crate::deps::interactive(base);
                if let Err(err) = result {
                    eprintln!("No se pudo completar la preparación. {err:#}");
                }
                eprint!("Pulsa Intro para volver al inicio ");
                io::stderr().flush()?;
                io::stdin().read_line(&mut String::new())?;
            }
            Some(4) => {
                let topics = [
                    "1  Elegir una IA",
                    "2  Crear el proyecto",
                    "3  Acordar el plan",
                    "4  Trabajar y probar",
                ]
                .map(String::from);
                if choose("Cómo empezar", &topics, FIRST_STEPS)?.is_none() {
                    continue;
                }
            }
            Some(5) => {
                return new(
                    base,
                    None,
                    New {
                        import: true,
                        ..Default::default()
                    },
                    power,
                )
            }
            Some(6) => return open(base, None, true, power),
            Some(i) => return open(base, Some(saved[i - START.len()].clone()), false, power),
            None => return Ok(0),
        }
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
            "89b680532f29594e38028488916d23a9746bc4af",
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
        // A private PortableGit may not have a system-level CA configuration.
        // Use the Windows certificate store without changing Git preferences.
        #[cfg(windows)]
        git.args(["-c", "http.sslBackend=schannel"]);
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
    create(base, kind, opts, power, None)
}

pub fn guided_new(
    base: &Path,
    kind: Option<Kind>,
    power: Option<Power>,
    pick: crate::assistant::clients::Pick,
) -> Result<i32> {
    create(base, kind, New::default(), power, Some(pick))
}

fn create(
    base: &Path,
    kind: Option<Kind>,
    opts: New,
    power: Option<Power>,
    pick: Option<crate::assistant::clients::Pick>,
) -> Result<i32> {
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
            let Some(idx) = choose(
                if pick.is_some() {
                    "Tipo de proyecto"
                } else {
                    "Nuevo proyecto"
                },
                &labels,
                STACK,
            )?
            else {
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
    let status = install::run(
        base,
        Some(adapter),
        &install::Install {
            destination,
            source,
            name: None,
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
    remember(std::slice::from_ref(&p))?;
    if opts.yes || !tty() {
        return Ok(0);
    }
    if let Some(choice) = pick {
        crate::assistant::begin(&p, choice, stack)?;
    } else if adapter == Kind::Roblox {
        println!("Para compilar el juego puedes instalar Rojo, Lune, StyLua, Selene y Luau LSP en su carpeta .rbx.");
        if install::confirm(
            "¿Ejecutar setup de este proyecto de confianza y descargar las herramientas?",
        )? && p.run(&["setup"])? != 0
        {
            eprintln!(
                "El proyecto se creó. Reintenta la instalación desde Primeros pasos en el panel."
            );
            eprint!("Pulsa Intro para continuar ");
            io::stderr().flush()?;
            io::stdin().read_line(&mut String::new())?;
        }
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
