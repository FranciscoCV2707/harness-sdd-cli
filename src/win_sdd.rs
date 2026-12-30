//! Native tools only. Windows' system bash.exe starts WSL, so never search for
//! "bash" directly or fall back to it when Git for Windows is missing.
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

fn on_path(name: &str) -> impl Iterator<Item = PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .collect::<Vec<_>>()
        .into_iter()
}

fn git_shell(root: &Path) -> Option<PathBuf> {
    let dir = root.join("usr/bin");
    ["bash.exe", "cygpath.exe", "sed.exe", "sha256sum.exe"]
        .iter()
        .all(|tool| dir.join(tool).is_file())
        .then(|| dir.join("bash.exe"))
}

pub fn git_bash() -> Option<PathBuf> {
    let git = crate::deps::portable("git")
        .into_iter()
        .chain(on_path("git.exe"))
        .filter(|exe| exe.is_file())
        .find_map(|exe| exe.ancestors().skip(2).take(2).find_map(git_shell));
    git.or_else(|| {
        ["ProgramFiles", "ProgramFiles(x86)"]
            .into_iter()
            .filter_map(env::var_os)
            .map(|base| PathBuf::from(base).join("Git"))
            .chain(env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("Programs/Git")))
            .find_map(|root| git_shell(&root))
    })
}

pub fn python() -> Option<PathBuf> {
    crate::deps::portable("python")
        .into_iter()
        .chain(on_path("python.exe"))
        .filter(|exe| {
            !exe.components()
                .any(|p| p.as_os_str().eq_ignore_ascii_case("WindowsApps"))
        })
        .find(|exe| exe.is_file())
}

// Rust's canonicalize returns extended-length paths. MSYS and Git's command
// line parser expect a drive letter or a normal UNC path instead.
pub fn native(path: &Path) -> PathBuf {
    let Some(value) = path.to_str() else {
        return path.into();
    };
    if let Some(unc) = value.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{unc}").into();
    }
    if let Some(drive) = value.strip_prefix(r"\\?\") {
        if drive.as_bytes().get(1) == Some(&b':') {
            return drive.into();
        }
    }
    path.into()
}

pub fn shell() -> Command {
    // Fail closed if discovery fails. An empty program cannot start WSL.
    let mut cmd = Command::new(git_bash().unwrap_or_default());
    let launch = include_str!("win_sdd/launch.sh").replace("\r\n", "\n");
    cmd.args(["--noprofile", "--norc", "-c", &launch, "harness"])
        .env_remove("MSYS2_ARG_CONV_EXCL")
        .env_remove("MSYS_NO_PATHCONV")
        .env_remove("MSYS2_ENV_CONV_EXCL")
        // Keep the command line below Git Bash's argument limit. launch.sh
        // consumes these values as data and unsets them before running scripts.
        .env("HARNESS_CLI_NATIVE", include_str!("win_sdd/native.py"))
        .env("HARNESS_CLI_JUNIT", include_str!("win_sdd/junit.py"))
        .env("HARNESS_CLI_GUARD", include_str!("win_sdd/guard.py"))
        .env("HARNESS_CLI_BRIDGE", include_str!("win_sdd/bridge.py"))
        .env("HARNESS_CLI_FILES", include_str!("win_sdd/files.py"))
        .env("HARNESS_CLI_PYTHON", python().unwrap_or_default())
        .env("HARNESS_JSON_RUNTIME", "python3")
        .env("LC_ALL", "C.UTF-8");
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_for_external_tools() {
        assert_eq!(
            native(Path::new(r"\\?\C:\Mi proyecto")),
            Path::new(r"C:\Mi proyecto")
        );
        assert_eq!(
            native(Path::new(r"\\?\UNC\server\share")),
            Path::new(r"\\server\share")
        );
        assert_eq!(native(Path::new(r"D:\abc")), Path::new(r"D:\abc"));
    }

    #[test]
    fn rejects_a_standalone_bash() -> std::io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let bin = tmp.path().join("usr/bin");
        std::fs::create_dir_all(&bin)?;
        std::fs::write(bin.join("bash.exe"), [])?;
        assert!(git_shell(tmp.path()).is_none());
        Ok(())
    }
}
