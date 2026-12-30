//! Per-user prerequisites for the two adapters. Diagnostics never run project code.
use crate::{
    install,
    project::{self, Kind, Project},
};
use anyhow::{ensure, Result};
use clap::Args;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{activate, portable};

#[derive(Args, Default)]
pub struct Options {
    /// Instalar lo que falta en Windows x64. Pide confirmación
    #[arg(long)]
    install: bool,
    /// Preparar copias privadas en Windows aunque existan versiones del sistema
    #[arg(long, requires = "install")]
    portable: bool,
    /// Ejecutar además el setup del proyecto Roblox de confianza
    #[arg(long, requires = "install")]
    tools: bool,
    /// Ofrecer también Roblox Studio mediante WinGet en Windows
    #[arg(long, requires = "install")]
    studio: bool,
    /// Autorizar las descargas de la CLI. WinGet puede solicitar confirmación
    #[arg(long, requires = "install")]
    yes: bool,
    /// Diagnóstico para scripts, sin escribir ni descargar nada
    #[arg(long, conflicts_with = "install")]
    json: bool,
}

fn works(path: &Path, args: &[&str]) -> bool {
    let mut cmd = Command::new(path);
    project::local(&mut cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|exit| exit.success())
}

pub(super) fn python_ok(path: &Path) -> bool {
    works(
        path,
        &[
            "-I",
            "-c",
            "import sys,ssl,sqlite3; sys.exit(sys.version_info < (3,10))",
        ],
    )
}

#[derive(Debug)]
struct Tools {
    git: Option<PathBuf>,
    bash: Option<PathBuf>,
    python: Option<PathBuf>,
}
impl Tools {
    fn check() -> Self {
        #[cfg(windows)]
        let (git, bash, python) = (
            windows::git(),
            project::windows::git_bash(),
            project::windows::python(),
        );
        #[cfg(not(windows))]
        let (git, bash, python) = (
            Some(PathBuf::from("git")),
            Some(PathBuf::from("bash")),
            Some(PathBuf::from("python3")),
        );
        Self {
            git: git.filter(|p| works(p, &["--version"])),
            bash: bash.filter(|p| works(p, &["--noprofile", "--norc", "--version"])),
            python: python.filter(|p| python_ok(p)),
        }
    }

    fn ready(&self) -> bool {
        self.git.is_some() && self.bash.is_some() && self.python.is_some()
    }
    fn show(&self) {
        println!("Equipo · requisitos de SDD y Roblox");
        for (name, path) in [
            ("Git", &self.git),
            ("Bash para SDD", &self.bash),
            ("Python 3.10+", &self.python),
        ] {
            match path {
                Some(p) => println!(
                    "  ✓ {name:<16} {}",
                    project::clean(&p.display().to_string())
                ),
                None => println!("  – {name:<16} Falta o no es compatible"),
            }
        }
    }
}

#[cfg(windows)]
pub fn prepare() -> Result<bool> {
    if Tools::check().ready() {
        return Ok(true);
    }
    use std::io::IsTerminal;
    ensure!(
        std::io::stdin().is_terminal() && std::io::stderr().is_terminal(),
        "Faltan requisitos. Ejecuta harness deps --install --yes y repite el comando"
    );
    install_base(&Options {
        install: true,
        ..Default::default()
    })
}

#[cfg(windows)]
fn install_base(opt: &Options) -> Result<bool> {
    let tools = Tools::check();
    tools.show();
    let git =
        tools.git.is_none() || tools.bash.is_none() || opt.portable && portable("git").is_none();
    let python = tools.python.is_none() || opt.portable && portable("python").is_none();
    if git || python {
        println!("Instalación personal en {}", windows::root()?.display());
        if git {
            println!("  Git para Windows con Bash · 70 MB");
        }
        if python {
            println!("  Python 3.13 · 23 MB");
        }
        println!("Se verificará el SHA-256. El PATH de Windows se conserva.");
        if !opt.yes && !install::confirm("¿Descargar e instalar estos componentes?")? {
            println!("Cancelado. Puedes volver con harness deps --install");
            return Ok(false);
        }
        windows::install(git, python)?;
        activate()?;
        let installed = Tools::check();
        installed.show();
        ensure!(
            installed.ready(),
            "La comprobación falló. Revisa las rutas con harness deps"
        );
    }
    Ok(true)
}

pub fn run(base: &Path, kind: Option<Kind>, opt: Options) -> Result<i32> {
    ensure!(
        !opt.studio || cfg!(windows),
        "--studio requiere Windows y WinGet"
    );
    let game = if opt.tools {
        let p = Project::find(base, kind)?;
        ensure!(
            p.kind == Kind::Roblox,
            "--tools requiere un proyecto Roblox. Usa harness deps --install para la base de SDD"
        );
        Some(p)
    } else {
        None
    };
    let tools = Tools::check();
    if opt.json {
        println!(
            "{}",
            serde_json::json!({"ready":tools.ready(),"git":tools.git,"bash":tools.bash,"python":tools.python,"can_install":cfg!(all(windows,target_arch="x86_64"))})
        );
        return Ok(0);
    }
    #[cfg(windows)]
    if opt.install {
        if !install_base(&opt)? {
            return Ok(0);
        }
    } else {
        tools.show();
        if !tools.ready() {
            println!("Siguiente paso · harness deps --install");
            return Ok(0);
        }
    }
    #[cfg(not(windows))]
    {
        ensure!(!opt.portable, "--portable está disponible en Windows x64");
        tools.show();
        if !tools.ready() {
            println!("Instala Git, Bash y Python 3.10 o posterior con el gestor de tu sistema. Repite harness deps");
            return Ok(i32::from(opt.install));
        }
    }
    println!("Base lista para los dos harness.");
    if let Some(p) = game {
        println!("Roblox · el script setup de {} descargará herramientas en .rbx. Usa solo proyectos de confianza.",project::clean(&p.root.display().to_string()));
        if opt.yes || install::confirm("¿Ejecutar setup y verificar las herramientas del juego?")?
        {
            let status = p.run(&["setup"])?;
            if status != 0 {
                return Ok(status);
            }
        } else {
            return Ok(0);
        }
    } else if !opt.studio {
        if Project::find(base, kind).is_ok_and(|p| p.kind == Kind::Roblox) {
            println!("Para compilar el juego · harness deps --install --tools");
        } else {
            println!(
                "Siguiente paso · harness new para crear un proyecto o harness open para abrirlo"
            );
        }
    }
    #[cfg(windows)]
    if opt.studio {
        return windows::studio(opt.yes);
    }
    Ok(0)
}

pub fn interactive(base: &Path) -> Result<i32> {
    run(
        base,
        None,
        Options {
            install: cfg!(windows),
            ..Default::default()
        },
    )
}

pub fn python(base: &Path, args: Vec<std::ffi::OsString>) -> Result<i32> {
    #[cfg(windows)]
    let exe = project::windows::python().unwrap_or_default();
    #[cfg(not(windows))]
    let exe = PathBuf::from("python3");
    let mut cmd = Command::new(exe);
    project::local(&mut cmd)
        .current_dir(project::native(base))
        .args(["-X", "utf8"])
        .args(args);
    project::execute(&mut cmd)
}
