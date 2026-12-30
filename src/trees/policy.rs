use super::*;
use crate::{roadmap::parse_json, team};
use serde_json::json;

const DECISIONS: [&str; 3] = [
    "docs/product.md",
    "docs/stack.md",
    "docs/visual-direction.md",
];

fn component_ok(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or("");
    !s.is_empty()
        && !s.starts_with(['.', ' '])
        && !s.ends_with(['.', ' '])
        && !s.contains(['\\', ':', '*', '?', '<', '>', '|', '"', '~'])
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && !matches!(
            stem,
            "con" | "prn" | "aux" | "nul" | "credentials" | "secrets" | "id_rsa" | "id_ed25519"
        )
        && !(stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit())
        && ![".key", ".pem", ".pfx", ".p12", ".jks", ".env"]
            .iter()
            .any(|ext| s.ends_with(ext))
}

fn scope_path(path: &str, draft: bool) -> bool {
    let lower = path.to_lowercase();
    if lower.len() > 512 || !lower.split('/').all(component_ok) {
        return false;
    }
    if DECISIONS.contains(&lower.as_str()) {
        return draft && lower == path;
    }
    if lower.starts_with("specs/") {
        let mut parts = path.split('/');
        return parts.next() == Some("specs")
            && parts.next().is_some_and(|s| team::id(s).is_ok())
            && match parts.next() {
                Some("traceability.md" | "tasks.md") => true,
                Some("design.md" | "requirements.md") => draft,
                _ => false,
            }
            && parts.next().is_none();
    }
    if draft {
        return false;
    }
    if lower == "rbx.json" {
        return path == lower;
    }
    !matches!(
        lower.split('/').next(),
        Some(
            "scripts"
                | "skills"
                | "tools"
                | "progress"
                | "harness.py"
                | "init.sh"
                | "init.config.sh"
                | "feature_list.json"
                | "status.md"
                | "checkpoints.md"
                | "privacy.json"
                | "game.plan.json"
                | "game.plan.lock.json"
                | "game.approval.json"
                | "plan.harness.json"
                | "template-files.txt"
                | "roblox.cmd"
                | "roblox_harness.yml"
                | "default.project.json"
        )
    ) && !lower.starts_with("lib/harness/")
        && !lower.split('/').any(|s| {
            matches!(
                s,
                "agents.md"
                    | "claude.md"
                    | "gemini.md"
                    | "opencode.json"
                    | "opencode.jsonc"
                    | "mcp.json"
                    | "skill.md"
            )
        })
}
pub fn validate_scope(allowed: &[String]) -> Result<()> {
    scope(allowed, false)
}
pub(super) fn scope(allowed: &[String], draft: bool) -> Result<()> {
    ensure!(
        !allowed.is_empty() && allowed.len() <= 256,
        "Define entre 1 y 256 archivos explícitos"
    );
    let mut seen = BTreeSet::new();
    for path in allowed {
        ensure!(
            scope_path(path, draft) && seen.insert(path.to_lowercase()),
            "Archivo protegido, no válido o repetido · {}",
            project::clean(path)
        );
    }
    Ok(())
}
pub(crate) fn regular(dir: &Path, path: &str) -> Result<u64> {
    let mut at = dir.to_path_buf();
    for part in path.split('/') {
        at.push(part);
        let meta = at.symlink_metadata().context(
            "La automatización conserva los archivos existentes. No se admite eliminarlos",
        )?;
        ensure!(!meta.is_symlink(), "La propuesta incluye un enlace");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            ensure!(
                meta.file_attributes() & 0x400 == 0,
                "Ruta redirigida en Windows"
            );
        }
    }
    let meta = at.symlink_metadata()?;
    ensure!(
        meta.is_file()
            && meta.len() <= MAX as u64
            && at.canonicalize()?.starts_with(dir.canonicalize()?),
        "Archivo no válido o mayor de 4 MiB"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(meta.nlink() == 1, "No se admiten enlaces duros");
    }
    Ok(meta.len())
}

pub(super) fn sensitive(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    [
        "-----begin private key",
        "-----begin rsa private key",
        "-----begin ec private key",
        "-----begin openssh private key",
        "github_pat_",
        "sk-proj-",
        "sk-ant-",
        "authorization: bearer ",
        "@confidential",
        "@privado",
        "@private",
    ]
    .iter()
    .any(|pattern| lower.contains(pattern))
        || body
            .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_'))
            .any(|token| {
                token.len() > 16
                    && ["sk-", "ghp_", "ghs_", "AIza", "AKIA", "xoxb-", "xoxp-"]
                        .iter()
                        .any(|prefix| token.starts_with(prefix))
            })
        || lower.lines().any(|line| {
            let Some((key, value)) = line.split_once(['=', ':']) else {
                return false;
            };
            let k = key.trim_end_matches([' ', '\'', '"']);
            let val = value.trim_start();
            [
                "token",
                "api_key",
                "apikey",
                "password",
                "secret",
                "access_key",
            ]
            .iter()
            .any(|name| k.ends_with(name))
                && val.trim_matches([' ', '\'', '"', ';', ',']).len() > 5
                && !val.starts_with(['$', '{'])
        })
}

fn approved(body: &str) -> bool {
    body.lines().any(|line| {
        let line = line.trim().to_lowercase();
        if let Some(label) = line.strip_prefix("status:") {
            return !matches!(
                label.split('#').next().unwrap_or("").trim(),
                "draft" | "pending" | "proposed"
            );
        }
        line.contains("[x]")
            && (line.contains("aprobad") || line.contains("human") || line.contains("approv"))
    })
}

fn rbx_tests(dir: &Path, before: &str, after: &str, paths: &[String]) -> Result<()> {
    let names = paths
        .iter()
        .filter_map(|p| p.strip_prefix("specs/")?.strip_suffix("/traceability.md"))
        .collect::<Vec<_>>();
    ensure!(
        names.len() == 1,
        "Se requiere una sola tarea para ampliar las pruebas de Roblox"
    );
    let plan = parse_json(&fs::read(dir.join("game.plan.json"))?)?;
    let (index, feature) = plan["features"]
        .as_array()
        .context("Plan de Roblox inválido")?
        .iter()
        .enumerate()
        .find(|(_, f)| f["slug"] == names[0])
        .context("La tarea no pertenece al plan del juego")?;
    let cases = feature["criteria"]
        .as_array()
        .context("Faltan criterios del juego")?
        .iter()
        .enumerate()
        .filter(|(_, c)| c["mode"] == "luau")
        .map(|(i, _)| format!("RBX-{:03}-R{}", index + 1, i + 1))
        .collect::<BTreeSet<_>>();
    let mut original = parse_json(before.as_bytes())?;
    let current = parse_json(after.as_bytes())?;
    let next = current["tests"]
        .as_array()
        .context("Faltan pruebas de Roblox")?;
    let prev = original["tests"]
        .as_array_mut()
        .context("Faltan las pruebas originales")?;
    ensure!(
        next.starts_with(prev) && next.len() > prev.len(),
        "Conserva las pruebas originales de Roblox"
    );
    for item in &next[prev.len()..] {
        ensure!(
            item.as_str().is_some_and(|id| cases.contains(id)) && !prev.contains(item),
            "Identificador Luau no autorizado o repetido"
        );
        prev.push(item.clone());
    }
    ensure!(
        original == current,
        "Solo se autoriza añadir los identificadores Luau de esta tarea"
    );
    Ok(())
}

pub(super) fn content(
    kind: Kind,
    dir: &Path,
    path: &str,
    old: Option<&str>,
    body: &str,
    paths: &[String],
    draft: bool,
) -> Result<()> {
    for data in [old.unwrap_or(""), body] {
        ensure!(
            !data
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r')),
            "Archivo binario o con códigos de control"
        );
        ensure!(
            !sensitive(data),
            "Posible secreto o contenido privado en la propuesta. Revisión manual necesaria"
        );
        if draft || path.starts_with("specs/") {
            ensure!(
                !approved(data),
                "No se permite crear o cambiar aprobaciones en el trabajo automático"
            );
        }
    }
    if draft {
        ensure!(!body.trim().is_empty(), "El borrador está vacío");
    }
    if path == "rbx.json" {
        ensure!(kind == Kind::Roblox, "rbx.json está reservado para juegos");
        rbx_tests(dir, old.context("Falta el rbx.json original")?, body, paths)?;
    }
    Ok(())
}

fn trace_closed(old: &str, new: &str, head: &str) -> bool {
    let mut expected = String::new();
    for line in old.split_inclusive('\n') {
        let cells = line.trim().trim_matches('|').split('|').collect::<Vec<_>>();
        if cells.len() >= 3 && cells.last().is_some_and(|s| s.trim() == "HEAD") {
            if let Some((first, last)) = line.rsplit_once("HEAD") {
                expected.push_str(first);
                expected.push_str(head);
                expected.push_str(last);
                continue;
            }
        }
        expected.push_str(line);
    }
    expected == new
}

fn closed(before: &str, after: &str, id: &str) -> Result<()> {
    let mut board = parse_json(before.as_bytes())?;
    let rows = board.as_array_mut().context("Tablero inválido")?;
    let mut tasks = rows.iter_mut().filter(|row| row["name"] == id);
    let row = tasks.next().context("La tarea no existe")?;
    ensure!(
        tasks.next().is_none() && row["status"] == "spec_ready",
        "La tarea no tiene autorización vigente"
    );
    row["status"] = json!("done");
    ensure!(
        board == parse_json(after.as_bytes())?,
        "Solo se admite cerrar la tarea seleccionada"
    );
    Ok(())
}

pub(super) fn commit_board(p: &Project, id: &str) -> Result<String> {
    let id = team::id(id)?;
    let root = &p.root;
    let head = tip(root)?;
    let target = branch(p)?;
    let trace = format!("specs/{id}/traceability.md");
    let delta = query(
        root,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    let changed = delta
        .split_terminator('\0')
        .map(|row| {
            row.strip_prefix(" M ")
                .context("Se requieren solo cambios de cierre sin preparar")
        })
        .collect::<Result<Vec<_>>>()?;
    const STATUS: &str = "STATUS.md";
    let count = p.kind == Kind::Sdd && !query(root, &["ls-tree", &head, "--", STATUS])?.is_empty();
    ensure!(
        changed.contains(&BOARD)
            && changed.contains(&STATUS) == count
            && changed
                .iter()
                .all(|v| *v == BOARD || *v == trace || *v == STATUS),
        "Revisa el contador de STATUS.md y los cambios ajenos al cierre"
    );
    let temp = tempfile::tempdir()?;
    let idx = temp.path().join("index");
    // Respect the user's checkout and Git line-ending policy on the real board.
    let board_git = || -> Result<Command> {
        let mut cmd = git(root)?;
        cmd.env("GIT_INDEX_FILE", project::native(&idx));
        Ok(cmd)
    };
    run(board_git()?.args(["read-tree", &head]))?;
    for &file in &changed {
        regular(root, file)?;
        run(board_git()?.args(["add", "--", file]))?;
        ensure!(
            query(root, &["ls-tree", &head, "--", file])?.starts_with("100644 blob ")
                && run(board_git()?.args(["ls-files", "-s", "--", file]))?.starts_with("100644 "),
            "El cierre no puede cambiar el tipo de archivo"
        );
    }
    for &file in &changed {
        let old = run(git(root)?.args(["cat-file", "blob", &format!("{head}:{file}")]))?;
        let next = run(board_git()?.args(["cat-file", "blob", &format!(":{file}")]))?;
        if file == BOARD {
            closed(&old, &next, id)?;
        } else if file == STATUS {
            let board = run(board_git()?.args(["cat-file", "blob", &format!(":{BOARD}")]))?;
            let rows = parse_json(board.as_bytes())?;
            let expected =
                crate::roadmap::status_text(&old, rows.as_array().context("Tablero inválido")?)?;
            ensure!(
                next == expected,
                "Solo se permite sincronizar el contador de STATUS.md"
            );
        } else {
            ensure!(
                trace_closed(&old, &next, &head),
                "La trazabilidad incluye cambios adicionales"
            );
        }
    }
    let tree = run(board_git()?.arg("write-tree"))?;
    let hash = commit(
        root,
        tree.trim(),
        &head,
        &format!("chore: cerrar tarea {id}"),
    )?;
    ensure!(
        branch(p)? == target && tip(root)? == head,
        "Cambió la rama antes del cierre"
    );
    // Never stage unrelated files. A concurrently staged change aborts closure.
    run(git(root)?.args(["diff", "--cached", "--quiet", &head]))?;
    run(git(root)?.args(["add", "--"]).args(&changed))?;
    ensure!(
        query(root, &["write-tree"])? == tree.trim(),
        "El índice cambió. Revisa el cierre"
    );
    run(git(root)?.args([
        "update-ref",
        "-m",
        "Harness: cierre verificado",
        &target,
        &hash,
        &head,
    ]))?;
    Ok(hash)
}
