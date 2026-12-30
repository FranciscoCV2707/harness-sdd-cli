//! An interactive human decision covers one exact set of reviewed specifications.
//! Store permission outside Git so a cloned project cannot grant itself access.
//! A task can be approved with pending prerequisites, but cannot run yet.
use super::review::{self, DOCUMENTS};
use super::*;
use std::{
    io::IsTerminal,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const RECORD: &str = "autonomy-approval.json";

pub fn ready_to_draft(p: &Project) -> Result<()> {
    ensure!(ready(p), "Primero revisa y aplica el plan");
    if p.kind == Kind::Sdd {
        review::decisions(p, false)?;
    } else {
        ensure!(
            approved(p),
            "Primero aprueba el diseño del juego con harness roadmap"
        );
    }
    Ok(())
}

fn rows(p: &Project) -> Result<(Vec<u8>, Vec<Value>)> {
    let original = read::bytes(&p.root.join(BOARD))?;
    let data = read::parse(&original, BOARD)?;
    let mut list = data.as_array().context("Revisa el tablero")?.clone();
    read::board(&list)?;
    // Prevent two task slugs from pointing to one specification on Windows/macOS.
    let mut names = BTreeSet::new();
    for row in &mut list {
        let slug = crate::team::id(row["name"].as_str().unwrap_or_default())?;
        ensure!(
            names.insert(slug.to_ascii_lowercase()),
            "Hay tareas con nombres equivalentes"
        );
    }
    Ok((original, list))
}

fn task<'a>(rows: &'a [Value], id: &str) -> Result<&'a Value> {
    crate::team::id(id)?;
    rows.iter()
        .find(|row| row["name"] == id)
        .with_context(|| format!("No se encuentra la tarea {id}"))
}

fn optional(p: &Project, name: &str) -> Result<Option<String>> {
    let path = p.root.join(name);
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => {
            review::local(&path, false)?;
            Ok(Some(hash(&read::bytes(&path)?)))
        }
    }
}

// The digest binds the actual project, plan and configuration. Transient
// statuses, test evidence and task checklists are deliberately not inputs.
fn context(p: &Project) -> Result<String> {
    ready_to_draft(p)?;
    let mut inputs = json!({"schema":2,"project":p.description(),"plan":optional(p,FILE)?,"instructions":optional(p,"AGENTS.md")?});
    if p.kind == Kind::Sdd {
        inputs["decisions"] = json!(review::decisions(p, false)?
            .iter()
            .map(|d| hash(d))
            .collect::<Vec<_>>());
        inputs["config"] = json!(optional(p, "init.config.sh")?);
    } else {
        for name in [
            "game.plan.json",
            "game.plan.lock.json",
            "game.approval.json",
        ] {
            inputs[name] = json!(optional(p, name)?);
        }
        let mut config = read::parse(&read::bytes(&p.root.join("rbx.json"))?, "rbx.json")?;
        // Workers may register Luau cases. The plan and approval are immutable.
        config
            .as_object_mut()
            .context("Revisa rbx.json")?
            .remove("tests");
        inputs["config"] = config;
    }
    Ok(hash(&serde_json::to_vec(&inputs)?))
}

fn fingerprint(context: &str, row: &Value, docs: &[String]) -> Result<String> {
    let mut row = row.clone();
    row.as_object_mut()
        .context("Falta la tarea")?
        .remove("status");
    Ok(hash(&serde_json::to_vec(&(
        context,
        row,
        hash(docs[0].as_bytes()),
        hash(docs[1].as_bytes()),
    ))?))
}

pub fn scope(p: &Project, id: &str) -> Result<String> {
    let (_, list) = rows(p)?;
    let row = task(&list, id)?;
    fingerprint(&context(p)?, row, &review::documents(p, id)?)
}

fn record_path(p: &Project) -> Result<PathBuf> {
    let dir = journal::directory(p)?;
    if dir.try_exists()? {
        review::local(&dir, true)?;
        ensure!(
            !dir.canonicalize()?.starts_with(&p.root),
            "Guarda el permiso fuera del proyecto"
        );
    }
    Ok(dir.join(RECORD))
}

fn record(p: &Project) -> Result<Option<Value>> {
    let path = record_path(p)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    review::local(&path, false)?;
    let value = read::parse(&read::bytes(&path)?, RECORD)?;
    ensure!(
        value["schema"] == 1 && value["project"] == p.description() && value["tasks"].is_object(),
        "Permiso local inválido o de otro proyecto"
    );
    Ok(Some(value))
}

pub fn covered(p: &Project, id: &str) -> Result<bool> {
    crate::team::id(id)?;
    let Some(record) = record(p)? else {
        return Ok(false);
    };
    let Some(expected) = record["tasks"][id].as_str() else {
        return Ok(false);
    };
    let (_, list) = rows(p)?;
    let row = task(&list, id)?;
    Ok(row["status"] == "spec_ready" && scope(p, id)? == expected)
}

pub fn authorized(p: &Project, id: &str) -> Result<()> {
    ensure!(
        covered(p, id)?,
        "Sin autorización vigente para {id}. Revisa harness auto approve"
    );
    let (before, list) = rows(p)?;
    let row = task(&list, id)?;
    ensure!(!review::blocked(row, &list), "Faltan dependencias de {id}");
    let docs = review::documents(p, id)?;
    review::requirements(&docs[0])?;
    review::native_gate(p, id, "in_progress")?;
    ensure!(
        read::bytes(&p.root.join(BOARD))? == before && covered(p, id)?,
        "Cambió la autorización mientras se validaba {id}"
    );
    Ok(())
}

struct Selection {
    row: Value,
    docs: Vec<String>,
    slug: String,
}

fn selections(rows: &[Value], ids: &[String]) -> Result<Vec<String>> {
    let mut seen = BTreeSet::new();
    for id in ids {
        let row = task(rows, id)?;
        ensure!(
            matches!(row["status"].as_str(), Some("pending" | "spec_ready")),
            "Solo se autorizan tareas pendientes o con especificación lista"
        );
        ensure!(seen.insert(id), "Tarea repetida en la selección");
    }
    let result = rows
        .iter()
        .filter(|r| matches!(r["status"].as_str(), Some("pending" | "spec_ready")))
        .filter_map(|r| r["name"].as_str())
        .filter(|name| ids.is_empty() || seen.iter().any(|n| n.as_str() == *name))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    ensure!(!result.is_empty(), "Sin tareas por autorizar");
    Ok(result)
}

fn render(label: &str, doc: &str) {
    println!("\n── {label} ──");
    for line in doc.lines() {
        println!("{}", project::clean(line));
    }
}

fn digest(context: &str, items: &[Selection]) -> Result<String> {
    let snapshot = items
        .iter()
        .map(|item| {
            (
                &item.row,
                item.docs
                    .iter()
                    .map(|text| hash(text.as_bytes()))
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Vec<_>>();
    Ok(hash(&serde_json::to_vec(&(context, snapshot))?))
}

fn date_reply(answer: &str, short: &str) -> Result<String> {
    let message = format!("AUTORIZAR {short} ");
    let date = answer
        .strip_prefix(&message)
        .context("La frase o la huella no coincide. Vuelve a revisar el lote")?;
    ensure!(
        date.len() == 10 && review::signed(&format!("- [x] Aprobado por humano (fecha: {date})")),
        "Escribe una fecha válida en formato AAAA-MM-DD"
    );
    Ok(date.to_owned())
}

// Only process a single, visible draft field. No actor may fabricate a date,
// resolve an undecided criterion, or overwrite an earlier human decision.
fn edit(old: &str, date: &str, digest: &str) -> Result<String> {
    if review::status(old) == Some("approved") {
        review::requirements(old)?;
        return Ok(old.to_owned());
    }
    ensure!(
        review::status(old) == Some("draft"),
        "El documento debe estar en estado draft o aprobado por ti"
    );
    let blank = "- [ ] Aprobado por humano (fecha: ____-__-__)";
    ensure!(
        old.lines()
            .filter(|l| l.contains("Aprobado por humano"))
            .count()
            == 1
            && old.lines().any(|l| l.starts_with(blank)),
        "Se requiere una única casilla de aprobación sin marcar y sin fecha"
    );
    let mut text = String::new();
    let mut header = true;
    for (i, line) in old.split_inclusive('\n').enumerate() {
        if i > 0 && line.trim_end() == "---" {
            header = false;
        }
        if header && line.starts_with("status:") {
            text.push_str(&line.replacen("draft", "approved", 1));
        } else if !header && line.starts_with(blank) {
            text.push_str(&line.replacen(
                blank,
                &format!("- [x] Aprobado por humano (fecha: {date}) · lote {digest}"),
                1,
            ));
        } else {
            text.push_str(line);
        }
    }
    review::requirements(&text)?;
    Ok(text)
}

fn replace(path: &Path, old: &[u8], new: &[u8]) -> Result<()> {
    let mut temp =
        tempfile::NamedTempFile::new_in(path.parent().context("Carpeta de destino no válida")?)?;
    temp.write_all(new)?;
    temp.as_file()
        .set_permissions(path.symlink_metadata()?.permissions())?;
    temp.as_file().sync_all()?;
    review::local(path, false)?;
    ensure!(
        read::bytes(path)? == old,
        "El archivo cambió durante la operación · {}",
        project::native(path).display()
    );
    temp.persist(path)?;
    Ok(())
}

struct Edit {
    path: PathBuf,
    previous: String,
    next: String,
}

impl Edit {
    fn apply(&self) -> Result<()> {
        replace(&self.path, self.previous.as_bytes(), self.next.as_bytes())
    }
    fn undo(&self) -> Result<()> {
        replace(&self.path, self.next.as_bytes(), self.previous.as_bytes())
    }
}

/// SDD checks this counter during every full run. Keep the rest of the
/// operator's status report byte-for-byte, including custom notes and CRLF.
pub(crate) fn status_text(text: &str, rows: &[Value]) -> Result<String> {
    let done = rows.iter().filter(|row| row["status"] == "done").count();
    let key = "Features completadas**:";
    let (prefix, rest) = text
        .split_once(key)
        .context("Falta la línea de Features completadas en STATUS.md")?;
    ensure!(!rest.contains(key), "Hay contadores repetidos en STATUS.md");
    let count = rest.trim_start_matches([' ', '\t']);
    let space = &rest[..rest.len() - count.len()];
    let (old, remaining) = count
        .split_once('/')
        .context("Revisa el contador de STATUS.md")?;
    let tail = remaining.trim_start_matches(|c: char| c.is_ascii_digit());
    ensure!(
        !old.is_empty() && old.bytes().all(|b| b.is_ascii_digit()) && tail.len() != remaining.len(),
        "Revisa el contador de STATUS.md"
    );
    Ok(format!("{prefix}{key}{space}{done}/{}{tail}", rows.len()))
}

/// Called with the roadmap lock held. Undo only our own counter change if
/// the subsequent atomic board replacement fails.
pub(super) fn sync_status(
    p: &Project,
    data: &[u8],
    save: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let path = p.root.join("STATUS.md");
    if p.kind != Kind::Sdd || !path.try_exists()? {
        return save();
    }
    review::local(&path, false)?;
    let previous = String::from_utf8(read::bytes(&path)?)?;
    let board = read::parse(data, BOARD)?;
    let next = status_text(&previous, board.as_array().context("Revisa el tablero")?)?;
    if previous == next {
        return save();
    }
    let edit = Edit {
        path,
        previous,
        next,
    };
    edit.apply()?;
    let result = save();
    if result.is_err() {
        edit.undo()?;
    }
    result
}

fn snapshot(p: &Project, original: &[u8], ctx: &str, items: &[Selection]) -> Result<()> {
    ensure!(
        read::bytes(&p.root.join(BOARD))? == original && context(p)? == ctx,
        "El proyecto cambió. Vuelve a revisar el lote"
    );
    for i in items {
        ensure!(
            review::documents(p, &i.slug)? == i.docs,
            "Cambió la especificación de {}. Revisa el lote de nuevo",
            i.slug
        );
    }
    Ok(())
}

/// Supersedes earlier grants, including when the user narrows the selection.
pub fn batch(p: &Project, ids: &[String]) -> Result<bool> {
    ensure!(io::stdin().is_terminal()&&io::stderr().is_terminal()&&io::stdout().is_terminal(),"La autorización requiere una persona en una terminal interactiva. No se acepta --yes ni una tubería.");
    let ctx = context(p)?;
    let (original, list) = rows(p)?;
    ensure!(
        !list.iter().any(|r| r["status"] == "in_progress"),
        "Espera a que termine la tarea en curso"
    );
    let mut items = Vec::new();
    let mut size = 0;
    for slug in selections(&list, ids)? {
        let row = task(&list, &slug)?.clone();
        let docs = review::documents(p, &slug).with_context(|| {
            format!("Prepara los cuatro documentos de specs/{slug} antes de autorizar el lote")
        })?;
        ensure!(
            row["files_affected"]
                .as_array()
                .is_some_and(|files| !files.is_empty()),
            "Define los archivos de {slug} antes de autorizar"
        );
        size += docs.iter().map(String::len).sum::<usize>();
        ensure!(
            size <= 32 * 1024 * 1024,
            "Demasiado texto para una revisión. Elige un grupo de tareas más pequeño"
        );
        items.push(Selection { row, docs, slug });
    }
    println!(
        "Revisión humana de {} tareas · {}",
        items.len(),
        project::native(&p.root).display()
    );
    for i in &items {
        println!(
            "\nTarea · {}\n{}\nArchivos · {}\nDepende de · {}",
            i.slug,
            project::clean(i.row["description"].as_str().unwrap_or("")),
            json!(crate::auto::scope_files(p, &i.slug, &i.row, false)?),
            i.row["depends_on"]
        );
        for (name, doc) in DOCUMENTS.iter().zip(&i.docs) {
            render(&format!("specs/{}/{name}", i.slug), doc);
        }
    }
    let reviewed = digest(&ctx, &items)?;
    let short = &reviewed[..12];
    println!(
        "\nTareas incluidas · {}",
        items
            .iter()
            .map(|i| i.slug.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    if p.kind == Kind::Roblox {
        println!("También autorizas que Harness registre solo los casos Luau del plan en rbx.json y conecte las pruebas en tests/luau/run.luau. Los casos de Studio requieren tu intervención.");
    }
    println!("Tu decisión aprueba cada especificación mostrada y permite delegar esas tareas en clientes externos al iniciar la ejecución. Reemplaza el permiso anterior. Los requisitos en draft pasan a approved y se marca su casilla con la fecha que escribas. Las decisiones previas se conservan.");
    println!("Al confirmar se ejecutarán los controles locales de este proyecto. Las dependencias deben completarse antes de iniciar cada tarea. En este paso no se abre ninguna IA.");
    let reply=review::ask(&format!("Escribe AUTORIZAR {short} AAAA-MM-DD con la fecha real si aceptas cada documento y confías en el proyecto. Intro cancela."))?;
    if reply.is_empty() {
        println!("Sin cambios.");
        return Ok(false);
    }
    let date = date_reply(&reply, short)?;
    let _lock = review::game_lock(p)?;
    let folder = journal::directory(p)?;
    fs::create_dir_all(&folder)?;
    let path = record_path(p)?;
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join("batch.lock"))?;
    lock.try_lock().context("Otra autorización está en curso")?;
    snapshot(p, &original, &ctx, &items)?;
    let mut edits = Vec::new();
    let mut scopes = json!({});
    for i in &mut items {
        let next = edit(&i.docs[0], &date, short)
            .with_context(|| format!("Revisa specs/{}/requirements.md", i.slug))?;
        if next != i.docs[0] {
            let path = p.root.join("specs").join(&i.slug).join(DOCUMENTS[0]);
            edits.push(Edit {
                path,
                previous: std::mem::replace(&mut i.docs[0], next.clone()),
                next,
            });
        }
        scopes[&i.slug] = json!(fingerprint(&ctx, &i.row, &i.docs)?);
    }
    let pending = items
        .iter()
        .filter(|i| i.row["status"] == "pending")
        .map(|i| i.slug.as_str())
        .collect::<BTreeSet<_>>();
    let updated = review::transition_rows(&original, &pending, "pending", "spec_ready")?;
    let record = json!({"schema":1,"project":p.description(),"reviewed":reviewed,"date":date,"tasks":scopes});
    let mut save = tempfile::NamedTempFile::new_in(&folder)?;
    serde_json::to_writer_pretty(&mut save, &record)?;
    save.as_file().sync_all()?;
    for (index, e) in edits.iter().enumerate() {
        if let Err(err) = e.apply() {
            for old in edits[..index].iter().rev() {
                old.undo()?;
            }
            return Err(err);
        }
    }
    // The user really approved these files. If a signed commit is required
    // keep that edit, but issue no grant and do not enable the tasks.
    snapshot(p, &original, &ctx, &items)?;
    for i in &items {
        review::native_gate(p,&i.slug,"batch").with_context(||format!("La autorización no se activó. Revisa los requisitos de {}. Se conservaron tus ediciones. Si APPROVERS exige tu firma, registra el cambio con git commit -S y repite la revisión",i.slug))?;
    }
    save_board(p, &original, &updated, || {
        snapshot(p, &original, &ctx, &items)
    })?;
    save.persist(path).context(
        "El tablero está preparado pero no se pudo guardar el permiso. Repite la autorización",
    )?;
    println!("Lote autorizado · {} tareas. Revisa y guarda estos cambios en un commit local antes de ejecutar el equipo.",items.len());
    Ok(true)
}

fn stamp(p: &Project) -> Result<String> {
    let output = project::local(&mut Command::new("git"))
        .current_dir(project::native(&p.root))
        .args(["rev-parse", "--verify", "HEAD"])
        .stdin(Stdio::null())
        .output()?;
    let value = String::from_utf8(output.stdout)?.trim().to_owned();
    ensure!(
        output.status.success()
            && matches!(value.len(), 40 | 64)
            && value.bytes().all(|b| b.is_ascii_hexdigit()),
        "No se pudo verificar el commit integrado"
    );
    Ok(value)
}

fn evidence(text: &str, head: &str, kind: Kind, external: &str) -> Result<String> {
    let mut result = String::new();
    let mut seen = BTreeSet::new();
    for line in text.split_inclusive('\n') {
        let mut columns = line.split('|').collect::<Vec<_>>();
        if columns.len() >= 2 && columns[0].trim().is_empty() {
            let rid = columns[1].trim();
            if rid
                .strip_prefix('R')
                .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
            {
                ensure!(
                    columns.len() == 5
                        && columns[4].trim().is_empty()
                        && seen.insert(rid.to_owned()),
                    "Fila de trazabilidad inválida o repetida · {rid}"
                );
                let test = columns[2].trim();
                match kind {
                    Kind::Sdd => ensure!(
                        test.split(';').all(|v| v
                            .trim()
                            .trim_matches('`')
                            .split_once("::")
                            .is_some_and(|(path, name)| !path.is_empty() && !name.is_empty())),
                        "Falta archivo::caso para {rid}"
                    ),
                    Kind::Roblox => ensure!(
                        test == format!("{external}-{rid}"),
                        "Se necesita el caso de Roblox {external}-{rid} verificado"
                    ),
                }
                let old = columns[3].trim();
                ensure!(
                    old == "HEAD" || old == head,
                    "Usa HEAD o la huella del commit integrado en la última celda de {rid}"
                );
                let replacement = columns[3].replacen("HEAD", head, 1);
                columns[3] = &replacement;
                result.push_str(&columns.join("|"));
                continue;
            }
        }
        result.push_str(line);
    }
    ensure!(
        !seen.is_empty(),
        "Falta la trazabilidad de la implementación"
    );
    Ok(result)
}

/// Caller must have reviewed and tested this exact commit in isolation.
/// Leave the board open whenever a native check or required proof is missing.
pub fn complete(p: &Project, id: &str) -> Result<()> {
    let _lock = review::game_lock(p)?;
    authorized(p, id)?;
    let (original, list) = rows(p)?;
    let row = task(&list, id)?;
    let head = stamp(p)?;
    let before = review::documents(p, id)?;
    let external = row["external_id"].as_str().unwrap_or("");
    let after = evidence(&before[3], &head, p.kind, external)?;
    if p.kind == Kind::Roblox {
        let plan = read::parse(
            &read::bytes(&p.root.join("game.plan.json"))?,
            "game.plan.json",
        )?;
        let cases = plan["features"]
            .as_array()
            .context("Falta el plan de pruebas")?
            .iter()
            .find(|f| f["slug"] == id)
            .and_then(|f| f["criteria"].as_array())
            .context("Faltan los criterios de la tarea")?;
        for (idx, case) in cases.iter().enumerate() {
            ensure!(
                case["mode"] == "luau",
                "{id} requiere una comprobación manual en Studio. Mantén pendiente el cierre"
            );
            ensure!(
                after.contains(&format!("{external}-R{n} ", n = idx + 1))
                    || after.contains(&format!("{external}-R{n}|", n = idx + 1)),
                "Faltan casos en la trazabilidad de {id}"
            );
        }
    }
    let updated = review::transition_rows(&original, &BTreeSet::from([id]), "spec_ready", "done")?;
    let change = Edit {
        path: p.root.join("specs").join(id).join("traceability.md"),
        previous: before[3].clone(),
        next: after,
    };
    change.apply()?;
    let result = (|| {
        review::native_gate(p, id, "done")?;
        save_board(p, &original, &updated, || {
            let now = review::documents(p, id)?;
            ensure!(
                covered(p, id)?
                    && now[..3] == before[..3]
                    && now[3] == change.next
                    && stamp(p)? == head,
                "Cambió la tarea durante su cierre"
            );
            Ok(())
        })
    })();
    if result.is_err() {
        change.undo()?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_edit_preserves_everything_except_the_count() {
        let old = "Notas\r\n**Features completadas**:  0/0 (tablero)\r\n";
        let rows = [json!({"status":"done"}), json!({"status":"pending"})];
        assert_eq!(status_text(old, &rows).unwrap(), old.replace("0/0", "1/2"));
        assert!(status_text(&old.repeat(2), &rows).is_err());
        assert!(status_text("sin cuenta", &rows).is_err());
    }

    #[test]
    fn grant_tracks_the_scope_but_allows_progress() {
        let mut row = json!({"name":"crear","files_affected":["app/test.py"],"status":"pending"});
        let mut docs = vec![
            "requirements".into(),
            "decision".into(),
            "tasks".into(),
            "trace".into(),
        ];
        let grant = fingerprint("plan", &row, &docs).unwrap();
        row["status"] = json!("spec_ready");
        docs[2].push_str(" checked");
        docs[3].push_str(" HEAD");
        assert_eq!(grant, fingerprint("plan", &row, &docs).unwrap());
        assert_ne!(grant, fingerprint("other", &row, &docs).unwrap());
        for i in 0..2 {
            let mut changed = docs.clone();
            changed[i].push_str(" drift");
            assert_ne!(grant, fingerprint("plan", &row, &changed).unwrap());
        }
        row["files_affected"] = json!(["app/other.py"]);
        assert_ne!(grant, fingerprint("plan", &row, &docs).unwrap());
    }

    #[test]
    fn consent_requires_exact_challenge_a_real_date_and_an_unambiguous_field() {
        let text="---\r\nstatus: draft # otro\r\n---\r\n- **R1**: válido\r\n- [ ] Aprobado por humano (fecha: ____-__-__)\r\n";
        assert!(date_reply("AUTORIZAR lote 2026-02-29", "lote").is_err());
        assert!(date_reply("AUTORIZAR otro 2024-02-29", "lote").is_err());
        let date = date_reply("AUTORIZAR lote 2024-02-29", "lote").unwrap();
        let edited = edit(text, &date, "lote").unwrap();
        assert!(edited.contains("status: approved # otro\r\n"));
        assert!(edited.contains("fecha: 2024-02-29) · lote lote\r\n"));
        assert_eq!(edit(&edited, "2026-01-01", "otro").unwrap(), edited);
        assert!(edit(&text.replace("____-__-__", "2024-02-29"), &date, "lote").is_err());
        assert!(edit(&format!("{text}{text}"), &date, "lote").is_err());
    }

    #[test]
    fn status_batch_preserves_opaque_numbers_bom_and_other_bytes() {
        let original="\u{feff}[{\"id\":1,\"name\":\"uno\",\"status\":\"pending\",\"n\":18446744073709551677},\r\n{\"id\":2,\"name\":\"dos\",\"status\":\"pending\"}]";
        let slugs = BTreeSet::from(["uno", "dos"]);
        let edited =
            review::transition_rows(original.as_bytes(), &slugs, "pending", "spec_ready").unwrap();
        assert_eq!(edited, original.replace("pending", "spec_ready").as_bytes());
        assert!(review::transition_rows(&edited, &slugs, "pending", "spec_ready").is_err());
        assert!(
            review::transition_rows(&edited, &BTreeSet::from(["tres"]), "spec_ready", "done")
                .is_err()
        );
    }

    #[test]
    fn evidence_requires_confirmed_test_and_exact_commit_reference() {
        let text = "| R1 | app/tests.py::test_HEAD | HEAD |\r\n";
        assert_eq!(
            evidence(text, "sha", Kind::Sdd, "").unwrap(),
            "| R1 | app/tests.py::test_HEAD | sha |\r\n"
        );
        assert!(evidence(&text.repeat(2), "sha", Kind::Sdd, "").is_err());
        assert!(evidence("| R1 | pendiente | HEAD |", "sha", Kind::Sdd, "").is_err());
        assert!(evidence("| R1 | RBX-001-R1 | HEAD |", "sha", Kind::Roblox, "RBX-001").is_ok());
        assert!(evidence("| R1 | RBX-001-R1 | HEAD |", "sha", Kind::Roblox, "RBX-002").is_err());
        assert!(evidence("| R1 | RBX-001-R1 | otro |", "sha", Kind::Roblox, "RBX-001").is_err());
    }
}
