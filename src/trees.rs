//! Detached workers never publish their commits. Reconstruct an exact, bounded
//! patch in a second worktree on top of the current clean tip, then fast-forward.
mod luau;
mod policy;
pub(crate) use luau::scope as game_scope;
#[cfg(test)]
mod tests;
mod verify;

pub(crate) use policy::regular;
pub use policy::validate_scope;
pub(crate) use verify::test_configured;
pub use verify::test_failure;

use crate::project::{self, Kind, Project};
use anyhow::{bail, ensure, Context, Result};
use std::{
    collections::BTreeSet,
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const MAX: usize = 4 * 1024 * 1024;
const OWNER: &str = "harness-sdd-worker";
const BOARD: &str = "feature_list.json";

pub(crate) fn user_git(root: &Path) -> Result<Command> {
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let git = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .filter_map(|p| p.join(name).canonicalize().ok())
        .find(|p| p.is_file() && !p.starts_with(root))
        .context("No se encontró Git fuera del proyecto")?;
    let mut cmd = Command::new(project::native(&git));
    for (key, _) in env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            cmd.env_remove(key);
        }
    }
    project::local(&mut cmd)
        .current_dir(project::native(root))
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null());
    Ok(cmd)
}

pub(crate) fn git(root: &Path) -> Result<Command> {
    let mut cmd = user_git(root)?;
    cmd.args([
        "-c",
        "core.hooksPath=/dev/null",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.longpaths=true",
        "-c",
        "maintenance.auto=false",
        "-c",
        "gc.auto=0",
        "-c",
        "submodule.recurse=false",
    ]);
    Ok(cmd)
}

fn run(cmd: &mut Command) -> Result<String> {
    let out = cmd.output().context("No se pudo iniciar Git")?;
    if !out.status.success() {
        let hint = project::clean(&String::from_utf8_lossy(&out.stderr))
            .chars()
            .take(250)
            .collect::<String>();
        bail!("Git no pudo completar la operación local · {hint}");
    }
    ensure!(out.stdout.len() <= MAX, "La respuesta de Git supera 4 MiB");
    String::from_utf8(out.stdout).context("Se requiere texto UTF-8")
}
pub(crate) fn query(root: &Path, args: &[&str]) -> Result<String> {
    Ok(run(git(root)?.args(args))?
        .trim_end_matches(['\r', '\n'])
        .to_owned())
}
fn path_of(root: &Path, arg: &str) -> Result<PathBuf> {
    Ok(root
        .join(query(root, &["rev-parse", arg])?)
        .canonicalize()?)
}
pub(crate) fn branch(p: &Project) -> Result<String> {
    let root = &p.root;
    ensure!(
        path_of(root, "--show-toplevel")? == root.canonicalize()?,
        "Abre un proyecto situado en la raíz de su repositorio Git"
    );
    let branch = query(root, &["symbolic-ref", "--quiet", "HEAD"])
        .context("Cambia a una rama de trabajo local")?;
    ensure!(
        branch.starts_with("refs/heads/"),
        "Se requiere una rama local"
    );
    let admin = path_of(root, "--git-dir")?;
    for file in [
        "index.lock",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
        "BISECT_LOG",
    ] {
        ensure!(
            !admin.join(file).try_exists()?,
            "Hay una operación de Git en curso"
        );
    }
    Ok(branch)
}
fn oid(s: &str) -> Result<()> {
    ensure!(
        matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit()),
        "Se necesita un SHA completo"
    );
    Ok(())
}
fn tip(root: &Path) -> Result<String> {
    let head = query(root, &["rev-parse", "--verify", "HEAD^{commit}"])
        .context("Guarda primero tu proyecto en un commit local")?;
    oid(&head)?;
    Ok(head)
}
fn clean(root: &Path) -> Result<()> {
    ensure!(
        query(
            root,
            &[
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--ignore-submodules=none"
            ]
        )?
        .is_empty(),
        "Hay cambios locales. Guarda o aparta tus cambios antes de continuar"
    );
    ensure!(
        query(root, &["ls-files", "-v", "-z"])?
            .split_terminator('\0')
            .all(|x| x.starts_with("H ")),
        "Revisa las rutas ocultas o en conflicto en el índice de Git"
    );
    Ok(())
}
pub fn baseline(p: &Project) -> Result<String> {
    branch(p)?;
    let head = tip(&p.root)?;
    clean(&p.root)?;
    Ok(head)
}

fn metadata(p: &Project, dir: &Path) -> Result<PathBuf> {
    let dir = dir.canonicalize()?;
    let common = path_of(&p.root, "--git-common-dir")?;
    let admin = path_of(&dir, "--git-dir")?;
    ensure!(
        admin.parent() == Some(common.join("worktrees").as_path())
            && path_of(&dir, "--git-common-dir")? == common
            && path_of(&dir, "--show-toplevel")? == dir
            && dir.join(".git").symlink_metadata()?.is_file()
            && Path::new(fs::read_to_string(admin.join("gitdir"))?.trim_end()).canonicalize()?
                == dir.join(".git").canonicalize()?,
        "No se reconoce la copia de trabajo"
    );
    Ok(admin.join(OWNER))
}

fn managed(p: &Project, dir: &Path, base: Option<&str>) -> Result<()> {
    ensure!(
        dir.symlink_metadata()?.is_dir() && !dir.canonicalize()?.starts_with(&p.root),
        "Ruta de copia incorrecta"
    );
    let marker = metadata(p, dir)?;
    ensure!(
        marker.symlink_metadata()?.is_file(),
        "Registro de copia inválido"
    );
    let owner = fs::read_to_string(marker)?;
    let mut lines = owner.lines();
    let initial = lines.next().context("Falta la base")?;
    let name = lines.next().context("Falta la rama")?;
    ensure!(
        lines.next() == dir.canonicalize()?.to_str() && lines.next().is_none(),
        "La copia se movió"
    );
    if let Some(base) = base {
        oid(base)?;
        ensure!(
            base == initial && name == branch(p)?,
            "Cambió la rama o la base del trabajo"
        );
    }
    ensure!(
        query(dir, &["rev-parse", "--abbrev-ref", "HEAD"])? == "HEAD",
        "La copia ya no está separada de las ramas del usuario"
    );
    Ok(())
}

pub fn create(p: &Project, dir: &Path, base: &str) -> Result<()> {
    oid(base)?;
    let name = branch(p)?;
    run(git(&p.root)?.args(["merge-base", "--is-ancestor", base, "HEAD"]))
        .context("La base dejó de pertenecer a esta rama")?;
    ensure!(
        dir.is_absolute() && dir.file_name().is_some(),
        "Elige una ruta de trabajo absoluta"
    );
    let parent = dir.parent().context("Falta el directorio de trabajo")?;
    fs::create_dir_all(parent)?;
    ensure!(
        !parent.canonicalize()?.starts_with(p.root.canonicalize()?),
        "Las copias deben quedar fuera del proyecto"
    );
    if dir.try_exists()? {
        ensure!(
            dir.symlink_metadata()?.is_dir() && fs::read_dir(dir)?.next().is_none(),
            "El destino debe estar vacío"
        );
    }
    run(git(&p.root)?
        .args([
            "-c",
            "core.autocrlf=false",
            "worktree",
            "add",
            "--detach",
            "--quiet",
        ])
        .arg(project::native(dir))
        .arg(base))?;
    let marker = metadata(p, dir)?;
    let mut file = fs::File::create_new(marker)?;
    writeln!(file, "{base}\n{name}\n{}", dir.canonicalize()?.display())?;
    managed(p, dir, Some(base))
}

/// Even ignored outputs or a worker-created commit make reassignment uncertain.
pub fn empty(p: &Project, dir: &Path, base: &str) -> Result<bool> {
    managed(p, dir, Some(base))?;
    if tip(dir)? != base {
        return Ok(false);
    }
    let dirty = query(
        dir,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--ignored",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    if !dirty.is_empty() {
        return Ok(false);
    }
    clean(dir)?;
    Ok(tip(dir)? == base)
}

pub fn remove(p: &Project, dir: &Path) -> Result<()> {
    managed(p, dir, None)?;
    run(git(&p.root)?
        .args(["worktree", "remove", "--force"])
        .arg(project::native(dir)))?;
    Ok(())
}

pub fn review(p: &Project, dir: &Path, base: &str, allowed: &[String]) -> Result<String> {
    inspect(p, dir, base, allowed, false)
}
pub fn review_draft(p: &Project, dir: &Path, base: &str, allowed: &[String]) -> Result<String> {
    inspect(p, dir, base, allowed, true)
}
pub fn integrate(
    p: &Project,
    dir: &Path,
    base: &str,
    allowed: &[String],
    reviewed: &str,
) -> Result<String> {
    land(p, dir, base, allowed, reviewed, Some(verify::test))
}
pub fn integrate_draft(
    p: &Project,
    dir: &Path,
    base: &str,
    allowed: &[String],
    reviewed: &str,
) -> Result<String> {
    land(p, dir, base, allowed, reviewed, None)
}

fn index(dir: &Path, index: &Path) -> Result<Command> {
    let mut cmd = git(dir)?;
    cmd.env("GIT_INDEX_FILE", project::native(index))
        .args(["-c", "core.autocrlf=false"]);
    Ok(cmd)
}
fn patch(dir: &Path, idx: &Path, base: &str) -> Result<String> {
    run(index(dir, idx)?.args([
        "diff",
        "--cached",
        "--full-index",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        base,
        "--",
    ]))
}

fn inspect(p: &Project, dir: &Path, base: &str, allowed: &[String], draft: bool) -> Result<String> {
    policy::scope(allowed, draft)?;
    managed(p, dir, Some(base))?;
    // Ignore the worker's staging decisions, flags and commits. Compare actual
    // worktree bytes with the original base, using an independent index.
    let temp = tempfile::tempdir()?;
    let idx = temp.path().join("index");
    run(index(dir, &idx)?.args(["read-tree", base]))?;
    let tracked = run(index(dir, &idx)?.args([
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        "--no-ext-diff",
        "--no-textconv",
        base,
        "--",
    ]))?;
    let new = run(index(dir, &idx)?.args(["ls-files", "-z", "--others", "--exclude-standard"]))?;
    let changed: BTreeSet<_> = tracked
        .split_terminator('\0')
        .chain(new.split_terminator('\0'))
        .collect();
    ensure!(!changed.is_empty(), "La sesión no produjo cambios");
    let mut total = 0;
    for &path in &changed {
        ensure!(
            allowed.iter().any(|a| a == path),
            "Se detectaron cambios fuera del alcance autorizado"
        );
        total += regular(dir, path)?;
        ensure!(total <= MAX as u64, "La propuesta supera 4 MiB");
    }
    run(index(dir, &idx)?.args(["add", "--"]).args(&changed))?;
    for &path in &changed {
        let item = run(index(dir, &idx)?.args(["ls-files", "-s", "-z", "--", path]))?;
        ensure!(
            item.starts_with("100644 ") && item.split_terminator('\0').count() == 1,
            "Solo se admiten archivos regulares sin permiso de ejecución"
        );
        let original = query(dir, &["ls-tree", base, "--", path])?;
        ensure!(
            original.is_empty() || original.starts_with("100644 blob "),
            "Se rechazó el cambio de tipo de archivo"
        );
        let old = if original.is_empty() {
            None
        } else {
            Some(run(git(dir)?.args([
                "cat-file",
                "blob",
                &format!("{base}:{path}"),
            ]))?)
        };
        let content = run(index(dir, &idx)?.args(["cat-file", "blob", &format!(":{path}")]))?;
        policy::content(p.kind, dir, path, old.as_deref(), &content, allowed, draft)?;
    }
    let diff = patch(dir, &idx, base)?;
    ensure!(
        !diff.is_empty() && !diff.contains("Binary files ") && !diff.contains("GIT binary patch"),
        "Cambio vacío o binario"
    );
    Ok(diff)
}

fn commit(root: &Path, tree: &str, parent: &str, message: &str) -> Result<String> {
    oid(parent)?;
    oid(tree)?;
    let hash = query(
        root,
        &[
            "-c",
            "user.name=Harness SDD",
            "-c",
            "user.email=harness@localhost",
            "commit-tree",
            tree,
            "-p",
            parent,
            "-m",
            message,
        ],
    )?;
    oid(&hash)?;
    Ok(hash)
}
type Check = fn(&Project, &Path) -> Result<()>;

fn land(
    p: &Project,
    dir: &Path,
    base: &str,
    allowed: &[String],
    reviewed: &str,
    verify: Option<Check>,
) -> Result<String> {
    let draft = verify.is_none();
    let current = baseline(p)?;
    let target = branch(p)?;
    ensure!(
        inspect(p, dir, base, allowed, draft)? == reviewed,
        "La propuesta cambió desde la revisión"
    );
    run(git(&p.root)?.args(["merge-base", "--is-ancestor", base, &current]))?;
    let other = query(
        &p.root,
        &[
            "diff",
            "--name-only",
            "-z",
            "--no-renames",
            base,
            &current,
            "--",
        ],
    )?;
    ensure!(
        !other
            .split_terminator('\0')
            .any(|f| allowed.iter().any(|a| f.eq_ignore_ascii_case(a))),
        "Otra tarea cambió el mismo archivo. Vuelve a planificar"
    );
    let sandbox = tempfile::Builder::new()
        .prefix("harness-check-")
        .tempdir()?;
    let check = sandbox.path().join("candidate");
    create(p, &check, &current)?;
    let result = (|| -> Result<String> {
        let mut input = tempfile::tempfile()?;
        input.write_all(reviewed.as_bytes())?;
        std::io::Seek::rewind(&mut input)?;
        run(git(&check)?
            .args([
                "-c",
                "core.autocrlf=false",
                "apply",
                "--index",
                "--whitespace=nowarn",
                "-",
            ])
            .stdin(input))?;
        let idx = path_of(&check, "--git-dir")?.join("index");
        ensure!(
            patch(&check, &idx, &current)? == reviewed,
            "La revisión ya no coincide con el candidato"
        );
        if !draft && p.kind == Kind::Roblox {
            luau::register(&check, allowed)?;
        }
        let tree = query(&check, &["write-tree"])?;
        let message = if draft {
            "docs: preparar borradores para revisión humana"
        } else {
            "feat: integrar tarea verificada por Harness"
        };
        let revision = commit(&check, &tree, &current, message)?;
        run(git(&check)?.args([
            "-c",
            "core.autocrlf=false",
            "checkout",
            "--quiet",
            "--detach",
            &revision,
        ]))?;
        if let Some(check_project) = verify {
            check_project(p, &check)?;
        }
        ensure!(tip(&check)? == revision, "Las pruebas cambiaron HEAD");
        clean(&check)?;
        ensure!(
            baseline(p)? == current && branch(p)? == target,
            "El proyecto cambió mientras se comprobaba el candidato"
        );
        // --no-overwrite-ignore protects previously untracked local files.
        run(git(&p.root)?.args([
            "merge",
            "--ff-only",
            "--no-autostash",
            "--no-edit",
            "--no-overwrite-ignore",
            &revision,
        ]))?;
        Ok(revision)
    })();
    if remove(p, &check).is_err() {
        // Never delete a worktree that lost its identity during a test.
        let _ = sandbox.keep();
        eprintln!(
            "Revisa la copia temporal {}",
            project::native(&check).display()
        );
    }
    result
}

pub fn commit_board(p: &Project, id: &str) -> Result<String> {
    policy::commit_board(p, id)
}
