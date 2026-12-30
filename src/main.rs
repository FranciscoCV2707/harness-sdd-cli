mod assistant;
mod auto;
mod checkpoint;
mod compilers;
mod deps;
mod factory;
mod herdr;
mod home;
mod insights;
mod install;
mod journal;
mod maintenance;
mod menu;
mod monitor;
mod night;
mod overview;
mod project;
mod proposal;
mod providers;
mod roadmap;
mod roles;
mod routing;
mod skills;
mod snapshot;
mod starter;
mod supervise;
mod team;
mod terminal;
mod trees;
mod tui;
use std::io::{self, IsTerminal};

use anyhow::Result;
use clap::{Parser, Subcommand};
use project::{Kind, Project};
use std::path::PathBuf;

const HELP: &str = concat!(
    "Harness SDD CLI ",
    env!("CARGO_PKG_VERSION"),
    r#"  ·  SDD y Roblox

¿Primera vez?
  harness start        Elige una IA o practica sin cuenta. Pasa de una idea a tu primera tarea.
  harness ai           Revisa tus clientes y elige una cuenta. Basta con una.
  harness open         Retoma un proyecto. Pulsa P para continuar o Tab para explorar.
  harness auto         Reparte un plan entre tus cuentas. Usa quota-capture para leer cuotas.

Uso   harness [-C RUTA] [--kind sdd|roblox] [--power PERFIL] COMANDO
      Sin comando abre el panel. Consulta harness COMANDO --help para ver opciones.

Primeros pasos       start  ai  home  deps  compilers  new  open  init  doctor  setup  upgrade
Proyecto y tareas    board  status  plan  roadmap  review  brief  inbox  projects  fleet  detect
Agentes              team  route  roles  handoff  proposal  night  history
                     recover  resume  stop  supervise
Pruebas              check  report  audit  compare  python  run  build
Git y entrega        git  diff  ci  hooks  branch  publish  update  monitor  artifacts
Consumo y cuotas     resources  budget  no-extras  usage  stats  goal
Perfiles             profile  config
Guías y conexiones   guia  skills  factory  herdr
Panel y terminales   tui  terminal  snapshot

Ejemplos   harness guia pruebas   ·   harness --kind roblox guia compilar juego
Perfiles   auto  eco  balanced  performance         -V  versión   -h  ayuda
"#
);

#[derive(Parser)]
#[command(
    name = "harness",
    version,
    about = "Harness SDD y Roblox SDD en tu terminal",
    override_help = HELP
)]
struct Cli {
    /// Carpeta del proyecto o de trabajo
    #[arg(short = 'C', long, default_value = ".", global = true)]
    project: PathBuf,
    /// Perfil de recursos para esta invocación. Respeta las reglas del proyecto
    #[arg(long, value_enum, global = true)]
    power: Option<project::Power>,
    /// Elegir adaptador explícitamente
    #[arg(long, value_enum, global = true)]
    kind: Option<Kind>,
    #[command(subcommand)]
    command: Option<Action>,
}

#[derive(Subcommand)]
enum Action {
    /// Preparar y ejecutar trabajo paralelo en copias Git
    Auto(auto::Options),
    /// Capturar de stdin un indicador de cuota reciente de Claude o Go
    QuotaCapture { client: String },
    /// Crear o retomar un proyecto, planear y pasar a la primera tarea
    #[command(visible_alias = "empezar")]
    Start,
    /// Elegir una IA o revisar su acceso. Las cuentas se gestionan en cada cliente
    #[command(visible_alias = "ia")]
    Ai(assistant::clients::Options),
    /// Revisar la especificación de una tarea antes de habilitar su desarrollo
    #[command(visible_alias = "revisar")]
    Review {
        /// Volver a comprobar una tarea habilitada en una carpeta de confianza. Ejecuta las validaciones de la plantilla
        #[arg(long, value_name = "TAREA")]
        check: Option<String>,
    },
    /// Detectar compiladores por los archivos del proyecto. --install pide confirmación
    #[command(visible_alias = "compiladores")]
    Compilers(compilers::Options),
    /// Revisar PLAN.harness.json y convertirlo en tareas pendientes
    #[command(visible_alias = "propuesta")]
    Roadmap(roadmap::Options),
    /// Vigilar pruebas, compilación o cambios con límites. Sin enviar tareas a IA
    Supervise(supervise::Options),
    /// Crear build/game.rbxlx en Roblox sin subir el juego
    Build,
    /// Ejecutar un comando con las restricciones del proyecto SDD
    Run {
        #[arg(last=true,num_args=1..,required=true)]
        argv: Vec<String>,
    },
    /// Seguir la integración continua de origin/main con SDD y gh
    Monitor {
        #[arg(long)]
        fetch: bool,
        #[arg(long,value_parser=clap::value_parser!(u32).range(30..=86400))]
        watch: Option<u32>,
        #[arg(long, default_value = "ci.yml")]
        workflow: String,
    },
    /// Inspeccionar artefactos SDD. Solo --apply autoriza limpiar
    Artifacts {
        #[arg(long, default_value_t = 168)]
        older_hours: u32,
        #[arg(long, default_value_t = 0)]
        min_kib: u32,
        #[arg(long)]
        builds: bool,
        #[arg(long)]
        apply: bool,
    },
    /// Verificar el equipo o preparar Git, Bash y Python en Windows
    Deps(deps::Options),
    /// Ejecutar con el Python detectado, incluido el privado de Windows
    Python {
        /// Opciones, módulo o archivo de confianza, por ejemplo -m unittest
        #[arg(num_args=1..,trailing_var_arg=true,allow_hyphen_values=true)]
        args: Vec<std::ffi::OsString>,
    },
    /// Explorar categorías y buscar instrucciones, por ejemplo "guia pruebas"
    #[command(name = "guia", visible_alias = "guide")]
    Guide {
        /// Nombre, categoría o palabras de la acción. Usa --kind roblox fuera de un proyecto
        #[arg(num_args=0..,allow_hyphen_values=true)]
        query: Vec<String>,
    },
    /// Elegir entre proyectos recientes, nuevo proyecto e importación
    Home,
    /// Crear un proyecto desde plantillas verificadas o un clon propio
    New(home::New),
    /// Abrir y recordar proyectos sin ejecutar sus scripts
    Open {
        path: Option<PathBuf>,
        #[arg(long, conflicts_with = "path")]
        all: bool,
    },
    /// Reinstalar la última CLI publicada por usuario. Sin --apply solo informa
    Upgrade {
        #[arg(long)]
        apply: bool,
    },
    /// Ver la configuración y las rutas de usuario, sin arrancar scripts
    Config,
    /// Detectar raíz y adaptador sin ejecutar scripts
    Detect,
    /// Leer tareas locales sin iniciar herramientas
    Board {
        #[arg(long)]
        json: bool,
    },
    /// Consultar el estado nativo del harness
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Instalar una plantilla de confianza desde un clon local
    Init(install::Install),
    /// Pantalla interactiva. --live ejecuta lecturas en un proyecto de confianza
    Tui {
        #[arg(long)]
        live: bool,
        #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(5..=3600))]
        interval: u64,
        /// Añadir otro proyecto de confianza. Se puede repetir. Pulsa n para cambiar
        #[arg(long, value_name = "RUTA", conflicts_with = "machine")]
        also: Vec<PathBuf>,
        #[command(flatten)]
        target: herdr::Target,
    },
    /// Datos de monitorización nativos
    Snapshot,
    /// Auditoría local y cambios desde la última lectura
    Audit,
    /// Metas, consumo y ritmo de trabajo sin consultar proveedores
    Stats,
    /// Meta local de tareas y límite informativo de tokens
    Goal {
        #[arg(long)]
        done: Option<u32>,
        #[arg(long)]
        tokens: Option<u64>,
        #[arg(long,conflicts_with_all=["done","tokens"])]
        clear: bool,
    },
    /// Consolas locales persistentes
    #[command(subcommand)]
    Terminal(terminal::TerminalCmd),
    /// Preferencias de agente por rol y proyecto
    #[command(subcommand)]
    Roles(roles::Roles),
    /// Preparar una transferencia sin enviar instrucciones al cliente
    Handoff {
        id: String,
        #[arg(long, default_value = "implement")]
        role: String,
        #[arg(long)]
        from: Option<String>,
    },
    /// Leer la última propuesta local de una tarea SDD
    Proposal { id: String },
    /// Coordinación y disponibilidad
    #[command(subcommand)]
    Team(team::Team),
    /// OpenFactory. Exportar estado, consultar auditorías y leer consumo
    #[command(subcommand)]
    Factory(factory::Factory),
    /// Supervisar una sesión local o un perfil SSH de Herdr
    #[command(subcommand)]
    Herdr(herdr::Herdr),
    /// Ver qué puede avanzar y qué está bloqueado
    Plan,
    /// Capacidad y política de ejecución
    Resources,
    /// Rigor de SDD o ajuste persistente de rendimiento en Roblox
    Profile { name: Option<String> },
    /// Catálogo, búsqueda local e integridad
    #[command(subcommand)]
    Skills(skills::Skills),
    /// Consumo registrado y reservas. Sin consulta a proveedores
    Budget,
    /// Roblox. Fijar en cero el tope de gastos externos adicionales
    NoExtras {
        /// Tope mensual total, en centavos de USD, incluyendo suscripciones
        #[arg(long)]
        cents: u32,
    },
    /// Resumen de tokens de agentes
    Usage,
    /// Comprobar herramientas y requisitos del entorno
    Doctor,
    /// Configuración guiada SDD o descarga comprobada de herramientas Roblox
    Setup,
    /// Verificación normal o completa
    Check {
        #[arg(long)]
        fresh: bool,
    },
    /// Historial de pruebas en SDD o de rendimiento en Roblox
    Report,
    /// Activar protecciones Git de la plantilla SDD
    Hooks,
    /// Pasar a la rama de trabajo SDD
    Branch { name: Option<String> },
    /// Integrar SDD localmente después de pruebas y aprobación humana
    Publish,
    /// Ver la rama y los archivos modificados
    Git,
    /// Archivos preparados y cambios pendientes en texto plano
    Diff,
    /// Consultar las últimas cinco ejecuciones de Actions mediante gh
    Ci,
    /// Enumerar proyectos instalados en las carpetas hijas de -C
    Projects,
    /// Resumen JSON de todos los tableros hijos, sin llamar a scripts
    Fleet,
    /// Distribución propuesta según cuotas, especialidad, dependencias y recursos
    Route {
        /// Mostrar solo los roles y clientes admitidos por night
        #[arg(long)]
        native: bool,
    },
    /// Supervisión acotada con auditoría, pruebas y reparto opcionales
    Night(night::Night),
    /// Historial local. Retirar una reserva solo tras una conciliación manual
    History {
        #[arg(long, requires = "reviewed")]
        clear: Option<String>,
        #[arg(long, requires = "clear")]
        reviewed: bool,
    },
    /// Intervenciones pendientes, avisos y recibos en el panel nativo
    Inbox {
        #[command(flatten)]
        target: herdr::Target,
    },
    /// Ver los cambios desde un clon local o aplicar la actualización SDD
    Update {
        #[arg(long)]
        source: PathBuf,
        #[arg(long)]
        apply: bool,
    },
    /// Conciliar una tarea SDD o retirar una reserva de Roblox ya detenida
    Recover {
        id: String,
        #[arg(long)]
        stopped: bool,
    },
    /// SDD. Reanudar una tarea detenida por el titular
    Resume {
        id: String,
        #[arg(long)]
        included: bool,
    },
    /// SDD. Detener un agente específico conservando su copia
    Stop { id: String },
    /// Resumen de tarea SDD o encargo Roblox sin llamadas a modelos
    Brief {
        id: String,
        #[arg(long, default_value = "codex", value_parser = ["claude", "codex", "opencode", "antigravity"])]
        agent: String,
    },
    /// Comparar cuatro arenas locales en Roblox, sin pedir generación externa
    Compare {
        #[arg(long, default_value_t = 42)]
        seed: u32,
    },
}

fn local_tool(p: &Project, program: &str, args: &[&str]) -> Result<i32> {
    let mut cmd = std::process::Command::new(program);
    project::local(&mut cmd).current_dir(&p.root).args(args);
    project::execute(&mut cmd)
}

fn app(cli: Cli) -> Result<i32> {
    if let Some(Action::Init(opt)) = &cli.command {
        return install::run(&cli.project, cli.kind, opt);
    }
    if let Some(Action::Projects) = &cli.command {
        return maintenance::projects(&cli.project);
    }
    if let Some(Action::Fleet) = &cli.command {
        return overview::fleet(&cli.project);
    }
    match cli.command {
        Some(Action::QuotaCapture { client }) => return providers::capture(&client),
        Some(Action::Start) => return assistant::start(&cli.project, cli.kind, cli.power),
        Some(Action::Ai(opts)) => return assistant::clients::run(&cli.project, opts),
        Some(Action::Compilers(opts)) => return compilers::run(&cli.project, opts),
        Some(Action::Python { args }) => return deps::python(&cli.project, args),
        Some(Action::Guide { query }) => {
            let kind = cli
                .kind
                .or_else(|| Project::find(&cli.project, None).ok().map(|p| p.kind))
                .unwrap_or(Kind::Sdd);
            return menu::guide(kind, &query.join(" "));
        }
        Some(Action::Deps(opts)) => return deps::run(&cli.project, cli.kind, opts),
        Some(Action::Home) => return home::home(&cli.project, cli.power),
        Some(Action::New(opts)) => return home::new(&cli.project, cli.kind, opts, cli.power),
        Some(Action::Open { path, all }) => return home::open(&cli.project, path, all, cli.power),
        Some(Action::Upgrade { apply }) => return home::upgrade(apply),
        _ => {}
    }
    let mut p = match Project::find(&cli.project, cli.kind) {
        Ok(p) => p,
        Err(_)
            if cli.kind.is_none()
                && cli.project.is_dir()
                && cli.command.is_none()
                && io::stdin().is_terminal()
                && io::stdout().is_terminal() =>
        {
            return home::home(&cli.project, cli.power)
        }
        Err(e) => return Err(e),
    };
    p.power = cli.power;
    let command = cli.command.unwrap_or_else(|| {
        if io::stdin().is_terminal() && io::stdout().is_terminal() {
            Action::Tui {
                live: false,
                interval: 60,
                also: vec![],
                target: Default::default(),
            }
        } else {
            Action::Board { json: false }
        }
    });
    match command {
        Action::Auto(opts) => return auto::run(&p, opts),
        Action::Review { check: None } => return roadmap::review(&p),
        Action::Review { check: Some(slug) } => {
            roadmap::verify_ready(&p, &slug)?;
            println!("Requisitos y controles verificados para {slug}. No se abrió una IA.");
        }
        Action::Roadmap(opts) => return roadmap::run(&p, opts),
        Action::Supervise(opts) => return supervise::run(&p, opts),
        Action::Build => {
            anyhow::ensure!(
                p.kind == Kind::Roblox,
                "En SDD configura BUILD_CMD y ejecuta harness check"
            );
            return p.run(&["build"]);
        }
        Action::Run { argv } => {
            anyhow::ensure!(
                p.kind == Kind::Sdd,
                "En Roblox usa harness supervise check o harness supervise build"
            );
            return project::execute(p.command().args(["run", "--"]).args(argv));
        }
        Action::Monitor {
            fetch,
            watch,
            workflow,
        } => {
            anyhow::ensure!(
                p.kind == Kind::Sdd,
                "Para seguir la CI de un juego usa harness ci"
            );
            anyhow::ensure!(
                workflow
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                    && (workflow.ends_with(".yml") || workflow.ends_with(".yaml"))
                    && !workflow.starts_with('-'),
                "Elige un archivo .yml o .yaml de Actions"
            );
            let mut cmd = p.command();
            cmd.args(["monitor", "--workflow", &workflow]);
            if fetch {
                cmd.arg("--fetch");
            }
            if let Some(n) = watch {
                cmd.arg("--watch").arg(n.to_string());
            }
            return project::execute(&mut cmd);
        }
        Action::Artifacts {
            older_hours,
            min_kib,
            builds,
            apply,
        } => {
            anyhow::ensure!(
                p.kind == Kind::Sdd,
                "Esta revisión requiere la plantilla general SDD"
            );
            let mut cmd = p.command();
            cmd.args([
                "team",
                "artifacts",
                "--older-hours",
                &older_hours.to_string(),
                "--min-kib",
                &min_kib.to_string(),
            ]);
            if builds {
                cmd.arg("--builds");
            }
            if apply {
                cmd.arg("--apply");
            }
            return project::execute(&mut cmd);
        }
        Action::Config => println!(
            "{}",
            serde_json::json!({
                "project":p.description(), "state":journal::directory(&p)?,
                "layout":journal::directory(&p)?.join("tui.json"),
                "roles":roles::preferences(&p)?, "goal":insights::goal(&p,None,None,false)?,
                "version":env!("CARGO_PKG_VERSION")
            })
        ),
        Action::Detect => println!("{}", p.description()),
        Action::Board { json } => {
            let rows = p.board()?;
            if json {
                println!("{}", serde_json::to_string(&rows)?);
            } else {
                println!("{} · {} tareas", p.kind.label(), rows.len());
                for row in rows {
                    println!(
                        "{:14} {}",
                        project::clean(row["status"].as_str().unwrap_or("?")),
                        project::title(&row)
                    );
                }
            }
        }
        Action::Status { json } => {
            if json {
                return p.run(&["status", "--json"]);
            }
            return p.run(&["status"]);
        }
        Action::Start
        | Action::QuotaCapture { .. }
        | Action::Ai(_)
        | Action::Home
        | Action::Python { .. }
        | Action::Guide { .. }
        | Action::Compilers(_)
        | Action::Deps(_)
        | Action::New(_)
        | Action::Open { .. }
        | Action::Upgrade { .. }
        | Action::Init(_) => unreachable!(),
        Action::Tui {
            live,
            interval,
            also,
            target,
        } => {
            let mut projects = vec![p];
            for path in also {
                let mut project = Project::find(&path, None)?;
                project.power = cli.power;
                if !projects.iter().any(|other| other.root == project.root) {
                    projects.push(project);
                }
            }
            if io::stdin().is_terminal() && io::stdout().is_terminal() {
                if let Err(e) = home::remember(&projects) {
                    eprintln!("No se pudo guardar la lista de recientes. {e}");
                }
            }
            return tui::run(&projects, live, interval, target);
        }
        Action::Terminal(op) => return terminal::run(&p, op),
        Action::Roles(op) => println!("{}", roles::run(&p, op)?),
        Action::Handoff { id, role, from } => println!(
            "{}",
            roles::handoff(&p, &snapshot::fetch(&p)?, &id, &role, from.as_deref())?
        ),
        Action::Proposal { id } => proposal::show(&p, &id)?,
        Action::Audit => println!("{}", insights::audit(&p)?),
        Action::Stats => println!("{}", insights::stats(&p)?),
        Action::Goal {
            done,
            tokens,
            clear,
        } => println!("{}", insights::goal(&p, done, tokens, clear)?),
        Action::Snapshot => println!("{}", snapshot::fetch(&p)?),
        Action::Herdr(op) => return herdr::run(&p, op),
        Action::Factory(op) => return factory::run(&p, op),
        Action::Team(t) => return team::run(&p, t),
        Action::Plan => {
            return match p.kind {
                Kind::Sdd => p.run(&["team", "plan"]),
                Kind::Roblox => p.run(&["plan", "check", "--json"]),
            }
        }
        Action::Resources => {
            return match p.kind {
                #[cfg(windows)]
                Kind::Sdd => {
                    let panel = snapshot::fetch(&p)?;
                    let mut resources = panel["resources"].clone();
                    let capacity = routing::resources(p.kind, &panel);
                    for key in ["slots", "jobs", "ready", "reasons"] {
                        resources[key] = capacity[key].clone();
                    }
                    println!("{resources}");
                    Ok(0)
                }
                #[cfg(not(windows))]
                Kind::Sdd => p.run(&["resources", "--json"]),
                Kind::Roblox => p.run(&["perf", "status"]),
            }
        }
        Action::Profile { name } => {
            return match (p.kind, name.as_deref()) {
                (Kind::Sdd, None) => p.run(&["profile"]),
                (Kind::Sdd, Some(s @ ("eco" | "lite" | "standard" | "full"))) => {
                    p.run(&["profile", s])
                }
                (Kind::Roblox, None) => p.run(&["perf", "status"]),
                (
                    Kind::Roblox,
                    Some(s @ ("auto" | "ultraeco" | "eco" | "balanceado" | "rendimiento")),
                ) => p.run(&["perf", "set", s]),
                _ => {
                    anyhow::bail!("Perfil desconocido para este proyecto. Consulta harness profile")
                }
            }
        }
        Action::Skills(op) => return skills::run(&p, op),
        Action::Budget if p.kind == Kind::Roblox => return p.run(&["budget", "status"]),
        Action::NoExtras { cents } => {
            anyhow::ensure!(
                p.kind == Kind::Roblox,
                "Solo se aplica al presupuesto externo de Roblox"
            );
            return p.run(&[
                "budget",
                "configure",
                "--cents",
                &cents.to_string(),
                "--extras",
                "0",
            ]);
        }
        Action::Budget | Action::Usage => {
            let data = snapshot::fetch(&p)?;
            println!(
                "{}",
                serde_json::json!({
                    "billing":data["billing"], "subscriptions":data["subscriptions"],
                    "agents":data["agents"], "warnings": data["warnings"]
                })
            );
        }
        Action::Doctor => {
            return match p.kind {
                Kind::Sdd => p.run(&["doctor"]),
                Kind::Roblox => p.run(&["doctor", "--profile", "all", "--json"]),
            }
        }
        Action::Setup => return p.run(&["setup"]),
        Action::Check { fresh } => {
            return match (p.kind, fresh) {
                (Kind::Sdd, true) => p.run(&["check", "--fresh"]),
                (Kind::Roblox, true) => p.run(&["verify"]),
                (_, false) => p.run(&["check"]),
            }
        }
        Action::Report => {
            return match p.kind {
                Kind::Sdd => p.run(&["report"]),
                Kind::Roblox => p.run(&["perf", "history"]),
            }
        }
        Action::Hooks | Action::Publish | Action::Branch { .. } if p.kind != Kind::Sdd => {
            anyhow::bail!("Esta operación es propia de la plantilla SDD")
        }
        Action::Hooks => return p.run(&["hooks"]),
        Action::Publish => return p.run(&["publish"]),
        Action::Branch { name: None } => return p.run(&["branch"]),
        Action::Branch { name: Some(name) } => return p.run(&["branch", team::id(&name)?]),
        Action::Git => return local_tool(&p, "git", &["status", "--short", "--branch"]),
        Action::Diff => print!("{}", monitor::diff(&p)?),
        Action::Ci => {
            return local_tool(
                &p,
                "gh",
                &[
                    "run",
                    "list",
                    "--limit",
                    "5",
                    "--json",
                    "headBranch,headSha,displayTitle,status,conclusion,url",
                ],
            )
        }
        Action::Projects | Action::Fleet => unreachable!(),
        Action::Night(opts) => return night::supervise(&p, opts),
        Action::History { clear, reviewed } => {
            return journal::history(&p, clear.as_deref(), reviewed)
        }
        Action::Route { native } => {
            let data = snapshot::fetch(&p)?;
            let plan = if native {
                routing::executable(&p, &data)?
            } else {
                routing::plan(&p, &data)?
            };
            println!("{plan}")
        }
        Action::Inbox { target } => {
            let agents = if target.session.is_some() || target.machine.is_some() {
                herdr::snapshot(&p, &target)?
            } else {
                serde_json::Value::Null
            };
            println!(
                "{}",
                serde_json::json!(overview::inbox(&snapshot::fetch(&p)?, &agents))
            );
        }
        Action::Update { source, apply } => {
            return maintenance::update(&p, &cli.project.join(source), apply)
        }
        Action::Recover { id, stopped } => return maintenance::recover(&p, &id, stopped),
        Action::Resume { id, included } => {
            anyhow::ensure!(
                p.kind == Kind::Sdd && included,
                "Reanudar exige SDD y --included tras comprobar el plan"
            );
            let id = team::id(&id)?;
            team::preflight(&p)?;
            return p.run(&["team", "start", id]);
        }
        Action::Stop { id } => {
            anyhow::ensure!(
                p.kind == Kind::Sdd,
                "En Roblox revisa team status antes de recover"
            );
            return p.run(&["team", "stop", team::id(&id)?]);
        }
        Action::Brief { id, agent } => {
            return match p.kind {
                Kind::Sdd => p.run(&["context", team::id(&id)?]),
                Kind::Roblox => p.run(&[
                    "brief",
                    team::id(&id)?,
                    "--agent",
                    &agent,
                    "--role",
                    "spec",
                    "--offline",
                ]),
            }
        }
        Action::Compare { seed } => {
            anyhow::ensure!(
                p.kind == Kind::Roblox,
                "La comparación de arenas requiere Roblox"
            );
            return p.run(&[
                "gamekit",
                "compare",
                "--seed",
                &seed.to_string(),
                "--units",
                "4",
            ]);
        }
    }
    Ok(0)
}

fn main() {
    let cli = Cli::parse();
    #[cfg(windows)]
    if let Err(err) = deps::activate() {
        eprintln!("harness: {err:#}");
        std::process::exit(1);
    }
    let code = match app(cli) {
        Ok(n) => n,
        Err(e) => {
            eprintln!("harness: {e:#}");
            1
        }
    };
    #[cfg(windows)]
    if code != 0 && std::env::args_os().len() == 1 && io::stdin().is_terminal() {
        eprintln!("Pulsa Intro para cerrar. Puedes volver a abrir el asistente con harness home.");
        let _ = io::stdin().read_line(&mut String::new());
    }
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn valid_command_tree() {
        for cmd in Cli::command().get_subcommands() {
            assert!(
                HELP.split_whitespace().any(|name| name == cmd.get_name()),
                "Falta {} en la ayuda",
                cmd.get_name()
            );
        }
        for category in menu::CATEGORIES {
            assert!(
                HELP.contains(category.name()),
                "Falta {} en la ayuda",
                category.name()
            );
        }
        Cli::command().debug_assert();
    }
}
