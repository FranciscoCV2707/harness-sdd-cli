//! Local checks never open an AI client or request paid work.
use crate::project::{self, Kind, Project};
use anyhow::{ensure, Result};
use clap::{Args, ValueEnum};
use std::process::Command;

#[derive(Clone, Copy, ValueEnum)]
enum Task {
    Check,
    Verify,
    Build,
    Watch,
}

#[derive(Args)]
pub struct Options {
    /// check y verify comprueban el proyecto. build compila Roblox. watch vigila cambios y vuelve a probar
    #[arg(value_enum, default_value = "check")]
    task: Task,
    /// Límite total de tiempo en segundos. Si se agota, detiene el grupo
    #[arg(long,default_value_t=86400,value_parser=clap::value_parser!(u32).range(1..=604800))]
    timeout: u32,
    /// Memoria máxima de todo el árbol en MiB, solo en Windows
    #[arg(long,value_parser=clap::value_parser!(u32).range(128..=1048576))]
    memory_mib: Option<u32>,
    /// Tiempo de CPU acumulado de todo el árbol en segundos, solo en Windows
    #[arg(long,value_parser=clap::value_parser!(u32).range(1..=60480000))]
    cpu_seconds: Option<u32>,
    /// Detener el trabajo si queda menos espacio libre en el proyecto o los temporales
    #[arg(long, default_value_t = 1024)]
    disk_mib: u32,
    /// Número de lecturas de watch
    #[arg(long,default_value_t=1440,value_parser=clap::value_parser!(u32).range(1..=10080))]
    cycles: u32,
    /// Tiempo mínimo entre lecturas de watch en segundos
    #[arg(long,default_value_t=60,value_parser=clap::value_parser!(u32).range(5..=3600))]
    interval: u32,
}

pub fn run(p: &Project, o: Options) -> Result<i32> {
    ensure!(
        cfg!(windows) || o.memory_mib.is_none() && o.cpu_seconds.is_none(),
        "--memory-mib y --cpu-seconds solo se aplican al grupo de procesos de Windows"
    );
    let mut cmd = guard()?;
    project::local(&mut cmd)
        .current_dir(project::native(&p.root))
        .arg(o.timeout.to_string())
        .arg(o.memory_mib.unwrap_or(0).to_string())
        .arg(o.cpu_seconds.unwrap_or(0).to_string())
        .arg(o.disk_mib.to_string())
        .arg(std::env::current_exe()?)
        .args(["--kind", p.kind.label()]);
    if let Some(power) = p.power {
        cmd.arg("--power")
            .arg(power.to_possible_value().unwrap().get_name());
    }
    match o.task {
        Task::Check => cmd.arg("check"),
        Task::Verify => cmd.args(["check", "--fresh"]),
        Task::Build => {
            ensure!(
                p.kind == Kind::Roblox,
                "build compila el juego de Roblox. En SDD configura BUILD_CMD y usa check"
            );
            cmd.arg("build")
        }
        Task::Watch => cmd.args([
            "night",
            "--audit",
            "--check",
            "--cycles",
            &o.cycles.to_string(),
            "--interval",
            &o.interval.to_string(),
        ]),
    };
    project::execute(&mut cmd)
}

/// Shared process-tree guard. Commands are passed as argv, never via a shell.
pub(crate) fn guard() -> Result<Command> {
    #[cfg(windows)]
    let cmd = {
        let py = project::windows::python()
            .ok_or_else(|| anyhow::anyhow!("Falta Python. Ejecuta harness deps --install"))?;
        let mut c = Command::new(py);
        c.env(
            "HARNESS_CLI_BASH",
            project::windows::git_bash().unwrap_or_default(),
        );
        c.args([
            "-I",
            "-X",
            "utf8",
            "-c",
            concat!(
                include_str!("win_sdd/native.py"),
                "\n",
                include_str!("supervise.py")
            ),
        ]);
        c
    };
    #[cfg(not(windows))]
    let cmd = {
        let mut c = Command::new("python3");
        c.args(["-I", "-X", "utf8", "-c", include_str!("supervise.py")]);
        c
    };
    Ok(cmd)
}
