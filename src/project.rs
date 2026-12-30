use anyhow::{bail, ensure, Context, Result};
use clap::ValueEnum;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(windows)]
#[path = "win_sdd.rs"]
pub mod windows;

pub fn shell() -> Command {
    #[cfg(windows)]
    {
        windows::shell()
    }
    #[cfg(not(windows))]
    {
        Command::new("bash")
    }
}

pub fn native(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        windows::native(path)
    }
    #[cfg(not(windows))]
    {
        path.to_owned()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Kind {
    Sdd,
    Roblox,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sdd => "sdd",
            Self::Roblox => "roblox",
        }
    }
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Power {
    Auto,
    Eco,
    Balanced,
    Performance,
}

impl Power {
    fn name(self, kind: Kind) -> &'static str {
        match (self, kind) {
            (Self::Auto, _) => "auto",
            (Self::Eco, _) => "eco",
            (Self::Balanced, Kind::Sdd) => "balanced",
            (Self::Balanced, Kind::Roblox) => "balanceado",
            (Self::Performance, Kind::Sdd) => "performance",
            (Self::Performance, Kind::Roblox) => "rendimiento",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Project {
    pub power: Option<Power>,
    pub root: PathBuf,
    pub kind: Kind,
}

impl Project {
    pub fn find(path: &Path, requested: Option<Kind>) -> Result<Self> {
        let path = path
            .canonicalize()
            .context("No encuentro el directorio indicado")?;
        ensure!(path.is_dir(), "Se necesita un directorio");
        for dir in path.ancestors() {
            // Roblox también distribuye scripts/harness. Su lanzador nativo tiene prioridad.
            let rb = dir.join("harness.py").is_file() && dir.join("tools/rbx").is_dir();
            let sdd = dir.join("scripts/harness").is_file() && dir.join("init.config.sh").is_file();
            let kind = match (requested, rb, sdd) {
                (None | Some(Kind::Roblox), true, _) => Kind::Roblox,
                (None | Some(Kind::Sdd), _, true) => Kind::Sdd,
                _ if rb || sdd => bail!("El adaptador solicitado no está instalado aquí"),
                _ if dir.join(".git").exists() => break,
                _ => continue,
            };
            return Ok(Self {
                root: dir.to_owned(),
                kind,
                power: None,
            });
        }
        bail!(
            "No se detectó un proyecto instalado en {}. Usa -C RUTA o init",
            path.display()
        )
    }

    pub fn description(&self) -> Value {
        json!({"adapter":self.kind.label(),"root":native(&self.root).to_string_lossy()})
    }

    pub fn board(&self) -> Result<Vec<Value>> {
        let path = self.root.join("feature_list.json");
        let meta = fs::symlink_metadata(&path).with_context(|| path.display().to_string())?;
        ensure!(
            meta.file_type().is_file() && meta.len() <= 8 * 1024 * 1024,
            "El tablero debe ser un archivo regular local de hasta 8 MiB"
        );
        let mut data = Vec::new();
        fs::File::open(&path)
            .with_context(|| path.display().to_string())?
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut data)?;
        ensure!(data.len() <= 8 * 1024 * 1024, "Tablero mayor de 8 MiB");
        let rows: Vec<Value> = serde_json::from_slice(&data).context("Tablero JSON inválido")?;
        ensure!(
            rows.iter()
                .all(|row| row["status"].is_string() && row["name"].is_string()),
            "Falta status o name en una tarea del tablero"
        );
        Ok(rows)
    }

    pub fn command(&self) -> Command {
        let mut cmd = match self.kind {
            Kind::Sdd => {
                let mut cmd = shell();
                cmd.arg("scripts/harness");
                cmd
            }
            Kind::Roblox => {
                #[cfg(windows)]
                let mut cmd = Command::new(windows::python().unwrap_or_default());
                #[cfg(not(windows))]
                let mut cmd = Command::new("python3");
                cmd.args(["-X", "utf8", "harness.py"]);
                cmd
            }
        };
        if let Some(level) = self.power {
            let name = level.name(self.kind);
            match self.kind {
                Kind::Sdd => {
                    cmd.env("HARNESS_RESOURCE_PROFILE", name);
                }
                Kind::Roblox => {
                    cmd.args(["--power", name]);
                }
            }
        }
        local(&mut cmd).current_dir(native(&self.root));
        cmd
    }

    pub fn run(&self, args: &[&str]) -> Result<i32> {
        let mut cmd = self.command();
        cmd.args(args);
        execute(&mut cmd)
    }
}

pub fn local(cmd: &mut Command) -> &mut Command {
    for name in [
        "HARNESS_ROOT",
        "HARNESS_GO_USAGE_KEY",
        "HARNESS_AUTO_STOP",
        "HARNESS_AUTO_OUTPUT",
        "HARNESS_AUTO_OWNER",
        "HARNESS_AUTO_IDLE",
        "BASH_ENV",
        "ENV",
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "FORGEGUI_API_KEY",
        "OPENAI_API_KEY",
        "ANTHROPIC_API_KEY",
        "ANTHROPIC_API_URL",
        "ANTHROPIC_FOUNDRY_API_KEY",
        "CLAUDE_CODE_OAUTH_TOKEN_FD",
        "CLAUDE_CODE_USE_AZURE",
        "ANTHROPIC_AUTH_TOKEN",
        "GEMINI_API_KEY",
        "GOOGLE_API_KEY",
        "OPENROUTER_API_KEY",
        "OMNIROUTE_API_KEY",
        "AZURE_OPENAI_API_KEY",
        "CODEX_API_KEY",
        "OPENAI_BASE_URL",
        "OPENAI_API_BASE",
        "ANTHROPIC_BASE_URL",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDE_CODE_USE_BEDROCK",
        "CLAUDE_CODE_USE_VERTEX",
        "CLAUDE_CODE_USE_FOUNDRY",
        "CLAUDE_CODE_USE_GATEWAY",
        "CLAUDE_CODE_USE_ANTHROPIC_AWS",
        "AGY_ADC_AUTH",
        "OPENAI_API_BASE_URL",
        "CODEX_MODEL_PROVIDER",
        "OPENAI_ACCESS_TOKEN",
        "CODEX_ACCESS_TOKEN",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "GOOGLE_GENAI_USE_VERTEXAI",
        "GOOGLE_CLOUD_PROJECT",
        "ANTIGRAVITY_API_KEY",
        "ANTIGRAVITY_BASE_URL",
        "GEMINI_BASE_URL",
        "OPENCODE_API_KEY",
        "OPENCODE_GO_API_KEY",
        "OPENCODE_PROVIDER",
        "OPENCODE_CONFIG",
        "OPENCODE_CONFIG_CONTENT",
        "OPENCODE_CONFIG_DIR",
        "OPENCODE_SERVER_URL",
        "OPENCODE_SERVER_PASSWORD",
        "OPENCODE_AUTH_CONTENT",
        "OPENAI_ORG_ID",
        "OPENAI_PROJECT_ID",
    ] {
        cmd.env_remove(name);
    }
    cmd.env("HARNESS_SPEND_POLICY", "subscription")
        .env("RBX_SKILLS_OFFLINE", "1")
}

pub fn execute(cmd: &mut Command) -> Result<i32> {
    #[cfg(windows)]
    ensure!(
        !cmd.get_program().is_empty(),
        "Faltan herramientas de Windows. Ejecuta harness deps --install"
    );
    let status = cmd.status().with_context(|| {
        format!(
            "No se pudo iniciar {:?}. Comprueba el PATH y los requisitos",
            cmd.get_program()
        )
    })?;
    Ok(status.code().unwrap_or(130))
}

pub fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

pub fn title(row: &Value) -> String {
    clean(row["name"].as_str().unwrap_or("?"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_nearest_and_roblox_wins() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        fs::create_dir_all(root.join("scripts"))?;
        fs::write(root.join("scripts/harness"), "")?;
        fs::write(root.join("init.config.sh"), "")?;
        assert_eq!(Project::find(root, None)?.kind, Kind::Sdd);
        fs::create_dir_all(root.join("tools/rbx"))?;
        fs::write(root.join("harness.py"), "")?;
        let p = Project::find(&root.join("tools/rbx"), None)?;
        assert_eq!(p.kind, Kind::Roblox);
        assert_eq!(Project::find(root, Some(Kind::Sdd))?.kind, Kind::Sdd);
        assert!(p.board().is_err());
        fs::write(root.join("feature_list.json"), "[{}]")?;
        assert!(p.board().is_err());
        fs::write(root.join("feature_list.json"), "[]")?;
        assert!(p.board()?.is_empty());
        #[cfg(unix)]
        {
            fs::rename(root.join("feature_list.json"), root.join("other"))?;
            std::os::unix::fs::symlink(root.join("other"), root.join("feature_list.json"))?;
            assert!(p.board().is_err());
        }
        fs::create_dir_all(root.join("child/.git"))?;
        assert!(Project::find(&root.join("child"), None).is_err());
        Ok(())
    }
}
