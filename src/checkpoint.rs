//! The operator reviews an exact local snapshot. Never run git add -A, use a
//! parent repository or substitute an identity for the person at the terminal.
use crate::{
    assistant, install,
    project::{self, Project},
    trees::{self, branch, git, query, regular, user_git},
};
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, IsTerminal, Write},
    path::Path,
    process::Command,
};

const WORK: &str = "prueba/harness-auto";

fn local(cmd: &mut Command) -> Result<String> {
    let output = cmd.output().context("No se pudo ejecutar Git")?;
    ensure!(output.status.success(),"Git detuvo el guardado. Revisa git status, tus hooks y tu firma. No se omitió ningún control.");
    ensure!(
        output.stdout.len() <= 4 * 1024 * 1024,
        "Demasiados archivos. Revisa el proyecto con Git"
    );
    Ok(String::from_utf8(output.stdout)?)
}

fn permitted(path: &str) -> bool {
    let lower = path.to_lowercase();
    !path.chars().any(|c| {
        c.is_control() || matches!(c,'\\'|':'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
    }) && lower.split('/').all(|part| {
        !matches!(
            part,
            "" | "."
                | ".."
                | ".git"
                | ".gitmodules"
                | ".rbx"
                | ".agent-team"
                | ".aws"
                | ".ssh"
                | ".gnupg"
                | ".config"
                | ".codex"
                | ".opencode"
                | ".npmrc"
                | ".netrc"
                | ".pypirc"
                | "settings.local.json"
                | "node_modules"
                | "target"
                | "__pycache__"
                | "venv"
                | ".venv"
                | "build"
                | "dist"
                | "coverage"
                | "privacy.json"
                | "art-direction.json"
                | "art-references"
                | "auth.json"
                | "cookies"
                | "private"
                | ".cache"
        ) && ![
            ".env",
            "id_rsa",
            "id_ecdsa",
            "id_dsa",
            "id_ed25519",
            "credential",
            "secret",
            "password",
            "token.",
            "access_token",
            "api-key",
            "api_key",
            "service-account",
            "service_account",
            "firebase-adminsdk",
            "client_secret",
        ]
        .iter()
        .any(|prefix| part.starts_with(prefix))
            && ![
                ".pem", ".key", ".p12", ".pfx", ".jks", ".der", ".crt", ".kdbx", ".sqlite",
                ".sqlite3", ".db", ".log", ".jsonl", ".pyc", ".rbxl", ".rbxlx", ".rbxm", ".rbxmx",
                ".bak",
            ]
            .iter()
            .any(|ext| part.ends_with(ext))
    })
}

// Known upstream art assets and fixtures containing intentionally fake secrets.
// Pin content, never whitelist a directory or filename alone.
fn fixture(digest: &str) -> bool {
    matches!(
        digest,
        "8b51693d8ee0522e28fd98f0809ce7b41a91ea7f2c8c194f712b36bfb958bfb0"
            | "f9b3f5a37587b0c0a17cd143f244873a247361e543ad88d536412505bd58143a"
            | "20b9e86b4cdf96a699c39352e2ee5c87854aff69bad8779a0af8f8cde3f7a4fa"
            | "74f7be87b86f044838c539a3052b69ff6f6a1af19983400d990f1cc16a42a67d"
            | "ae03de3be8a4382a4caa72c98ae99b2ca9e9bdf1128977d5d3907020d4bd783d"
            | "85645d8e35f851cbe0d429925c657b7ed655cd8d6923ce05943a14697d183f46"
            | "102fda1da3857fe306b96514ee273fed3b8611dd27c4cc346f46b67cdd07348a"
            | "d9457823b44eb973ce054f2d6b93aa4fb865544f1f60ac5bd6a2e28ad3c71ae5"
            | "9a29629429851d3d79ff72607d4c4488c71088d173a210916b938af2f6b45d1a"
            | "d6d61c37eb23e4984cde9422d22ab1562fe9ab4448b5406beedf75acf45d1bef"
            | "9ca4ad027c2a2224a9627ac41e09de0207854a9d146111f008915917dbc33981"
    )
}

fn sensitive_key(key: &str) -> bool {
    [
        "password",
        "secret",
        "token",
        "api_key",
        "api-key",
        "apikey",
        "access_key",
        "private_key",
        "clientsecret",
        "accesskey",
        "accesskeyid",
        "privatekey",
        "passphrase",
        "authorization",
    ]
    .iter()
    .any(|suffix| key.ends_with(suffix))
}

fn private_json(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Array(items) => items.iter().any(private_json),
        serde_json::Value::Object(fields) => fields
            .iter()
            .any(|(k, v)| sensitive_key(&k.to_ascii_lowercase()) || private_json(v)),
        _ => false,
    }
}

fn private(body: &str) -> bool {
    let text = body.to_ascii_lowercase();
    [
        "\0",
        "-----begin private key",
        "-----begin openssh private key",
        "-----begin rsa private key",
        "-----begin ec private key",
        "-----begin dsa private key",
        "-----begin encrypted private key",
        "authorization: bearer ",
        "@private",
        "@privado",
        "@confidential",
        "-----begin pgp private",
    ]
    .iter()
    .any(|s| text.contains(s))
        || text
            .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '_' | '-'))
            .any(|v| {
                v.len() > 15
                    && [
                        "sk-",
                        "sk_live_",
                        "ghp_",
                        "gho_",
                        "ghs_",
                        "ghr_",
                        "ghu_",
                        "glpat-",
                        "github_pat_",
                        "xoxb-",
                        "xoxp-",
                        "aiza",
                        "akia",
                        "eyj",
                    ]
                    .iter()
                    .any(|s| v.starts_with(s))
            })
        || text.lines().any(|line| {
            let Some((name, value)) = line.split_once([':', '=']) else {
                return false;
            };
            let key = name.trim().trim_matches(['\'', '"', '{', ' ']);
            if !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                || !sensitive_key(key)
            {
                return false;
            }
            let literal = value.trim_start().trim_start_matches(['\'', '"']);
            !literal.is_empty()
                && literal != "string"
                && !literal.starts_with(['$', '{', '['])
                && (value.trim_start().starts_with(['\'', '"'])
                    || literal
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "-_+/=".contains(c)))
        })
}

type Snapshot = Vec<(String, String)>;

fn scan(root: &Path, temporary: Option<&Path>) -> Result<Snapshot> {
    let mut cmd = git(root)?;
    if let Some(repo) = temporary {
        cmd.env("GIT_DIR", project::native(repo))
            .env("GIT_WORK_TREE", project::native(root));
    }
    let status = local(cmd.args([
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignore-submodules=none",
    ]))?;
    let mut snapshot = Vec::new();
    let mut total = 0;
    for entry in status.split_terminator('\0') {
        let path=entry.strip_prefix("?? ").or_else(||entry.strip_prefix(" M "))
            .context("Hay cambios preparados, borrados o en conflicto. Resuélvelos tú con git status antes de guardar")?;
        ensure!(
            permitted(path),
            "Ruta privada, generada o no admitida. Revisa .gitignore y git status · {}",
            project::clean(path)
        );
        total += regular(root, path)?;
        ensure!(
            total <= 128 * 1024 * 1024 && snapshot.len() < 10_000,
            "Demasiados cambios para guardar automáticamente"
        );
        let bytes = fs::read(root.join(path))?;
        let digest = format!("{:x}", Sha256::digest(&bytes));
        if path.to_ascii_lowercase().ends_with(".json") {
            let value = crate::roadmap::parse_json(&bytes)?;
            ensure!(
                !private_json(&value),
                "Posible credencial en el JSON. Revisa el archivo en Git · {path}"
            );
        }
        let safe = fixture(&digest)
            || std::str::from_utf8(&bytes).is_ok_and(|text| {
                !private(text)
                    || (text.contains("\r\n")
                        && fixture(&format!("{:x}", Sha256::digest(text.replace("\r\n", "\n")))))
            });
        ensure!(safe,"Posible secreto, dato privado o binario sin verificar. Revisa el archivo en Git · {path}");
        snapshot.push((path.to_owned(), digest));
    }
    Ok(snapshot)
}

fn repository(root: &Path) -> Result<bool> {
    let admin = root.join(".git");
    match admin.symlink_metadata() {
        Ok(meta) => {
            ensure!(
                meta.is_dir() && admin.canonicalize()?.parent() == Some(root),
                "Abre un repositorio Git local sin enlaces"
            );
            ensure!(
                !admin.join("commondir").try_exists()?,
                "Usa el repositorio local principal"
            );
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            for parent in root.ancestors().skip(1) {
                ensure!(
                    !parent.join(".git").try_exists()?,
                    "La carpeta está dentro de otro repositorio. Elige una carpeta independiente"
                );
            }
            Ok(false)
        }
        Err(e) => Err(e.into()),
    }
}

fn tip(root: &Path) -> Result<String> {
    query(root, &["rev-parse", "--verify", "HEAD^{commit}"]).or_else(|e| {
        ensure!(
            query(root, &["for-each-ref", "--count=1"])?.is_empty(),
            "{e}"
        );
        Ok(String::new())
    })
}

fn init(root: &Path) -> Result<()> {
    local(git(root)?.args(["init", "--template=", "-b", "main"]))?;
    Ok(())
}

fn new_branch(root: &Path) -> Result<()> {
    local(user_git(root)?.args(["switch", "--no-track", "-c", WORK]))
        .context("No se pudo crear prueba/harness-auto. Elige tú una rama de prueba con Git")?;
    Ok(())
}

// Hold the real index lock while Git works on a private copy. If the user
// stages a change before we acquire it the second scan aborts the operation.
fn commit(root: &Path, target: &str, head: &str, reviewed: &Snapshot) -> Result<()> {
    let index = root.join(".git/index");
    let lock = root.join(".git/index.lock");
    fs::File::create_new(&lock).context("Hay otra operación de Git en curso")?;
    let guard = tempfile::TempPath::try_from_path(lock.clone())?;
    ensure!(
        tip(root)? == head && scan(root, None)? == *reviewed,
        "Hubo cambios. Revisa los archivos de nuevo"
    );
    if index.try_exists()? {
        ensure!(index.symlink_metadata()?.is_file(), "Revisa el índice Git");
        fs::copy(&index, &lock)?;
    } else {
        local(
            git(root)?
                .env("GIT_INDEX_FILE", project::native(&lock))
                .args(["read-tree", "--empty"]),
        )?;
    }
    let mut paths = tempfile::NamedTempFile::new()?;
    for (path, _) in reviewed {
        paths.write_all(path.as_bytes())?;
        paths.write_all(&[0])?;
    }
    paths.flush()?;
    local(
        git(root)?
            .env("GIT_INDEX_FILE", project::native(&lock))
            .args(["add", "--pathspec-file-nul", "--pathspec-from-file"])
            .arg(project::native(paths.path())),
    )?;
    local(
        git(root)?
            .env("GIT_INDEX_FILE", project::native(&lock))
            .args([
                "diff",
                "--quiet",
                "--no-ext-diff",
                "--ignore-submodules=none",
            ]),
    )?;
    ensure!(
        scan(root, None)? == *reviewed
            && tip(root)? == head
            && query(root, &["symbolic-ref", "--quiet", "HEAD"])? == target,
        "Cambió el proyecto durante el guardado"
    );
    local(user_git(root)?.env("GIT_INDEX_FILE",project::native(&lock)).args(["-c","user.useConfigOnly=true","commit","-m","chore: guardar punto de partida de Harness SDD"]))
        .context("Verifica tu identidad con git config user.name y git config user.email. Si se exige una firma, revisa tu configuración de firma en Git")?;
    guard
        .persist(index)
        .context("Commit creado. Revisa el índice local con git status")?;
    Ok(())
}

pub fn save(p: &Project) -> Result<i32> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal() && io::stderr().is_terminal(),
        "Guarda el proyecto personalmente en una terminal interactiva"
    );
    assistant::privacy(p)?;
    let root = &p.root;
    let exists = repository(root)?;
    let (initial, head, reviewed) = if exists {
        (branch(p)?, tip(root)?, scan(root, None)?)
    } else {
        // A disposable repository honors the project's ignore rules for the
        // preview. Declining the prompt leaves even a new Roblox folder intact.
        let temp = tempfile::tempdir()?;
        init(temp.path())?;
        (
            "refs/heads/main".into(),
            String::new(),
            scan(root, Some(&temp.path().join(".git")))?,
        )
    };
    let primary = matches!(initial.as_str(), "refs/heads/main" | "refs/heads/master");
    if reviewed.is_empty() && !primary {
        trees::baseline(p)?;
        println!("Todo guardado. El proyecto está limpio.");
        return Ok(0);
    }
    ensure!(
        !reviewed.is_empty() || !head.is_empty(),
        "El proyecto no tiene archivos para guardar"
    );
    println!(
        "Proyecto · {}\nArchivos nuevos o modificados · {}",
        project::native(root).display(),
        reviewed.len()
    );
    for (path, _) in &reviewed {
        println!("  {path}");
    }
    if !exists {
        println!("Se iniciará Git en esta carpeta.");
    }
    if primary {
        println!(
            "{}",
            if head.is_empty() {
                "Se guardará el primer commit local y se creará la rama prueba/harness-auto."
            } else {
                "Se creará la rama prueba/harness-auto antes de guardar cambios."
            }
        );
    } else {
        println!("Rama local · {}", project::clean(&initial));
    }
    println!("Revisa que los archivos no contengan información privada. Se usará tu configuración de Git, incluida la firma y los hooks. Este comando no publica cambios.");
    if !install::confirm("¿Guardar este punto de partida local en un proyecto de confianza?")? {
        println!("Sin cambios.");
        return Ok(0);
    }
    ensure!(
        repository(root)? == exists,
        "Cambió el repositorio durante la revisión"
    );
    if !exists {
        init(root)?;
    }
    if !reviewed.is_empty() {
        local(git(root)?.args(["-c","user.useConfigOnly=true","var","GIT_AUTHOR_IDENT"]))
            .context("Configura tu nombre y correo con git config user.name y git config user.email en esta carpeta. Después repite harness auto checkpoint")?;
    }
    ensure!(
        branch(p)? == initial && tip(root)? == head && scan(root, None)? == reviewed,
        "Cambió el proyecto. Revisa git status"
    );
    let target = if primary && !head.is_empty() {
        new_branch(root)?;
        format!("refs/heads/{WORK}")
    } else {
        initial
    };
    if !reviewed.is_empty() {
        ensure!(branch(p)? == target, "Cambió la rama durante la revisión");
        commit(root, &target, &head, &reviewed)?;
    }
    if primary && head.is_empty() {
        new_branch(root)?;
    }
    println!(
        "Proyecto guardado · {} · {}",
        branch(p)?,
        trees::baseline(p)?
    );
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_private_paths_or_generated_files() {
        for path in [
            ".env",
            "vars/.env.production",
            "notes/credentials.json",
            "logs/.agent-team/private.json",
            ".rbx/partida",
            "auth.json",
            "folder/id_ed25519",
            "folder/PRIVATE.PEM",
            "app/target/out",
            "venv/bin/python",
            "project/node_modules/mod/index.js",
            "a/../file",
            "a\nfile",
            "build/report",
        ] {
            assert!(!permitted(path), "{path}");
        }
        assert!(permitted("specs/crear-tarea/requirements.md"));
    }

    #[test]
    fn sensitive_literals_and_nested_json_require_manual_handling() {
        assert!(private("API_KEY=ejemplo"));
        assert!(private("-----BEGIN PRIVATE KEY-----"));
        assert!(private_json(
            &serde_json::json!({"entries":[{"accessToken":"x"}]})
        ));
        assert!(!private_json(
            &serde_json::json!({"features":[{"slug":"crear"}]})
        ));
    }
}
