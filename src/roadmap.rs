//! The agent writes one proposal. The user can inspect it without executing
//! any project code. Applying a proposal is distinct from approving a game.
mod read;
mod roblox;

use crate::{
    install, journal,
    project::{self, Kind, Project},
};
use anyhow::{ensure, Context, Result};
use clap::Args;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, io::Write};

const FILE: &str = "PLAN.harness.json";
const BOARD: &str = "feature_list.json";

#[derive(Args, Default)]
pub struct Options {
    /// Añadir tareas pendientes tras revisar la propuesta
    #[arg(long)]
    apply: bool,
    /// Aplicar sin diálogo. No aprueba el diseño ni las especificaciones
    #[arg(long, requires = "apply")]
    yes: bool,
    /// Vista previa o resultado para automatización. No omite confirmaciones
    #[arg(long)]
    json: bool,
    /// Imprimir una propuesta de ejemplo para editar
    #[arg(long,conflicts_with_all=["apply","approve","json"])]
    example: bool,
    /// Aprobar personalmente el diseño Roblox aplicado tras revisar su huella
    #[arg(long, value_name = "HUELLA", conflicts_with = "apply")]
    approve: Option<String>,
}

fn template(kind: Kind) -> Value {
    if kind == Kind::Roblox {
        return roblox::example();
    }
    json!({"schema":1,"name":"Mis tareas","features":[{"slug":"crear-tarea","goal":"Poder añadir tareas con un título desde el teclado.","files":["app/main.py","app/test_main.py"],"depends_on":[],"criteria":[{"accept":"Un título vacío no crea una tarea en la lista.","test":"Enviar espacios y comprobar que el contador sigue en cero."}]}]})
}

pub fn example(p: &Project) -> String {
    serde_json::to_string_pretty(&template(p.kind)).unwrap()
}

pub fn instructions(p: &Project) -> String {
    let extra = if p.kind == Kind::Roblox {
        "Respeta el esquema 1 de game.plan.json. Incluye todas las decisiones de diseño con al menos 12 caracteres por campo, un límite numérico en performance y mode luau o studio en cada prueba. Si hay un plan aplicado, conserva el diseño y todas las tareas originales en orden. Solo propón tareas nuevas al final. No cambies ningún archivo nativo del juego."
    } else {
        "Las tareas nuevas pueden depender de otras del plan o del tablero. Conserva cualquier tarea anterior sin cambios. No escribas en feature_list.json."
    };
    format!("Guarda únicamente {FILE} en la raíz del proyecto como JSON UTF-8, sin Markdown. Usa de 1 a 500 tareas. Cada slug debe tener de 2 a 51 caracteres, empezar con letra y usar solo a-z, 0-9 y guiones. Cada goal, accept y test debe ser concreto y tener de 12 a 500 caracteres. Define archivos relativos y dependencias sin ciclos. No ejecutes pruebas, comandos de aprobación, compras ni implementaciones. {extra} Ejemplo de formato, reemplaza el contenido con el plan acordado: {}",template(p.kind))
}

fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

pub fn candidate(p: &Project) -> bool {
    fs::symlink_metadata(p.root.join(FILE)).is_ok()
}

pub fn ready(p: &Project) -> bool {
    if p.kind == Kind::Sdd && !candidate(p) {
        return p
            .board()
            .is_ok_and(|rows| !rows.is_empty() && read::board(&rows).is_ok());
    }
    Preview::load(p).is_ok_and(|v| v.applied)
}

pub fn approved(p: &Project) -> bool {
    p.kind == Kind::Roblox && Preview::load(p).is_ok_and(|v| v.approved)
}

struct Preview {
    plan: Value,
    digest: String,
    original: Vec<u8>,
    added: Vec<Value>,
    applied: bool,
    approved: bool,
}

impl Preview {
    fn load(p: &Project) -> Result<Self> {
        // A project created with new --plan already has a native proposal.
        let source = if p.kind == Kind::Roblox
            && !candidate(p)
            && p.root.join("game.plan.lock.json").is_file()
        {
            "game.plan.json"
        } else {
            FILE
        };
        let plan = read::parse(&read::bytes(&p.root.join(source))?, source)?;
        let features = read::plan(&plan, p.kind)?;
        let digest = hash(&serde_json::to_vec(&plan)?);
        let original = read::bytes(&p.root.join(BOARD))?;
        let mut board = read::parse(&original, BOARD)?;
        let rows = board
            .as_array_mut()
            .context("El tablero debe contener una lista de tareas")?;
        let mut id = read::board(rows)?;
        let original_len = rows.len();
        let mut added = vec![];
        let game = p.kind == Kind::Roblox;
        if game {
            ensure!(
                features.len() >= original_len,
                "Mantén las tareas existentes de Roblox en el mismo orden"
            );
        }
        for (i, f) in features.iter().enumerate() {
            let cases = f["criteria"].as_array().unwrap();
            let mut next = json!({"name":f["slug"],"description":f["goal"],"files_affected":f["files"],"depends_on":f["depends_on"],
                "acceptance_criteria":cases.iter().map(|c|&c["accept"]).collect::<Vec<_>>()});
            if game {
                next["external_id"] = json!(format!("RBX-{:03}", i + 1));
                next["id"] = json!(i + 1);
            } else {
                next["proposed_tests"] =
                    json!(cases.iter().map(|c| &c["test"]).collect::<Vec<_>>());
            }
            if let Some(existing) = rows.iter().find(|row| row["name"] == f["slug"]) {
                ensure!(
                    !game || rows[i]["name"] == f["slug"],
                    "Conserva el orden de las tareas existentes del juego"
                );
                ensure!(next.as_object().unwrap().iter().all(|(k,v)|&existing[k]==v),"La tarea {} ya existe con otras decisiones. Conserva su contenido o crea una nueva tarea con otro slug",f["slug"]);
                continue;
            }
            ensure!(
                !game || i >= original_len,
                "Conserva primero las tareas existentes de Roblox"
            );
            id += 1;
            next["id"] = json!(id);
            next["priority"] = json!("P1");
            next["status"] = json!("pending");
            rows.push(next.clone());
            added.push(next);
        }
        read::board(rows)?;
        let (applied, approved) = if game {
            roblox::state(p, &plan, &digest, original_len)?
        } else {
            (added.is_empty(), false)
        };
        if !applied {
            ensure!(
                !rows.iter().any(|r| r["status"] == "in_progress"),
                "Termina o pausa las tareas en curso antes de aplicar el plan"
            );
        }
        Ok(Self {
            plan,
            digest,
            original,
            added,
            applied,
            approved,
        })
    }

    fn show(&self, p: &Project) {
        println!(
            "{} · {} · {} tareas nuevas",
            self.plan["name"].as_str().unwrap(),
            p.kind.label(),
            self.added.len()
        );
        for key in [
            "genre",
            "vision",
            "audience",
            "loop",
            "rules",
            "controls",
            "multiplayer",
            "persistence",
            "art",
            "performance",
            "scope",
            "completion",
            "risks",
        ] {
            if let Some(value) = self.plan[key].as_str() {
                println!("  {key} · {value}");
            }
        }
        for f in self.plan["features"].as_array().unwrap() {
            let label = if self.added.iter().any(|v| v["name"] == f["slug"]) {
                "Nueva"
            } else {
                "Conservada"
            };
            println!(
                "\n{label} · {} · {}",
                f["slug"].as_str().unwrap(),
                f["goal"].as_str().unwrap()
            );
            println!(
                "  Archivos {} · Dependencias {}",
                f["files"], f["depends_on"]
            );
            for case in f["criteria"].as_array().unwrap() {
                println!(
                    "  Aceptación · {}\n  Prueba · {}",
                    case["accept"].as_str().unwrap(),
                    case["test"].as_str().unwrap()
                );
            }
        }
    }

    fn next(&self, p: &Project) {
        if !self.applied {
            println!(
                "\nVista previa local. Para revisar y aplicar ejecuta harness roadmap --apply."
            );
        } else if p.kind == Kind::Roblox && !self.approved {
            println!("\nPlan aplicado. Revisa game.plan.json, docs y specs. Si aceptas el diseño, ejecuta personalmente harness roadmap --approve {}",self.digest);
        } else {
            println!("\nPlan aplicado. Abre harness y pulsa Espacio para elegir una tarea. Revisa cada especificación antes de autorizar su implementación.");
        }
    }

    fn apply_sdd(&self, p: &Project) -> Result<()> {
        let dir = journal::directory(p)?;
        fs::create_dir_all(&dir)?;
        ensure!(
            fs::symlink_metadata(&dir)?.is_dir() && !dir.canonicalize()?.starts_with(&p.root),
            "Usa un directorio de estado privado fuera del proyecto"
        );
        let lock = fs::File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(dir.join("roadmap.lock"))?;
        lock.try_lock().context("Ya se está aplicando otro plan")?;
        // Append before the last bracket. Keep unknown fields, numeric literals
        // and formatting of every existing task intact.
        let end = self
            .original
            .iter()
            .rposition(|c| *c == b']')
            .context("Tablero sin cierre")?;
        let mut data = self.original[..end].to_vec();
        if !data
            .iter()
            .rev()
            .find(|b| !b.is_ascii_whitespace())
            .is_some_and(|b| *b == b'[')
        {
            data.push(b',');
        }
        let extra = serde_json::to_vec_pretty(&self.added)?;
        data.extend_from_slice(&extra[1..]);
        data.push(b'\n');
        ensure!(
            data.len() <= 8 * 1024 * 1024,
            "El tablero resultante supera los 8 MiB"
        );
        let board = p.root.join(BOARD);
        let mut tmp = tempfile::NamedTempFile::new_in(&p.root)?;
        tmp.write_all(&data)?;
        tmp.as_file()
            .set_permissions(fs::metadata(&board)?.permissions())?;
        tmp.as_file().sync_all()?;
        let current = Self::load(p)?;
        ensure!(
            self.original == current.original && self.plan == current.plan,
            "Cambió el plan o el tablero. Revisa de nuevo la propuesta"
        );
        let backup = dir.join(format!("board-{}.json", hash(&self.original)));
        if !backup.try_exists()? {
            let mut saved = tempfile::NamedTempFile::new_in(&dir)?;
            saved.write_all(&self.original)?;
            saved.as_file().sync_all()?;
            saved.persist_noclobber(&backup)?;
        }
        ensure!(
            read::bytes(&backup)? == self.original && read::bytes(&board)? == self.original,
            "Cambió el tablero o el respaldo"
        );
        tmp.persist(board)?;
        Ok(())
    }

    fn apply(&mut self, p: &Project, yes: bool) -> Result<()> {
        if self.applied {
            return Ok(());
        }
        let confirm=match p.kind {
            Kind::Sdd=>"¿Añadir estas tareas como pendientes y guardar un respaldo fuera del proyecto?",
            Kind::Roblox=>"¿Confías en el proyecto y quieres ejecutar su revisión del diseño y aplicar los borradores? No se aprobará el juego.",
        };
        if !yes && !install::confirm(confirm)? {
            return Ok(());
        }
        match p.kind {
            Kind::Sdd => self.apply_sdd(p)?,
            Kind::Roblox => roblox::apply(p, self)?,
        }
        let result = Self::load(p)?;
        ensure!(
            result.applied && self.digest == result.digest,
            "Revisa el resultado. El tablero no coincide con el plan presentado"
        );
        *self = result;
        Ok(())
    }
}

pub fn wizard(p: &Project) -> Result<i32> {
    let mut preview = Preview::load(p)?;
    preview.show(p);
    preview.apply(p, false)?;
    if p.kind == Kind::Roblox && preview.applied && !preview.approved {
        println!("\nRevisa game.plan.json y los borradores de specs antes de decidir. Puedes volver más tarde. Huella del diseño · {}",preview.digest);
        if install::confirm("¿Apruebas personalmente este diseño de Roblox y autorizas que el script del proyecto registre tu decisión? Las especificaciones siguen pendientes.")? {
            roblox::approve(p,&preview.digest)?;
            preview=Preview::load(p)?;
        }
    }
    preview.next(p);
    Ok(0)
}

pub fn run(p: &Project, opts: Options) -> Result<i32> {
    if opts.example {
        println!("{}", example(p));
        return Ok(0);
    }
    let mut v = Preview::load(p)?;
    let proposed = v
        .added
        .iter()
        .map(|r| r["name"].clone())
        .collect::<Vec<_>>();
    if !opts.json {
        v.show(p);
    }
    if let Some(ref wanted) = opts.approve {
        ensure!(
            p.kind == Kind::Roblox && v.applied && *wanted == v.digest,
            "La aprobación requiere un diseño Roblox aplicado y su huella exacta"
        );
        if !v.approved {
            roblox::approve(p, wanted)?;
            v = Preview::load(p)?;
        }
    } else if opts.apply {
        v.apply(p, opts.yes)?;
    }
    if opts.json {
        println!(
            "{}",
            json!({"adapter":p.kind.label(),"plan":v.plan,"digest":v.digest,"applied":v.applied,"approved":v.approved,"new":proposed})
        );
    } else {
        v.next(p);
    }
    Ok(0)
}
