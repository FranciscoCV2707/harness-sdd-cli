//! One catalogue for Ratatui, the command finder and the offline guide.
//! All executable arguments are fixed here. Search text is never a command.
mod common;
mod roblox;
mod sdd;
#[cfg(test)]
mod tests;

use crate::project::Kind;
use anyhow::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Script(&'static [&'static str]),
    Cli(&'static [&'static str]),
    Key(char),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Start,
    Project,
    Agents,
    Checks,
    Delivery,
    Usage,
    Profiles,
    Guides,
    Dashboard,
}

pub const CATEGORIES: &[Category] = &[
    Category::Start,
    Category::Project,
    Category::Agents,
    Category::Checks,
    Category::Delivery,
    Category::Usage,
    Category::Profiles,
    Category::Guides,
    Category::Dashboard,
];

impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Self::Start => "Primeros pasos",
            Self::Project => "Proyecto y tareas",
            Self::Agents => "Agentes",
            Self::Checks => "Pruebas",
            Self::Delivery => "Git y entrega",
            Self::Usage => "Consumo y cuotas",
            Self::Profiles => "Perfiles",
            Self::Guides => "Guías y conexiones",
            Self::Dashboard => "Panel y terminales",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Start => "Revisa tu equipo, instala lo que falta y abre o crea un proyecto.",
            Self::Project => "Elige una tarea, descubre qué necesita y resuelve bloqueos.",
            Self::Agents => "Revisa clientes disponibles y decide quién hará cada tarea.",
            Self::Checks => "Detecta errores y confirma qué pruebas superó tu proyecto.",
            Self::Delivery => "Inspecciona los cambios antes de preparar una entrega local.",
            Self::Usage => "Consulta límites de uso, recursos disponibles y metas.",
            Self::Profiles => "Elige cuánto comprobar en SDD o cuántos recursos usar en Roblox.",
            Self::Guides => "Revisa las guías de los agentes y las conexiones opcionales.",
            Self::Dashboard => "Ajusta la pantalla, abre consolas y cambia de proyecto.",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    View,
    Local,
    Preference,
    Session,
    Inspect,
    Edit,
    Run,
    Download,
    Live,
    Account,
    Guided,
}

impl Effect {
    pub fn label(self) -> &'static str {
        match self {
            Self::View => "Solo navegación",
            Self::Local => "Consulta local",
            Self::Preference => "Guarda datos en tu equipo",
            Self::Session => "Usa una consola local",
            Self::Inspect => "Consulta el proyecto",
            Self::Edit => "Modifica el proyecto",
            Self::Run => "Ejecuta código del proyecto",
            Self::Download => "Descarga y escribe archivos",
            Self::Live => "Consulta scripts en vivo",
            Self::Guided => "Puede abrir una IA y cambiar archivos",
            Self::Account => "Puede consultar una sesión",
        }
    }
    pub fn changes(self) -> bool {
        matches!(
            self,
            Self::Preference
                | Self::Edit
                | Self::Run
                | Self::Download
                | Self::Guided
                | Self::Session
        )
    }
    pub fn network(self) -> bool {
        matches!(
            self,
            Self::Download | Self::Guided | Self::Account | Self::Run | Self::Live
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub name: &'static str,
    pub action: Action,
    pub category: Category,
    pub summary: &'static str,
    pub how: &'static str,
    pub next: &'static str,
    pub effect: Effect,
}

// Title, binding, effect, purpose, instructions, next step.
type Item = (
    &'static str,
    Action,
    Effect,
    &'static str,
    &'static str,
    &'static str,
);

pub fn entries(kind: Kind) -> Vec<Entry> {
    let mut out = Vec::new();
    for &category in CATEGORIES {
        let specific = match kind {
            Kind::Sdd => sdd::items(category),
            Kind::Roblox => roblox::items(category),
        };
        for &(name, action, effect, summary, how, next) in
            common::items(category).iter().chain(specific)
        {
            out.push(Entry {
                name,
                action,
                effect,
                category,
                summary,
                how,
                next,
            });
        }
    }
    out
}

fn normalize(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

impl Entry {
    pub fn command(self) -> String {
        match self.action {
            Action::Key(' ') => "Atajo · Espacio".to_owned(),
            Action::Key(key) => format!("Atajo · {key}"),
            Action::Cli(args) => format!("harness {}", args.join(" ")),
            // Prefer the CLI so private Git Bash and Python work outside PATH.
            // For script-only actions, give a search term for the panel.
            Action::Script(args) => match args {
                ["status" | "doctor" | "setup" | "branch" | "publish" | "hooks" | "report"
                | "resources" | "profile"]
                | ["team", "quota" | "plan" | "status" | "propose" | "doctor"]
                | ["profile", _]
                | ["skills", "list" | "verify" | "audit"]
                | ["check", "--fresh"] => format!("harness {}", args.join(" ")),
                ["skills", "sync-clients", "--check"] => "harness skills sync".into(),
                ["doctor", "--profile", "all", "--json"] => "harness doctor".into(),
                ["plan", "check"] => "harness plan".into(),
                ["crew", "doctor"] => "harness team doctor".into(),
                ["crew", "status"] => "harness team status".into(),
                ["crew", "start"] => "harness team propose".into(),
                ["team", "quota", "--json"] => "harness team quota".into(),
                ["budget", "status"] => "harness budget".into(),
                ["perf", "status"] => "harness profile".into(),
                ["perf", "set", name] => format!("harness profile {name}"),
                ["skills", "--list", "--offline"] => "harness skills list".into(),
                ["skills", "--audit", "--offline"] => "harness skills audit".into(),
                ["verify"] => "harness check --fresh".into(),
                ["gamekit", "compare", "--seed", seed, "--units", "4"] => {
                    format!("harness compare --seed {seed}")
                }
                _ => format!("Panel · Ctrl+K · {}", args.join(" ")),
            },
        }
    }
    pub fn name_matches(self, query: &str) -> bool {
        let name = normalize(self.name);
        normalize(query)
            .split_whitespace()
            .all(|word| name.contains(word))
    }

    pub fn matches(&self, query: &str) -> bool {
        if query.trim().is_empty() || self.name_matches(query) {
            return true;
        }
        let extra = match self.action {
            Action::Key('v') => "diff",
            Action::Key('u') => "stats usage",
            Action::Key('G') => "goal",
            Action::Key('R') => "handoff",
            Action::Key('i') => "inbox",
            Action::Key('h') => "agents",
            Action::Key('b') => "brief",
            Action::Key('a') => "budget",
            Action::Key('p') => "route",
            Action::Key('t') => "terminal attach start stop",
            Action::Key('f') => "audit",
            Action::Key('y') => "history",
            Action::Key('e') => "roles set clear",
            Action::Key(' ') => "board",
            _ => "",
        };
        let script = match self.action {
            Action::Script(args) => args.join(" "),
            _ => String::new(),
        };
        let tags = normalize(
            &[
                self.name,
                self.category.name(),
                &self.command(),
                &script,
                extra,
                self.summary,
                self.how,
                self.next,
            ]
            .join(" "),
        );
        normalize(query)
            .split_whitespace()
            .all(|word| tags.contains(word))
    }
}

pub fn guide(kind: Kind, query: &str) -> Result<i32> {
    print_guide(kind, query, std::io::stdout().lock())
}

fn print_guide(kind: Kind, query: &str, mut out: impl std::io::Write) -> Result<i32> {
    // A pager may intentionally stop reading after the first matching card.
    macro_rules! line {
        ($($arg:tt)*) => {
            if let Err(err)=writeln!(out,$($arg)*) {
                if err.kind()==std::io::ErrorKind::BrokenPipe {return Ok(0);}
                return Err(err.into());
            }
        };
    }
    let list = entries(kind);
    let query = query.trim();
    let needle = normalize(query);
    let specific_category = CATEGORIES
        .iter()
        .find(|category| normalize(category.name()) == needle);
    let exact = list.iter().any(|entry| normalize(entry.name) == needle);
    let mut count = 0;
    line!(
        "Guía de acciones · {}",
        if kind == Kind::Sdd { "SDD" } else { "Roblox" }
    );
    if query.is_empty() {
        line!("Abre el panel con harness. Pulsa Tab para explorar o Ctrl+K para buscar.");
        line!("Para ver una ficha, escribe harness guia seguido del nombre. Prueba harness guia requisitos.");
        let alternate = if kind == Kind::Sdd {
            Kind::Roblox
        } else {
            Kind::Sdd
        };
        line!(
            "Para explorar el otro tipo de proyecto usa harness --kind {} guia.",
            alternate.label()
        );
        line!("Ejecuta las acciones del proyecto solo si confías en sus scripts.");
    }
    for &category in CATEGORIES {
        let mut results = list
            .iter()
            .filter(|row| {
                row.category == category
                    && match specific_category {
                        Some(found) => found == &category,
                        None if exact => normalize(row.name) == needle,
                        None => row.matches(query),
                    }
            })
            .peekable();
        if results.peek().is_none() {
            continue;
        }
        line!("\n{} · {}", category.name(), category.summary());
        for entry in results {
            count += 1;
            if query.is_empty() {
                line!("  {} · {}", entry.name, entry.command());
            } else {
                line!("\n  {} · {}", entry.name, entry.effect.label());
                line!("  {}", entry.summary);
                line!("  Cómo usarla · {}", entry.how);
                if matches!(entry.action, Action::Script(_) | Action::Cli(["resources"])) {
                    line!("  Ejecuta un script. Confirma solo si confías en la carpeta.");
                }
                line!("  Después · {}", entry.next);
                line!("  {}", entry.command());
            }
        }
    }
    anyhow::ensure!(
        count > 0,
        "Sin coincidencias. Escribe harness guia para ver todas las categorías."
    );
    Ok(0)
}
