//! Only the selected CLI. No shell, project scripts, automatic upgrades or account setup.
use super::clients::Agent;

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
use std::{path::Path, process::Command};

// Checked against the x64 installers in microsoft/winget-pkgs. The desktop
// applications (in particular Google.AntigravityIDE) are different products.
#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn package(agent: Agent) -> &'static str {
    match agent {
        Agent::Codex => "OpenAI.Codex",
        Agent::Claude => "Anthropic.ClaudeCode",
        Agent::Antigravity => "Google.AntigravityCLI",
        Agent::Opencode => "Anomaly.OpenCode",
    }
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn alias(local: &Path) -> std::path::PathBuf {
    local
        .join("Microsoft")
        .join("WindowsApps")
        .join("winget.exe")
}

#[cfg(any(test, all(windows, target_arch = "x86_64")))]
fn command(agent: Agent, local: &Path, system: &Path, work: &Path) -> Option<Command> {
    if ![local, system, work].iter().all(|p| p.is_absolute()) {
        return None;
    }
    let mut cmd = Command::new(alias(local));
    crate::project::local(&mut cmd)
        .current_dir(work)
        .env("PATH", system.join("System32"))
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .env_remove("PYTHONPATH")
        .args([
            "install",
            "--id",
            package(agent),
            "--exact",
            "--source",
            "winget",
            "--no-upgrade",
        ]);
    Some(cmd)
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(super) fn offer(agent: Agent) -> anyhow::Result<()> {
    use std::{env, fs, os::windows::fs::MetadataExt, path::PathBuf};

    let (Some(local), Some(system)) = (env::var_os("LOCALAPPDATA"), env::var_os("SystemRoot"))
    else {
        return Ok(());
    };
    let local = PathBuf::from(local);
    let system = Path::new(&system);
    if !local.is_absolute() || !system.is_absolute() {
        return Ok(());
    }
    // The WindowsApps execution alias is a reparse point, not an ordinary
    // executable or a symlink injected into the checkout or PATH.
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    if !fs::symlink_metadata(alias(&local)).is_ok_and(|m| {
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 && !m.is_symlink() && !m.is_dir()
    }) {
        println!("No se encontró el alias de WinGet. Usa el enlace oficial de instalación.");
        return Ok(());
    }
    println!("WinGet puede descargar {} y sus dependencias. Revisa las condiciones que muestre. No se inicia sesión ni se compra un plan.", package(agent));
    if crate::install::confirm("¿Instalar esta CLI con WinGet?")? {
        let work = tempfile::tempdir_in(&local)?;
        let Some(mut cmd) = command(agent, &local, system, work.path()) else {
            return Ok(());
        };
        match crate::project::execute(&mut cmd) {
            Ok(0) => println!(
                "Abre otra terminal, ejecuta harness ai y elige {} para iniciar sesión.",
                agent.name()
            ),
            Ok(code) => println!(
                "WinGet terminó con código {code}. Revisa su mensaje o usa el enlace oficial."
            ),
            Err(error) => println!("No se pudo iniciar WinGet ({error}). Usa el enlace oficial."),
        }
    }
    Ok(())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub(super) fn offer(_: Agent) -> anyhow::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_cli_only_with_isolated_working_directory() {
        let root = tempfile::tempdir().unwrap();
        let local = root.path().join("User Data");
        let system = root.path().join("Windows");
        let work = root.path().join("empty");
        for (agent, id) in [
            (Agent::Codex, "OpenAI.Codex"),
            (Agent::Claude, "Anthropic.ClaudeCode"),
            (Agent::Antigravity, "Google.AntigravityCLI"),
            (Agent::Opencode, "Anomaly.OpenCode"),
        ] {
            let cmd = command(agent, &local, &system, &work).unwrap();
            assert_eq!(
                Path::new(cmd.get_program()),
                local.join("Microsoft/WindowsApps/winget.exe")
            );
            assert_eq!(cmd.get_current_dir(), Some(work.as_path()));
            assert_eq!(
                cmd.get_args().collect::<Vec<_>>(),
                [
                    "install",
                    "--id",
                    id,
                    "--exact",
                    "--source",
                    "winget",
                    "--no-upgrade"
                ]
            );
            assert!(cmd
                .get_envs()
                .any(|(k, v)| k == "PATH" && v == Some(system.join("System32").as_os_str())));
            assert!(cmd
                .get_envs()
                .any(|(k, v)| k == "OPENAI_API_KEY" && v.is_none()));
        }
        assert!(command(Agent::Codex, Path::new("."), &system, &work).is_none());
    }
}
