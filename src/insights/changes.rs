use super::*;
use std::{
    io,
    path::Component,
    process::{Command, Stdio},
};

const MAX_FILES: usize = 100_000;

fn generated(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".agent-team"
            | ".harness-cache"
            | ".harness-logs"
            | ".harness-upgrade"
            | "__pycache__"
            | ".venv"
            | ".rbx"
            | ".rojo"
            | "node_modules"
            | ".next"
            | "target"
            | "build"
            | "dist"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".DS_Store"
            | "Thumbs.db"
    ) || name.ends_with(".log")
        || name.ends_with(".pyc")
}

// Fallback for projects installed into a directory without a Git repository.
fn walk(root: &Path, dir: &Path, names: &mut BTreeSet<String>) -> Result<()> {
    ensure!(
        dir.components().count() < 96,
        "Árbol de proyecto demasiado profundo"
    );
    for item in fs::read_dir(root.join(dir))? {
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| anyhow::anyhow!("Ruta sin UTF-8"))?;
        if generated(&name) {
            continue;
        }
        let rel = dir.join(name);
        if item.file_type()?.is_dir() {
            walk(root, &rel, names)?;
        } else {
            names.insert(
                rel.to_str()
                    .unwrap()
                    .replace(std::path::MAIN_SEPARATOR, "/"),
            );
            ensure!(
                names.len() <= MAX_FILES,
                "Demasiados archivos para la auditoría"
            );
        }
    }
    Ok(())
}

fn git(p: &Project, args: &[&str]) -> Result<Option<String>> {
    let mut command = Command::new("git");
    let mut child = project::local(&mut command)
        .current_dir(&p.root)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Git no disponible para la auditoría")?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes);
    let ok = child.wait()?.success();
    read?;
    ensure!(
        bytes.len() <= 16 * 1024 * 1024,
        "Demasiadas rutas para la auditoría"
    );
    if !ok {
        return Ok(None);
    }
    Ok(Some(
        String::from_utf8(bytes).context("Hay rutas sin UTF-8")?,
    ))
}

// Reuse a digest only within this worker, never trusting mtime/size alone.
// ctime also changes on in-place edits followed by restoration of mtime.
// On recently written files, coarse filesystems and Windows (whose std
// metadata exposes creation time instead), always stream the bytes again.
#[cfg(unix)]
mod cache {
    use std::{cell::RefCell, collections::HashMap, fs::Metadata, os::unix::fs::MetadataExt};
    pub(super) type Key = [u64; 8];

    thread_local! {
        static HASHES: RefCell<HashMap<Key, String>> = RefCell::new(HashMap::new());
    }
    pub(super) fn key(m: &Metadata, now: u64) -> Option<Key> {
        let changed = u64::try_from(m.ctime()).ok()?;
        if now.saturating_sub(changed) < 2 || m.ctime_nsec() % 1_000_000 == 0 {
            return None;
        }
        Some([
            m.dev(),
            m.ino(),
            m.size(),
            m.mode() as u64,
            changed,
            m.ctime_nsec() as u64,
            m.mtime() as u64,
            m.mtime_nsec() as u64,
        ])
    }
    pub(super) fn lookup(id: Key) -> Option<String> {
        HASHES.with_borrow(|m| m.get(&id).cloned())
    }
    pub(super) fn insert(id: Key, digest: String) {
        HASHES.with_borrow_mut(|m| {
            if m.len() >= super::MAX_FILES {
                m.clear();
            }
            m.insert(id, digest);
        });
    }
}

fn file_digest(root: &Path, rel: &str, #[cfg(unix)] now: u64) -> Result<Option<String>> {
    let mut path = root.to_owned();
    let mut sha = Sha256::new();
    let mut components = Path::new(rel).components().peekable();
    while let Some(part) = components.next() {
        ensure!(
            matches!(part, Component::Normal(_)),
            "Ruta no válida en el índice"
        );
        path.push(part);
        let meta = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            m => m?,
        };
        if components.peek().is_some() {
            if !meta.is_dir() {
                return Ok(None);
            }
            continue;
        }
        if meta.is_symlink() {
            sha.update(b"link");
            sha.update(fs::read_link(&path)?.as_os_str().as_encoded_bytes());
        } else if meta.is_file() {
            #[cfg(unix)]
            let identity = cache::key(&meta, now);
            #[cfg(unix)]
            if let Some(hash) = identity.and_then(cache::lookup) {
                return Ok(Some(hash));
            }
            sha.update(b"blob");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                sha.update((meta.permissions().mode() & 0o111).to_le_bytes());
            }
            let mut file = File::open(&path)?;
            let n = io::copy(&mut file, &mut sha)?;
            ensure!(
                n == meta.len(),
                "Un archivo cambió durante la auditoría. Repite la lectura"
            );
            #[cfg(unix)]
            if let Some(key) = identity {
                ensure!(
                    cache::key(&file.metadata()?, now) == Some(key),
                    "El archivo cambió durante la lectura. Repite la auditoría"
                );
                let hash = format!("{:x}", sha.finalize());
                cache::insert(key, hash.clone());
                return Ok(Some(hash));
            }
        } else if meta.is_dir() {
            // gitlinks are independent projects, never descend into their working copies.
            return Ok(None);
        } else {
            anyhow::bail!("Archivo especial no auditable · {}", project::clean(rel));
        }
    }
    Ok(Some(format!("{:x}", sha.finalize())))
}

fn capture(p: &Project) -> Result<Value> {
    let mut paths = BTreeSet::new();
    let head = if p.root.ancestors().any(|d| d.join(".git").exists()) {
        let listing = git(
            p,
            &[
                "ls-files",
                "-t",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
                "--",
                ".",
            ],
        )?
        .context("No se pudo consultar el índice Git")?;
        // Git tags ordinary untracked entries with "? ". A versioned
        // source directory named build/ or target/ is still source code.
        for record in listing.split_terminator('\0') {
            let (tag, rel) = record.split_once(' ').context("Ruta sin etiqueta Git")?;
            if !rel.starts_with(".agent-team/") && (tag != "?" || !rel.split('/').any(generated)) {
                paths.insert(rel.to_owned());
                ensure!(
                    paths.len() <= MAX_FILES,
                    "Demasiados archivos para la auditoría"
                );
            }
        }
        git(p, &["rev-parse", "--verify", "HEAD"])?.map(|s| s.trim().to_string())
    } else {
        walk(&p.root, Path::new(""), &mut paths)?;
        None
    };
    paths.insert("feature_list.json".into());
    let mut files = serde_json::Map::new();
    #[cfg(unix)]
    let now = journal::now()?;
    for path in paths {
        if let Some(hash) = file_digest(
            &p.root,
            &path,
            #[cfg(unix)]
            now,
        )? {
            files.insert(path, Value::String(hash));
        }
    }
    let mut data = json!({"head":head});
    data["files"] = Value::Object(files);
    let mut sha = Sha256::new();
    serde_json::to_writer(&mut sha, &data)?;
    data["fingerprint"] = json!(format!("{:x}", sha.finalize()));
    Ok(data)
}

pub fn fingerprint(p: &Project) -> Result<String> {
    Ok(capture(p)?["fingerprint"].as_str().unwrap().to_owned())
}

// Topological elimination avoids a recursive overflow on adversarial boards.
fn board_checks(rows: &[Value]) -> Value {
    let mut index = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut unique = true;
    let mut valid = true;
    let mut consistent = true;
    let mut blocked = 0;
    for (i, task) in rows.iter().enumerate() {
        let name = task["name"].as_str().unwrap();
        unique &= !name.trim().is_empty() && index.insert(name, i).is_none();
        for key in ["id", "external_id"] {
            if let Some(v) = task.get(key) {
                unique &= ids.insert((key, v.to_string()));
            }
        }
    }
    let mut parents = vec![0usize; rows.len()];
    let mut children = vec![vec![]; rows.len()];
    for (i, task) in rows.iter().enumerate() {
        let mut waiting = false;
        if let Some(deps) = task.get("depends_on") {
            valid &= deps.is_array();
            for dep in deps.as_array().into_iter().flatten() {
                let Some(&j) = dep.as_str().and_then(|s| index.get(s)) else {
                    valid = false;
                    waiting = true;
                    continue;
                };
                waiting |= rows[j]["status"] != "done";
                parents[i] += 1;
                children[j].push(i);
            }
        }
        if waiting && matches!(task["status"].as_str(), Some("done" | "in_progress")) {
            consistent = false;
        }
        if waiting
            || matches!(
                task["status"].as_str(),
                Some("blocked" | "failed" | "attention" | "paused")
            )
        {
            blocked += 1;
        }
    }
    let mut ready: Vec<_> = (0..rows.len()).filter(|&i| parents[i] == 0).collect();
    while let Some(i) = ready.pop() {
        for &child in &children[i] {
            parents[child] -= 1;
            if parents[child] == 0 {
                ready.push(child);
            }
        }
    }
    let checks = [
        (
            "unique",
            unique,
            "Faltan nombres o hay nombres o identificadores repetidos",
        ),
        (
            "dependencies",
            valid,
            "Hay dependencias ausentes o inválidas",
        ),
        (
            "acyclic",
            parents.iter().all(|&n| n == 0),
            "Hay ciclos entre tareas",
        ),
        (
            "consistent",
            consistent,
            "Hay trabajo activo o terminado con dependencias pendientes",
        ),
    ];
    let issues: Vec<_> = checks.iter().filter(|c| !c.1).map(|c| c.2).collect();
    let controls: Vec<_> = checks.iter().map(|c| json!({"id":c.0,"ok":c.1})).collect();
    json!({"total":rows.len(),"done":rows.iter().filter(|r| r["status"]=="done").count(),
        "blocked":blocked,"rows":controls,"issues":issues,"met":checks.len()-issues.len(),"meets":issues.is_empty()})
}

pub fn audit(p: &Project) -> Result<Value> {
    let store = Store::open(p)?;
    let old = store.load("audit.json")?;
    let next = capture(p)?;
    let rows = p.board()?;
    let mut report = board_checks(&rows);
    report["weekly"] = if report["rows"][0]["ok"] == true {
        pace(&store, &rows)?
    } else {
        Value::Null
    };
    let mut added = vec![];
    let mut modified = vec![];
    let mut deleted = vec![];
    if !old.is_null() {
        let previous = old["files"]
            .as_object()
            .context("Auditoría anterior inválida")?;
        let current = next["files"].as_object().unwrap();
        for (name, hash) in current {
            match previous.get(name) {
                Some(before) if before != hash => modified.push(name),
                None => added.push(name),
                _ => {}
            }
        }
        deleted.extend(previous.keys().filter(|name| !current.contains_key(*name)));
    }
    report["baseline"] = json!(old.is_null());
    report["changed"] = json!(!old.is_null() && next["fingerprint"] != old["fingerprint"]);
    report["fingerprint"] = next["fingerprint"].clone();
    report["head"] = next["head"].clone();
    report["added"] = json!(added);
    report["modified"] = json!(modified);
    report["deleted"] = json!(deleted);
    if old != next {
        store.save("audit.json", &next)?;
    }
    Ok(report)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn cached_hash_detects_same_size_rewrite_even_after_restoring_mtime() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let path = root.join("code.rs");
        fs::write(&path, b"abc")?;
        let timestamp = fs::metadata(&path)?.modified()?;
        // Pretend the first sample happened after the two-second guard.
        let now = journal::now()? + 5;
        let before = file_digest(root, "code.rs", now)?;
        assert_eq!(file_digest(root, "code.rs", now)?, before);
        std::thread::sleep(std::time::Duration::from_millis(12));
        fs::write(&path, b"def")?;
        File::options()
            .write(true)
            .open(&path)?
            .set_modified(timestamp)?;
        assert_ne!(file_digest(root, "code.rs", now)?, before);
        Ok(())
    }
}
