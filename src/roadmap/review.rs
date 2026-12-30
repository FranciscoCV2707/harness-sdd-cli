//! Review one task in a terminal. The user signs the actual requirements
//! document in an editor. This command never fills an approval field.
use super::*;
use std::{
    io::IsTerminal,
    path::{Path, PathBuf},
    process::Command,
};

pub(super) const DOCUMENTS: [&str; 4] = [
    "requirements.md",
    "design.md",
    "tasks.md",
    "traceability.md",
];

pub(super) fn local(path: &Path, dir: bool) -> Result<()> {
    let m = fs::symlink_metadata(path)?;
    ensure!(
        if dir { m.is_dir() } else { m.is_file() },
        "No se permiten enlaces en una especificación"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "No se permiten rutas redirigidas"
        );
    }
    Ok(())
}

pub(super) fn documents(p: &Project, slug: &str) -> Result<Vec<String>> {
    let base = p.root.join("specs");
    let folder = base.join(slug);
    local(&base, true)?;
    local(&folder, true)?;
    let mut output = vec![];
    for name in DOCUMENTS {
        let path = folder.join(name);
        local(&path, false).with_context(|| format!("Revisa specs/{slug}/{name}"))?;
        let bytes = read::bytes(&path)?;
        let body = String::from_utf8(bytes)?;
        ensure!(
            !body.trim().is_empty(),
            "Falta contenido en specs/{slug}/{name}"
        );
        output.push(body);
    }
    Ok(output)
}

fn header<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let mut lines = text.lines();
    if lines.next()? != "---" {
        return None;
    }
    let mut found = None;
    for line in lines {
        if line == "---" {
            return found;
        }
        if let Some(s) = line.strip_prefix(name) {
            if found.is_some() {
                return None;
            }
            found = Some(s.split('#').next()?.trim());
        }
    }
    None
}

pub(super) fn status(text: &str) -> Option<&str> {
    header(text, "status:")
}

pub(super) fn signed(text: &str) -> bool {
    text.lines()
        .filter(|line| {
            let Some(mark) = line
                .trim_start()
                .strip_prefix("- [x] ")
                .or_else(|| line.trim_start().strip_prefix("- [X] "))
            else {
                return false;
            };
            let Some(date) = mark
                .strip_prefix("Aprobado por humano (fecha: ")
                .and_then(|d| d.split_once(')'))
                .map(|p| p.0)
            else {
                return false;
            };
            if date.len() != 10
                || !date.bytes().enumerate().all(|(i, c)| {
                    if i == 4 || i == 7 {
                        c == b'-'
                    } else {
                        c.is_ascii_digit()
                    }
                })
            {
                return false;
            }
            let year = date[..4].parse::<u32>().unwrap_or(0);
            let month = date[5..7].parse::<u32>().unwrap_or(0);
            let day = date[8..].parse::<u32>().unwrap_or(0);
            let leap =
                year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
            let limit = match month {
                2 if leap => 29,
                2 => 28,
                4 | 6 | 9 | 11 => 30,
                1..=12 => 31,
                _ => 0,
            };
            year > 0 && day > 0 && day <= limit
        })
        .count()
        == 1
}

// The order follows AGENTS.md in the SDD template. Even a decision
// to skip visual design or keep a stack belongs to the person.
const DECISIONS: [(&str, &str, &[&str]); 3] = [
    ("product", "Define el producto y su público. El responsable decide si acepta la propuesta o prefiere omitirla.", &["approved", "skipped"]),
    ("stack", "Revisa el lenguaje y las herramientas. Puedes aceptar la propuesta, conservar la tecnología actual o acordar una migración.", &["approved", "kept", "migrating"]),
    ("visual-direction", "Revisa la interfaz. Si el proyecto no tiene interfaz, registra not-applicable y explica por qué.", &["approved", "skipped", "not-applicable"]),
];

pub(super) fn decisions(p: &Project, interactive: bool) -> Result<Vec<Vec<u8>>> {
    let docs = p.root.join("docs");
    local(&docs, true)?;
    let mut result = Vec::new();
    for (name, hint, allowed) in DECISIONS {
        let path = docs.join(format!("{name}.md"));
        let read = || -> Result<_> {
            local(&path, false).with_context(|| format!("Revisa docs/{name}.md"))?;
            let bytes = read::bytes(&path)?;
            let text = std::str::from_utf8(&bytes)?;
            ensure!(
                name == "stack" || header(text, "harness:") == Some(name),
                "Comprueba la marca del harness en docs/{name}.md"
            );
            let ok = status(text).is_some_and(|s| allowed.contains(&s)) && signed(text);
            Ok((bytes, ok))
        };
        let (mut bytes, mut ok) = read()?;
        if interactive && !ok {
            println!(
                "\nAntes de la primera especificación · {}\n{hint}",
                project::native(&path).display()
            );
            println!("Pide a tu IA que prepare este documento si sigue vacío. Revísalo tú, decide el valor de status ({}) y completa la casilla de aprobación con la fecha real. Guarda el archivo.", allowed.join(" / "));
            #[cfg(windows)]
            editor(&path)?;
            if install::confirm("¿Ya guardaste la decisión y quieres comprobar el archivo?")? {
                (bytes, ok) = read()?;
            }
        }
        ensure!(
            ok,
            "Falta tu decisión en docs/{name}.md. Cuando esté lista vuelve a harness review"
        );
        result.push(bytes);
    }
    Ok(result)
}

pub(super) fn validate(p: &Project, slug: &str) -> Result<()> {
    native_gate(p, slug, "spec_ready")
}

// "batch" validates specifications before any implementation is scheduled.
// The regular gate, including dependency checks, runs again before dispatch.
pub(super) fn native_gate(p: &Project, slug: &str, stage: &str) -> Result<()> {
    let mut command = match p.kind {
        Kind::Sdd => {
            let mut bash = project::shell();
            bash.args([
                "scripts/validate-feature-gates",
                slug,
                if stage == "batch" {
                    "spec_ready"
                } else {
                    stage
                },
            ]);
            bash
        }
        Kind::Roblox => {
            let mut python = Command::new(p.command().get_program());
            // Reuse the template's date, approval, dependency and plan checks.
            python.args([
                "-I",
                "-B",
                "-X",
                "utf8",
                "-c",
                r#"import sys
from pathlib import Path
root = Path.cwd()
sys.path.insert(0, str(root))
from tools.rbx import gameplan, quality
board = quality.backlog()
row = next(r for r in board if r['name']==sys.argv[1])
if row['status'] not in ('pending', 'spec_ready'):
    raise ValueError('La tarea ya no se puede habilitar')
row['status'] = 'spec_ready'
if sys.argv[2] == "batch":
    gameplan.require(root)
    quality.validate_approval(root / "specs" / sys.argv[1] / "requirements.md")
else:
    gameplan.require(root, row)
if sys.argv[2] == "done":
    row["status"] = "done"
    gameplan.verify_done(root, board, quality.plan())
quality.verify_graph(board)"#,
                slug,
                stage,
            ]);
            python
        }
    };
    project::local(&mut command)
        .current_dir(project::native(&p.root))
        .stdin(std::process::Stdio::null());
    ensure!(
        project::execute(&mut command)? == 0,
        "La validación nativa falló. Corrige la revisión y repite harness review"
    );
    Ok(())
}

pub(super) fn ask(message: &str) -> Result<String> {
    print!("{message} ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

#[cfg(windows)]
fn editor(path: &Path) -> Result<()> {
    if install::confirm(
        "¿Abrir el archivo en Bloc de notas para que puedas revisarlo y editarlo tú?",
    )? {
        let root = PathBuf::from(std::env::var_os("SystemRoot").context("Falta SystemRoot")?);
        ensure!(root.is_absolute(), "SystemRoot no válido");
        project::local(&mut Command::new(root.join(r"System32\notepad.exe")))
            .arg(project::native(path))
            .spawn()
            .context("No se pudo abrir Bloc de notas. Usa tu editor y repite harness review")?;
    }
    Ok(())
}

pub(super) struct GameLock(PathBuf);
impl Drop for GameLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

// Keep all other bytes untouched, even for custom numeric fields
// outside the precision of serde_json::Number.
fn enable(original: &[u8], slug: &str) -> Result<Vec<u8>> {
    transition_rows(original, &BTreeSet::from([slug]), "pending", "spec_ready")
}

pub(super) fn transition_rows(
    original: &[u8],
    slugs: &BTreeSet<&str>,
    from: &str,
    to: &str,
) -> Result<Vec<u8>> {
    use serde_json::value::RawValue;
    use std::collections::BTreeMap;
    let mut data = read::parse(original, BOARD)?;
    let rows = data.as_array_mut().context("Revisa el tablero")?;
    read::board(rows)?;
    let raw: Vec<BTreeMap<String, &RawValue>> =
        serde_json::from_slice(original.strip_prefix(b"\xef\xbb\xbf").unwrap_or(original))?;
    let mut updated = original.to_vec();
    let mut changed = 0;
    for (row, value) in rows.iter_mut().zip(raw).rev() {
        let name = row["name"].as_str().context("Tarea sin nombre")?;
        if !slugs.contains(name) {
            continue;
        }
        ensure!(row["status"] == from, "Cambió el estado de {name}");
        row["status"] = json!(to);
        let status = value["status"].get();
        let start = status.as_ptr() as usize - original.as_ptr() as usize;
        updated.splice(start..start + status.len(), serde_json::to_vec(to)?);
        changed += 1;
    }
    ensure!(changed == slugs.len(), "Falta una de las tareas revisadas");
    ensure!(
        read::parse(&updated, BOARD)? == data,
        "No se pudo preparar la transición de la tarea"
    );
    Ok(updated)
}

pub(super) fn game_lock(p: &Project) -> Result<Option<GameLock>> {
    Ok(if p.kind == Kind::Roblox {
        let path = p.root.join(".task-write.lock");
        fs::File::create_new(&path)
            .context("Otra operación está actualizando el juego. Espera y vuelve a revisar")?;
        Some(GameLock(path))
    } else {
        None
    })
}

fn transition(
    p: &Project,
    slug: &str,
    original: &[u8],
    docs: &[String],
    before: &[Vec<u8>],
) -> Result<()> {
    let _lock = game_lock(p)?;
    let updated = enable(original, slug)?;
    validate(p, slug)?;
    save_board(p, original, &updated, || unchanged(p, slug, docs, before))
}

pub(super) fn requirements(text: &str) -> Result<()> {
    ensure!(
        status(text) == Some("approved") && signed(text),
        "Revisa el encabezado y la casilla con fecha en requirements.md"
    );
    ensure!(
        text.lines().any(|line| line
            .trim_start()
            .strip_prefix(['-', '*'])
            .and_then(|s| s.trim_start().strip_prefix("**R"))
            .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()))),
        "Faltan requisitos medibles. Define requisitos numerados como R1 en requirements.md"
    );
    Ok(())
}

pub(super) fn blocked(task: &Value, rows: &[Value]) -> bool {
    task["depends_on"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|dep| {
            !rows
                .iter()
                .any(|r| r["name"] == *dep && r["status"] == "done")
        })
}

fn unchanged(p: &Project, slug: &str, docs: &[String], before: &[Vec<u8>]) -> Result<()> {
    ensure!(
        documents(p, slug)? == docs,
        "Cambió la especificación. Revísala de nuevo"
    );
    if p.kind == Kind::Sdd {
        ensure!(
            decisions(p, false)? == before,
            "Cambiaron las decisiones de diseño. Revisa de nuevo"
        );
    } else {
        ensure!(
            approved(p),
            "El plan del juego ya no tiene la aprobación requerida"
        );
    }
    Ok(())
}

/// Called after confirming trust in this folder. The board alone is never
/// evidence of an approval. Recheck the native gates before starting a client.
pub fn verify_ready(p: &Project, slug: &str) -> Result<()> {
    let slug = crate::team::id(slug)?;
    let original = read::bytes(&p.root.join(BOARD))?;
    let data = read::parse(&original, BOARD)?;
    let rows = data.as_array().context("Revisa el tablero")?;
    read::board(rows)?;
    let task = rows
        .iter()
        .find(|r| r["name"] == slug && r["status"] == "spec_ready")
        .context("La tarea necesita una especificación aprobada. Usa harness review")?;
    ensure!(
        !blocked(task, rows),
        "Primero termina las dependencias de esta tarea"
    );
    ensure!(
        !rows.iter().any(|r| r["status"] == "in_progress"),
        "Ya hay otra tarea en curso"
    );
    let docs =
        documents(p, slug).with_context(|| format!("Comprueba los documentos en specs/{slug}/"))?;
    requirements(&docs[0])?;
    let before = if p.kind == Kind::Sdd {
        decisions(p, false)?
    } else {
        ensure!(
            approved(p),
            "Primero revisa el diseño del juego con harness roadmap"
        );
        Vec::new()
    };
    validate(p, slug)?;
    unchanged(p, slug, &docs, &before)?;
    ensure!(
        read::bytes(&p.root.join(BOARD))? == original,
        "Cambió el tablero durante la revisión"
    );
    Ok(())
}

pub fn review(p: &Project) -> Result<i32> {
    let original = read::bytes(&p.root.join(BOARD))?;
    let data = read::parse(&original, BOARD)?;
    let rows = data.as_array().context("Revisa el tablero")?;
    read::board(rows)?;
    let pending: Vec<_> = rows.iter().filter(|r| r["status"] == "pending").collect();
    if pending.is_empty() {
        println!("No hay tareas pendientes de autorización. Revisa harness board o importa el primer plan con harness roadmap.");
        return Ok(0);
    }
    println!("Revisión humana · elige una tarea para leer sus documentos.");
    for (i, row) in pending.iter().enumerate() {
        println!(
            "  {}  {}  ·  {}",
            i + 1,
            row["name"].as_str().unwrap(),
            project::clean(row["description"].as_str().unwrap_or(""))
        );
    }
    if !(io::stdin().is_terminal() && io::stdout().is_terminal() && io::stderr().is_terminal()) {
        println!("Ejecuta harness review desde una terminal interactiva. Solo tú puedes registrar una aprobación en specs/<tarea>/requirements.md.");
        return Ok(0);
    }
    let selection = ask("Número de tarea o Intro para volver")?;
    if selection.is_empty() {
        return Ok(0);
    }
    let index = selection
        .parse::<usize>()?
        .checked_sub(1)
        .context("Elige una tarea de la lista")?;
    let task = pending.get(index).context("La tarea no está en la lista")?;
    let slug = crate::team::id(task["name"].as_str().unwrap())?;
    let path = p.root.join("specs").join(slug).join("requirements.md");
    let show = |docs: &[String]| {
        for (name, body) in DOCUMENTS.iter().zip(docs) {
            println!("\n── specs/{slug}/{name} ──");
            for line in body.lines() {
                println!("{}", project::clean(line));
            }
        }
    };
    if !path.try_exists()? {
        if p.kind == Kind::Sdd {
            // The SDD template requires these decisions before the first spec.
            decisions(p, true)?;
        }
        let id = if p.kind == Kind::Roblox {
            task["external_id"].as_str().unwrap_or(slug)
        } else {
            slug
        };
        println!("Falta specs/{slug}/requirements.md. Prepara el encargo con harness brief {}. Sigue primero las decisiones de producto y diseño de AGENTS.md. Pide a tu IA que redacte requisitos, diseño, pruebas y trazabilidad en specs/{slug}/ sin firmar ni implementar. Después vuelve a harness review.",project::clean(id));
        return Ok(0);
    }
    let mut docs = documents(p, slug)?;
    show(&docs);
    if blocked(task, rows) {
        println!(
            "Primero termina las dependencias de esta tarea · {}",
            task["depends_on"]
        );
        return Ok(0);
    }
    let before = if p.kind == Kind::Sdd {
        println!("SDD comprueba el producto y la aprobación humana. Si configuraste APPROVERS se exige también un commit firmado por un responsable.");
        decisions(p, true)?
    } else {
        ensure!(
            approved(p),
            "Antes de autorizar una tarea revisa y aprueba el diseño con harness roadmap"
        );
        Vec::new()
    };
    if status(&docs[0]) != Some("approved") || !signed(&docs[0]) {
        println!("\nSi aceptas los requisitos, edita tú el archivo {}. Cambia el estado del encabezado a status: approved y completa la línea - [x] Aprobado por humano (fecha: AAAA-MM-DD) con la fecha real. Guarda los cambios.",project::native(&path).display());
        #[cfg(windows)]
        editor(&path)?;
        if !install::confirm("¿Ya guardaste la decisión y quieres volver a leer los documentos?")?
        {
            return Ok(0);
        }
        docs = documents(p, slug)?;
        show(&docs);
    }
    requirements(&docs[0])?;
    println!("\nEl proyecto ejecutará sus controles y, si pasan, la CLI cambiará solo esta tarea de pending a spec_ready. No se iniciará un agente.");
    let phrase = format!("HABILITAR {slug}");
    if ask(&format!(
        "Si tú revisaste la tarea y confías en el proyecto, escribe {phrase}. Intro cancela."
    ))? != phrase
    {
        println!("El tablero se conserva sin cambios.");
        return Ok(0);
    }
    transition(p, slug, &original, &docs, &before)?;
    println!("Tarea preparada · {slug}. En el asistente elige Trabajar en una tarea y después Programar.");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_requires_one_date_and_an_unambiguous_header() {
        let line = "- [X] Aprobado por humano (fecha: 2024-02-29)";
        assert!(signed(line));
        assert!(!signed(&line.replace("2024", "2025")));
        assert!(!signed(&line.replace("-02-", "-13-")));
        assert!(!signed(&line.replace("[X]", "[ ]")));
        assert!(!signed(&format!("{line}\n{line}")));
        assert_eq!(
            status("---\r\nstatus: approved # prueba\r\n---\r\n"),
            Some("approved")
        );
        assert_eq!(status("---\nstatus: approved\nstatus: draft\n---\n"), None);
        assert_eq!(status("# Document\nstatus: approved\n"), None);
        assert_ne!(
            status("---\nstatus: approved invalid\n---\n"),
            Some("approved")
        );
    }

    #[test]
    fn update_replaces_one_status_preserving_other_bytes() {
        let sample = r#"[ {"name":"a","id":1,"status":"pending","custom":9000000000000000000000000},
        { "name": "b", "id": 2, "description":"pending", "statu\u0073": "pend\u0069ng"} ]"#;
        let expected = sample.replace(r#"pend\u0069ng"#, "spec_ready");
        let updated = enable(sample.as_bytes(), "b").unwrap();
        assert_eq!(updated, expected.as_bytes());
        assert!(enable(&updated, "b").is_err());
    }

    #[test]
    fn spec_ready_alone_does_not_grant_authorization() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let folder = root.join("specs/primera");
        fs::create_dir_all(&folder)?;
        for name in DOCUMENTS {
            fs::write(folder.join(name), "Propuesta pendiente\n")?;
        }
        let original = r#"[{"id":1,"name":"primera","status":"spec_ready"}]"#;
        fs::write(root.join(BOARD), original)?;
        for kind in [Kind::Sdd, Kind::Roblox] {
            let project = Project {
                root: root.to_owned(),
                kind,
                power: None,
            };
            let err = verify_ready(&project, "primera").unwrap_err();
            assert!(err.to_string().contains("casilla con fecha"));
            assert!(verify_ready(&project, "../primera").is_err());
            assert_eq!(fs::read_to_string(root.join(BOARD))?, original);
        }
        Ok(())
    }
}
