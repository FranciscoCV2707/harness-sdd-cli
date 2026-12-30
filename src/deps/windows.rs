//! Use pinned, relocatable Windows x64 binaries. Never call a package manager,
//! mutate the registry or launch a downloaded file before verifying it.
use anyhow::{ensure, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

struct Package {
    dir: &'static str,
    url: &'static str,
    size: u64,
    digest: &'static str,
    executable: &'static str,
}

const GIT: Package = Package {
    dir:"Git-2.56.1.2",
    url:"https://github.com/git-for-windows/git/releases/download/v2.56.1.windows.2/PortableGit-2.56.1.2-64-bit.7z.exe",
    size:69576064,
    digest:"61c3b2828a05e801c8b0f70abfd6df3d8af8c25dfd117d96aadb28f6f326f391",
    executable:"cmd/git.exe",
};
const PYTHON: Package = Package {
    dir:"Python-3.13.18",
    url:"https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.13.18%2B20261215-x86_64-pc-windows-msvc-install_only_stripped.tar.gz",
    size:22419587,
    digest:"8eeb270d51cc9cd544cb6c314719f170b251859b61016ec7915494d016ef5932",
    executable:"python/python.exe",
};
pub fn root() -> Result<PathBuf> {
    let base = match env::var_os("HARNESS_RUNTIME_DIR") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env::var_os("LOCALAPPDATA").context("No se encontró LOCALAPPDATA")?)
            .join(r"HarnessSDD\runtime"),
    };
    ensure!(
        base.is_absolute(),
        "HARNESS_RUNTIME_DIR debe ser una ruta absoluta"
    );
    Ok(base)
}
fn managed(dir: &Path, pkg: &Package) -> Option<PathBuf> {
    let exe = dir.join(pkg.executable);
    (exe.is_file() && fs::read_to_string(dir.join(".harness-sha256")).ok()? == pkg.digest)
        .then_some(exe)
}
pub fn portable(name: &str) -> Option<PathBuf> {
    let pkg = match name {
        "git" => &GIT,
        "python" => &PYTHON,
        _ => return None,
    };
    managed(&root().ok()?.join(pkg.dir), pkg)
}
pub fn git() -> Option<PathBuf> {
    portable("git").or_else(|| {
        env::split_paths(&env::var_os("PATH").unwrap_or_default())
            .filter(|d| d.is_absolute())
            .map(|d| d.join("git.exe"))
            .find(|p| p.is_file())
    })
}

// Scoped to this process and children. An open panel's next CLI action also
// re-evaluates the markers, even when another process installed the runtime.
pub fn activate() -> Result<()> {
    root()?;
    let mut paths = Vec::new();
    for name in ["git", "python"] {
        if let Some(exe) = portable(name) {
            paths.push(exe.parent().unwrap().to_owned());
        }
    }
    if !paths.is_empty() {
        let old = env::var_os("PATH").unwrap_or_default();
        for path in env::split_paths(&old) {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        env::set_var("PATH", env::join_paths(paths)?);
    }
    Ok(())
}

fn verify(path: &Path, pkg: &Package) -> Result<()> {
    let mut file = fs::File::open(path)?;
    ensure!(
        file.metadata()?.len() == pkg.size,
        "Tamaño incorrecto para {}",
        pkg.dir
    );
    let mut hash = Sha256::new();
    io::copy(&mut file, &mut hash)?;
    ensure!(
        format!("{:x}", hash.finalize()) == pkg.digest,
        "SHA-256 incorrecto para {}",
        pkg.dir
    );
    Ok(())
}

fn unpack(base: &Path, system: &Path, pkg: &Package) -> Result<()> {
    let dest = base.join(pkg.dir);
    ensure!(
        !dest.try_exists()?,
        "{} ya existe. Revisa su contenido o usa otra carpeta en HARNESS_RUNTIME_DIR",
        dest.display()
    );
    let stage = tempfile::tempdir_in(base)?;
    let git = pkg.dir == GIT.dir;
    let archive = stage
        .path()
        .join(if git { "git.7z.exe" } else { "python.tar.gz" });
    // PortableGit is a 7z SFX with its own InstallPath (%%S/PortableGit).
    // Keep the verified extractor in an empty staging directory and use its
    // embedded destination. The regular 7z CLI's -o is ignored by this SFX.
    let dir = stage.path().join(if git { "PortableGit" } else { "files" });
    if !git {
        fs::create_dir(&dir)?;
    }
    println!("Descargando {} desde GitHub…", pkg.dir);
    let mut curl = Command::new(system.join("curl.exe"));
    let status = crate::project::local(&mut curl)
        .current_dir(stage.path())
        .args([
            "-q",
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--retry",
            "3",
            "--connect-timeout",
            "20",
            "--max-time",
            "300",
            "--max-filesize",
        ])
        .arg(pkg.size.to_string())
        .arg("--output")
        .arg(&archive)
        .arg(pkg.url)
        .status()
        .context("Windows necesita curl.exe en System32")?;
    ensure!(status.success(),"No se pudo descargar {}. Comprueba la conexión a github.com y release-assets.githubusercontent.com y repite harness deps --install",pkg.dir);
    verify(&archive, pkg)?;
    println!("SHA-256 correcto · extrayendo {}", pkg.dir);
    let mut extract = if git {
        let mut sfx = Command::new(&archive);
        sfx.args(["-y", "-gm2"]);
        sfx
    } else {
        let mut tar = Command::new(system.join("tar.exe"));
        tar.arg("-xzf").arg(&archive).arg("-C").arg(&dir);
        tar
    };
    let result = crate::project::local(&mut extract)
        .current_dir(stage.path())
        .status()
        .context("Falta el extractor de Windows. Comprueba tar.exe en System32")?;
    ensure!(
        result.success(),
        "Falló la extracción de {} ({result})",
        pkg.dir
    );
    let exe = dir.join(pkg.executable);
    ensure!(
        exe.is_file(),
        "No se encontró {} después de la extracción",
        exe.display()
    );
    if git {
        for tool in [exe, dir.join("usr/bin/bash.exe")] {
            let output = crate::project::local(&mut Command::new(&tool))
                .current_dir(&dir)
                .arg("--version")
                .output()
                .with_context(|| format!("No se pudo ejecutar {}", tool.display()))?;
            ensure!(
                output.status.success(),
                "Error al comprobar {} ({}) · {}",
                tool.display(),
                output.status,
                crate::project::clean(&String::from_utf8_lossy(&output.stderr))
            );
        }
    } else {
        ensure!(
            super::python_ok(&exe),
            "Falló la comprobación de {}",
            pkg.dir
        );
    }
    fs::write(dir.join(".harness-sha256"), pkg.digest)?;
    fs::rename(&dir, &dest).with_context(|| format!("No se pudo activar {}", dest.display()))?;
    Ok(())
}

pub fn install(git: bool, python: bool) -> Result<()> {
    ensure!(
        cfg!(target_arch = "x86_64"),
        "Las descargas automáticas requieren Windows x64"
    );
    let base = root()?;
    let system =
        PathBuf::from(env::var_os("SystemRoot").context("Falta SystemRoot")?).join("System32");
    ensure!(system.is_absolute(), "SystemRoot no válido");
    fs::create_dir_all(&base)?;
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(base.join("install.lock"))?;
    lock.try_lock().context("Ya hay una instalación en curso")?;
    if git {
        unpack(&base, &system, &GIT)?;
    }
    if python {
        unpack(&base, &system, &PYTHON)?;
    }
    Ok(())
}

fn studio_command(appdata: &Path) -> Command {
    // Launch the user App Installer alias by its full path. Never resolve an
    // executable of the same name supplied by the current project.
    let mut cmd = Command::new(appdata.join(r"Microsoft\WindowsApps\winget.exe"));
    cmd.current_dir(appdata).args([
        "install",
        "--id",
        "Roblox.RobloxStudio",
        "--exact",
        "--source",
        "winget",
        "--no-upgrade",
    ]);
    cmd
}

pub(super) fn studio(yes: bool) -> Result<i32> {
    let appdata = PathBuf::from(env::var_os("LOCALAPPDATA").context("Falta LOCALAPPDATA")?);
    ensure!(
        appdata.is_absolute(),
        "LOCALAPPDATA debe ser una ruta absoluta"
    );
    let versions = appdata.join(r"Roblox\Versions");
    if versions.read_dir().is_ok_and(|mut dirs| {
        dirs.any(|d| d.is_ok_and(|e| e.path().join("RobloxStudioBeta.exe").is_file()))
    }) {
        println!("Roblox Studio ya está instalado.");
        return Ok(0);
    }
    println!("Opcional · instalar Roblox Studio con WinGet (Roblox.RobloxStudio). El instalador puede pedirte que revises sus condiciones.");
    if !yes && !crate::install::confirm("¿Abrir la instalación de Roblox Studio?")? {
        return Ok(0);
    }
    let result=crate::project::local(&mut studio_command(&appdata)).status()
        .context("No se pudo abrir WinGet. Comprueba el Instalador de aplicación de Windows o visita https://create.roblox.com/")?;
    ensure!(result.success(),"WinGet no completó la instalación ({result}). Revisa los mensajes o usa https://create.roblox.com/");
    println!("Abre Roblox Studio e inicia sesión para probar el juego.");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_incomplete_and_corrupted_archives_before_launch() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let file = temp.path().join("payload");
        let pkg = Package { size: 3, ..GIT };
        fs::write(&file, b"ab")?;
        assert!(verify(&file, &pkg).is_err());
        fs::write(&file, b"abc")?;
        assert!(verify(&file, &pkg)
            .unwrap_err()
            .to_string()
            .contains("SHA-256"));
        assert!(managed(temp.path(), &pkg).is_none());
        Ok(())
    }

    #[test]
    fn studio_is_optional_and_never_auto_accepts_terms() {
        let root = Path::new(r"C:\Runtime");
        let cmd = studio_command(root);
        assert_eq!(
            cmd.get_program(),
            root.join(r"Microsoft\WindowsApps\winget.exe")
        );
        assert_eq!(
            cmd.get_args().collect::<Vec<_>>(),
            [
                "install",
                "--id",
                "Roblox.RobloxStudio",
                "--exact",
                "--source",
                "winget",
                "--no-upgrade"
            ]
        );
    }
}
