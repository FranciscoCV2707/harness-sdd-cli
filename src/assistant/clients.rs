//! Start a single official interactive client. Never read its credential store.
//! Selection is only a preference. Recheck session and request consent per launch.
use crate::{
    home, install, journal,
    project::{self, clean},
};
use anyhow::{bail, ensure, Context, Result};
use clap::{Args, ValueEnum};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Copy, Clone, ValueEnum, PartialEq, Eq)]
pub enum Agent {
    Codex,
    Claude,
    #[value(alias = "agy")]
    Antigravity,
    #[value(alias = "opencode-go")]
    Opencode,
}
const AGENTS: [Agent; 4] = [
    Agent::Codex,
    Agent::Claude,
    Agent::Antigravity,
    Agent::Opencode,
];
impl Agent {
    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Antigravity => "antigravity",
            Self::Opencode => "opencode",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex · ChatGPT",
            Self::Claude => "Claude Code · Claude.ai",
            Self::Antigravity => "Antigravity CLI · Google",
            Self::Opencode => "OpenCode Go",
        }
    }
    fn bin(self) -> &'static str {
        if self == Self::Antigravity {
            "agy"
        } else {
            self.id()
        }
    }
    fn url(self) -> &'static str {
        match self {
            Self::Codex => "https://developers.openai.com/codex/cli/",
            Self::Claude => "https://code.claude.com/docs/es/setup",
            Self::Antigravity => "https://antigravity.google/docs/install/?tab=cli",
            Self::Opencode => "https://opencode.ai/docs/cli/",
        }
    }
    fn hint(self) -> home::Hint {
        match self{
            Self::Codex=>("Usa tu sesión de ChatGPT en Codex CLI. Elige iniciar sesión con ChatGPT, sin clave de API.","Comprueba que tienes cuota incluida y desactiva el consumo de créditos adicionales."),
            Self::Claude=>("Usa tu suscripción de Claude en Claude Code. Elige Claude.ai en el inicio de sesión.","Comprueba tus límites y desactiva el uso adicional antes de empezar."),
            Self::Antigravity=>("Usa Antigravity CLI (agy) con tu cuenta personal de Google. El editor por sí solo no instala la CLI.","Confirma que el modelo está incluido en tu cuenta y que el gasto adicional está desactivado."),
            Self::Opencode=>("Usa OpenCode con el proveedor Go. Selecciona la cuenta en el propio cliente. No pegues claves aquí.","Desactiva Use balance y las recargas. Selecciona un modelo opencode-go/ incluido en tu plan."),
        }
    }
}

#[derive(Args, Default)]
pub struct Options {
    /// Abrir solo el acceso oficial de un cliente. No crea un plan
    #[arg(long,conflicts_with_all=["json","status"])]
    login: Option<Agent>,
    /// Comprobar una sesión mediante la CLI seleccionada, sin enviar mensajes
    #[arg(long, conflicts_with = "json")]
    status: Option<Agent>,
    /// Inventario pasivo. No abre ningún cliente
    #[arg(long)]
    json: bool,
}

// Exclude the entire project even when invoked from a nested directory.
// Starting from the home directory must still allow ~/.local/bin and AppData.
struct Exclusion {
    root: PathBuf,
    tree: bool,
}
impl Exclusion {
    fn new(base: &Path) -> Option<Self> {
        let base = base.canonicalize().ok()?;
        if let Ok(p) = project::Project::find(&base, None) {
            return Some(Self {
                root: p.root,
                tree: true,
            });
        }
        if let Some(git) = base.ancestors().find(|d| d.join(".git").exists()) {
            return Some(Self {
                root: git.to_owned(),
                tree: true,
            });
        }
        let tree = base.parent().is_some()
            && env::home_dir().and_then(|d| d.canonicalize().ok()).as_ref() != Some(&base);
        Some(Self { root: base, tree })
    }
    fn ignores(&self, dir: &Path) -> bool {
        dir == self.root || self.tree && dir.starts_with(&self.root)
    }
}

fn executable(path: &Path, excluded: &Exclusion) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let target = path.canonicalize().ok()?;
    if excluded.ignores(target.parent()?) || !target.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if target.metadata().ok()?.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    Some(project::native(&target))
}

#[derive(Debug)]
pub(crate) struct Program {
    path: PathBuf,
    script: Option<PathBuf>,
    search_path: std::ffi::OsString,
}
impl Program {
    pub(crate) fn find(agent: Agent, base: &Path) -> Option<Self> {
        let root = Exclusion::new(base)?;
        let mut paths: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .collect();
        if let Some(home) = env::home_dir() {
            paths.push(home.join(".local/bin"));
            paths.push(home.join(".opencode/bin"));
            paths.push(home.join(".antigravity/antigravity/bin"));
            paths.push(home.join(".antigravity/bin"));
            paths.push(home.join(".cargo/bin"));
        }
        #[cfg(windows)]
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            paths.push(PathBuf::from(local).join("Microsoft/WinGet/Links"));
        }
        paths.retain(|p| p.is_absolute());
        paths.retain(|p| p.canonicalize().is_ok_and(|d| !root.ignores(&d)));
        #[cfg(windows)]
        if let Some(appdata) = env::var_os("APPDATA") {
            let npm = PathBuf::from(appdata).join("npm");
            if npm.is_absolute() && npm.canonicalize().is_ok_and(|d| !root.ignores(&d)) {
                paths.push(npm);
            }
        }
        let search_path = env::join_paths(&paths).ok()?;
        let name = format!("{}{}", agent.bin(), env::consts::EXE_SUFFIX);
        if let Some(path) = paths.iter().find_map(|d| executable(&d.join(&name), &root)) {
            return Some(Self {
                path,
                script: None,
                search_path,
            });
        }
        #[cfg(windows)]
        {
            // npm generates .cmd shims. Resolve their known JS entrypoint
            // directly with node.exe, never pass a prompt through cmd.exe.
            let entry = match agent {
                Agent::Codex => "@openai/codex/bin/codex.js",
                Agent::Claude => "@anthropic-ai/claude-code/cli.js",
                Agent::Opencode => "opencode-ai/bin/opencode",
                _ => return None,
            };
            let path = paths
                .iter()
                .find_map(|d| executable(&d.join("node.exe"), &root))?;
            let script = paths
                .iter()
                .find_map(|d| executable(&d.join("node_modules").join(entry), &root))?;
            Some(Self {
                path,
                script: Some(script),
                search_path,
            })
        }
        #[cfg(not(windows))]
        None
    }
    pub(crate) fn command(&self, dir: &Path) -> Command {
        let mut cmd = Command::new(&self.path);
        if let Some(ref path) = self.script {
            cmd.arg(path);
        }
        project::local(&mut cmd)
            .env("PATH", &self.search_path)
            .current_dir(project::native(dir))
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .env_remove("CLAUDE_CONFIG_DIR")
            .env_remove("CODEX_HOME")
            .env_remove("AGY_API_KEY")
            .env_remove("HARNESS_GO_USAGE_KEY");
        cmd
    }
    pub(crate) fn inspect(&self, args: &[&str]) -> Result<(bool, String)> {
        let cwd = tempfile::tempdir()?;
        let mut out = tempfile::tempfile()?;
        let mut child = self
            .command(cwd.path())
            .env("NO_COLOR", "1")
            .args(args)
            .stdin(Stdio::null())
            .stdout(out.try_clone()?)
            .stderr(out.try_clone()?)
            .spawn()?;
        let start = Instant::now();
        let exit = loop {
            if let Some(v) = child.try_wait()? {
                break v;
            }
            if start.elapsed() > Duration::from_secs(15) || out.metadata()?.len() > 65536 {
                let _ = child.kill();
                let _ = child.wait();
                bail!("El cliente tardó demasiado o devolvió demasiados datos. Comprueba el acceso en su terminal.")
            }
            thread::sleep(Duration::from_millis(60));
        };
        out.rewind()?;
        let mut data = Vec::new();
        out.take(65537).read_to_end(&mut data)?;
        ensure!(data.len() <= 65536, "Respuesta de cuenta inesperada");
        Ok((exit.success(), String::from_utf8_lossy(&data).to_string()))
    }
    pub(crate) fn account(&self, a: Agent) -> Result<bool> {
        let args: &[&str] = match a {
            Agent::Codex => &["login", "status"],
            Agent::Claude => &["auth", "status", "--json"],
            Agent::Antigravity => &["login", "--status"],
            Agent::Opencode => &["auth", "list"],
        };
        let (ok, msg) = self.inspect(args)?;
        if !ok {
            return Ok(false);
        }
        Ok(match a {
            Agent::Codex => msg.trim().eq_ignore_ascii_case("Logged in using ChatGPT"),
            Agent::Claude => serde_json::from_str::<Value>(&msg).is_ok_and(|v| {
                v["loggedIn"] == true
                    && v["authMethod"] == "claude.ai"
                    && v["apiProvider"] == "firstParty"
            }),
            Agent::Antigravity => true,
            // v1 and v2 may share an OpenCode login across Models and Go.
            // Account presence does not prove entitlement, hence the Go-only model below.
            Agent::Opencode => msg.lines().any(|l| {
                let l = l.to_lowercase();
                (l.contains("opencode go")
                    || l.contains("opencode-go")
                    || l.contains("opencode oauth")
                    || l.contains("opencode console"))
                    && ![
                        "auth.json",
                        "not logged",
                        "not connected",
                        "disconnected",
                        "no credentials",
                    ]
                    .iter()
                    .any(|n| l.contains(n))
            }),
        })
    }
    fn sign_in(&self, a: Agent) -> Result<bool> {
        let cwd = tempfile::tempdir()?;
        println!(
            "{} · Completa el acceso en el cliente oficial. Nunca pegues claves en Harness.",
            a.name()
        );
        let args: &[&str] = match a {
            Agent::Claude => &["auth", "login"],
            Agent::Codex | Agent::Antigravity => &["login"],
            Agent::Opencode => {
                println!("Elige OpenCode o OpenCode Go. Comprueba el modelo incluido en /models.");
                &["auth", "login"]
            }
        };
        let code = project::execute(self.command(cwd.path()).args(args))?;
        Ok(code == 0 && self.account(a)?)
    }
}

fn preference() -> Option<Agent> {
    let path = journal::base().ok()?.join("client.txt");
    let m = path.symlink_metadata().ok()?;
    if !m.is_file() || m.len() > 24 {
        return None;
    }
    let id = fs::read_to_string(path).ok()?;
    AGENTS.into_iter().find(|a| a.id() == id.trim())
}
fn remember(agent: Agent, base: &Path) -> Result<()> {
    let dir = journal::base()?;
    let exclude = Exclusion::new(base).context("Carpeta no válida")?;
    ensure!(
        !exclude.ignores(&dir),
        "Guarda HARNESS_STATE_DIR fuera del proyecto"
    );
    fs::create_dir_all(&dir)?;
    ensure!(
        dir.symlink_metadata()?.is_dir() && !exclude.ignores(&dir.canonicalize()?),
        "Guarda HARNESS_STATE_DIR fuera del proyecto"
    );
    let mut out = tempfile::NamedTempFile::new_in(&dir)?;
    out.write_all(agent.id().as_bytes())?;
    out.persist(dir.join("client.txt"))?;
    Ok(())
}

pub fn run(base: &Path, o: Options) -> Result<i32> {
    if let Some(a) = o.login.or(o.status) {
        let tool = Program::find(a, base)
            .with_context(|| format!("Falta {}. Instálalo desde {}", a.bin(), a.url()))?;
        let signed = if o.login.is_some() {
            tool.sign_in(a)?
        } else {
            tool.account(a)?
        };
        if signed && o.login.is_some() {
            remember(a, base)?;
        }
        println!(
            "{} · {}",
            a.name(),
            if signed {
                "Sesión detectada. Comprueba la cuota en el proveedor."
            } else {
                "No se confirmó la cuenta. Revisa el inicio de sesión y el método de pago."
            }
        );
        return Ok(i32::from(!signed));
    }
    if o.json || !home::tty() {
        let info=AGENTS.map(|a|json!({"client":a.id(),"installed":Program::find(a,base).is_some(),"setup":a.url()}));
        println!(
            "{}",
            json!({"clients":info,"preferred":preference().map(Agent::id),"scope":"installation_only"})
        );
    } else {
        let _ = choose(base, false)?;
    }
    Ok(0)
}

pub enum Pick {
    Assistant(Agent),
    Manual,
    Cancel,
}
pub fn choose(base: &Path, allow_manual: bool) -> Result<Pick> {
    let excluded = project::Project::find(base, None)
        .ok()
        .map(|p| p.root)
        .unwrap_or_else(|| base.to_owned());
    let mut agents = AGENTS;
    let selected = preference();
    agents.sort_by_cached_key(|a| (Program::find(*a, &excluded).is_none(), Some(*a) != selected));
    loop {
        let mut labels = Vec::new();
        let mut hints = Vec::new();
        for a in agents {
            let label = if Program::find(a, &excluded).is_some() {
                if Some(a) == selected {
                    "preferida"
                } else {
                    "detectada"
                }
            } else {
                "falta CLI"
            };
            labels.push(format!("{} · {label}", a.name()));
            hints.push(a.hint());
        }
        if allow_manual {
            labels.push("Seguir sin IA".into());
            hints.push((
                "Crea el proyecto y prepara un ejemplo editable sin enviar datos.",
                "Después podrás conectar una cuenta o aplicar el plan que escribas tú.",
            ));
        }
        let Some(i) = home::choose("Elige una IA · basta con una", &labels, &hints)? else {
            return Ok(Pick::Cancel);
        };
        let Some(&a) = agents.get(i) else {
            return Ok(Pick::Manual);
        };
        let Some(tool) = Program::find(a, &excluded) else {
            println!(
                "Falta {}. Instala la CLI oficial y vuelve a abrir Harness.\n{}",
                a.bin(),
                a.url()
            );
            super::install_client::offer(a)?;
            super::pause()?;
            continue;
        };
        println!("{} · {}", a.name(), clean(&tool.path.display().to_string()));
        if !tool.account(a)? {
            println!("No se confirmó tu acceso de suscripción. Selecciona la cuenta que ya pagas.");
            if !install::confirm("¿Abrir el inicio de sesión de este cliente?")? {
                continue;
            }
            if !tool.sign_in(a)? {
                println!("No se confirmó la cuenta. No se enviará ningún mensaje.");
                super::pause()?;
                continue;
            }
        }
        println!("Acceso detectado. Verifica tú la cuota incluida. Harness solo recuerda el nombre del cliente.");
        if let Err(err) = remember(a, &excluded) {
            eprintln!("No se guardó la preferencia. {err}");
        }
        return Ok(Pick::Assistant(a));
    }
}

pub(crate) fn go_model(s: &str) -> bool {
    s.strip_prefix("opencode-go/").is_some_and(|id| {
        !id.is_empty()
            && id.len() <= 96
            && id.as_bytes()[0].is_ascii_alphanumeric()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    })
}

pub fn launch(a: Agent, root: &Path, cwd: &Path, initial: &str) -> Result<bool> {
    let tool = Program::find(a, root)
        .context("No se encontró el programa fuera del proyecto. Revisa harness ai.")?;
    ensure!(
        tool.account(a)?,
        "No se pudo verificar la sesión. Usa harness ai antes de continuar"
    );
    let mut cmd = tool.command(cwd);
    match a {
        Agent::Codex => {
            cmd.args([
                "-c",
                "forced_login_method=\"chatgpt\"",
                "-c",
                "model_provider=\"openai\"",
                "--sandbox",
                "workspace-write",
                "--ask-for-approval",
                "on-request",
                initial,
            ]);
        }
        Agent::Claude => {
            cmd.args(["--permission-mode", "default", initial]);
        }
        Agent::Antigravity => {
            cmd.args(["-i", initial]);
        }
        Agent::Opencode => {
            let (ok, out) = tool.inspect(&["--version"])?;
            let version = out
                .trim()
                .trim_start_matches("opencode ")
                .trim_start_matches('v');
            ensure!(
                ok && (version.starts_with("1.") || version.starts_with("2.")),
                "Se necesita OpenCode CLI v1 o v2"
            );
            if version.starts_with("2.") {
                cmd.args(["mini", "--standalone"]);
            }
            let (_, out) = tool.inspect(&["models", "opencode-go"]).unwrap_or_default();
            let models = out
                .lines()
                .map(str::trim)
                .filter(|s| go_model(s))
                .take(32)
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let model = if models.is_empty() {
                super::input(
                    "Indica el modelo incluido que aparece en /models con el prefijo opencode-go/",
                )?
            } else {
                let hints = vec![
                    (
                        "Elige un modelo incluido en tu suscripción Go.",
                        "Desactiva el uso del saldo y la recarga automática antes de continuar."
                    );
                    models.len()
                ];
                let Some(i) = home::choose("Modelo de OpenCode Go", &models, &hints)? else {
                    return Ok(false);
                };
                models[i].clone()
            };
            ensure!(
                go_model(&model),
                "Se exige un modelo opencode-go/ de tu suscripción"
            );
            cmd.args(["--model", &model, "--prompt", initial]).env(
                "OPENCODE_CONFIG_CONTENT",
                json!({"model":model,"small_model":model,"enabled_providers":["opencode-go"]})
                    .to_string(),
            );
        }
    }
    println!(
        "Se abrirá {} en esta terminal. Conversa normalmente. Al cerrar la IA volverás a Harness.",
        a.name()
    );
    println!("Se compartirá el contenido al que des acceso al cliente. Revisa el modelo, la cuota y que el consumo adicional o las recargas estén desactivados. Puedes cancelar ahora.");
    if !install::confirm("¿Confirmas que está incluido en tu plan y quieres abrir esta sesión?")?
    {
        return Ok(false);
    }
    let code = project::execute(&mut cmd)?;
    if code != 0 {
        eprintln!("El cliente terminó con código {code}. No se reenvió la solicitud.");
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn go_only() {
        assert!(go_model("opencode-go/test-model.1"));
        for value in [
            "opencode/credits",
            "opencode-go/",
            "opencode-go/--x",
            "opencode-go/../x",
            "opencode-go/a\n",
        ] {
            assert!(!go_model(value));
        }
    }
}
