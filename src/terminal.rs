//! One detached supervisor per PTY. Only endpoint credentials live on disk.
//! The shell, its screen and all keyboard input stay in user processes.
mod client;
mod server;

use crate::{
    journal,
    project::{self, Project},
    team,
};
use anyhow::{bail, ensure, Context, Result};
use clap::Subcommand;
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    io::{self, IsTerminal, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};

#[derive(Subcommand)]
pub enum TerminalCmd {
    /// Crear una consola local en segundo plano
    Start { name: String },
    /// Mostrar sesiones del proyecto y su actividad en JSON
    List,
    /// Conectar teclado y pantalla. Ctrl+] o Ctrl+5 vuelve sin cerrar
    Attach { name: String },
    /// Cerrar la consola y el trabajo en primer plano
    Stop { name: String },
    #[command(hide = true)]
    Serve { name: String },
}

pub fn run(p: &Project, op: TerminalCmd) -> Result<i32> {
    match op {
        TerminalCmd::Start { name } => println!("{}", start(p, &name)?),
        TerminalCmd::List => println!("{}", json!(list(p)?)),
        TerminalCmd::Attach { name } => attach(p, &name)?,
        TerminalCmd::Stop { name } => {
            stop(p, &name)?;
            println!("{}", json!({"name":name, "state":"stopped"}));
        }
        TerminalCmd::Serve { name } => server::serve(p, &name)?,
    }
    Ok(0)
}

const MAX_INPUT: usize = 128 * 1024;
const MAX_FRAME: usize = 4 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(2);
const ATTACH: u8 = b'A';
const STOP: u8 = b'X';
const STATUS: u8 = b'?';

fn directory(p: &Project, create: bool) -> Result<PathBuf> {
    let dir = journal::directory(p)?.join("terminals");
    if create {
        // Resolve existing ancestors before creating anything, including paths
        // beneath a symlink or a Windows verbatim path.
        if let Some(base) = dir.ancestors().find(|p| p.exists()) {
            ensure!(
                !base.canonicalize()?.starts_with(&p.root),
                "Guarda las sesiones fuera del proyecto"
            );
        }
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
    }
    if dir.try_exists()? {
        let meta = fs::symlink_metadata(&dir)?;
        ensure!(
            meta.is_dir() && !dir.canonicalize()?.starts_with(&p.root),
            "Directorio de terminales inseguro"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // SAFETY: geteuid has no arguments and cannot fail.
            ensure!(
                meta.mode() & 0o077 == 0 && meta.uid() == unsafe { libc::geteuid() },
                "Se necesita un directorio privado (0700)"
            );
        }
    }
    Ok(dir)
}

fn path(p: &Project, name: &str, create: bool) -> Result<PathBuf> {
    let name = team::id(name)?;
    Ok(directory(p, create)?.join(format!("session-{name}.json")))
}

fn lock(path: &Path) -> Result<Option<File>> {
    let path = path.with_extension("lock");
    if let Ok(meta) = fs::symlink_metadata(&path) {
        ensure!(meta.is_file(), "Bloqueo enlazado");
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn endpoint(p: &Project, path: &Path) -> Result<Value> {
    let meta = fs::symlink_metadata(path).context("Sesión inexistente")?;
    ensure!(meta.is_file() && meta.len() <= 32768, "Sesión inválida");
    let record: Value = serde_json::from_reader(File::open(path)?.take(32768))?;
    ensure!(
        record["project"] == p.description(),
        "Sesión de otro proyecto"
    );
    Ok(record)
}

fn read<const N: usize>(stream: &mut TcpStream) -> io::Result<[u8; N]> {
    let mut buf = [0; N];
    stream.read_exact(&mut buf)?;
    Ok(buf)
}

fn configure(stream: &TcpStream, timeout: Duration) -> io::Result<()> {
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.set_nodelay(true)
}

fn connect(record: &Value, op: u8) -> Result<TcpStream> {
    let port = u16::try_from(record["port"].as_u64().context("Puerto inválido")?)?;
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_millis(300))?;
    configure(&stream, TIMEOUT)?;
    // An old port may have been reused by an unrelated listener.
    let hello = read::<32>(&mut stream)?;
    ensure!(
        Some(hello.as_slice()) == record["hello"].as_str().map(str::as_bytes),
        "Servidor inesperado"
    );
    let key = record["key"]
        .as_str()
        .filter(|s| s.len() == 32)
        .context("Clave inválida")?;
    stream.write_all(key.as_bytes())?;
    stream.write_all(&[op])?;
    Ok(stream)
}

fn status(name: &str, record: &Value) -> Result<Value> {
    let mut stream = connect(record, STATUS)?;
    let [attached] = read(&mut stream)?;
    let activity = u64::from_be_bytes(read(&mut stream)?);
    Ok(json!({"name":name,"state":"running","attached":attached==1,
        "pid":record["pid"],"shell_pid":record["shell_pid"],"last_activity":activity}))
}

pub fn list(p: &Project) -> Result<Vec<Value>> {
    let dir = directory(p, false)?;
    let mut sessions = Vec::new();
    if !dir.try_exists()? {
        return Ok(sessions);
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let Some(name) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("session-"))
            .and_then(|s| s.strip_suffix(".json"))
            .and_then(|s| team::id(s).ok())
        else {
            continue;
        };
        let Ok(record) = endpoint(p, &path) else {
            continue;
        };
        let state = if lock(&path)?.is_some() {
            "stale"
        } else if let Ok(info) = status(name, &record) {
            sessions.push(info);
            continue;
        } else {
            "unavailable"
        };
        sessions.push(json!({"name":name,"state":state,"attached":false,"pid":record["pid"],"last_activity":null}));
    }
    sessions.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(sessions)
}

pub fn start(p: &Project, name: &str) -> Result<Value> {
    let path = path(p, name, true)?;
    ensure!(lock(&path)?.is_some(), "La sesión {name} ya está abierta");
    let mut cmd = Command::new(std::env::current_exe()?);
    project::local(&mut cmd)
        .arg("-C")
        .arg(&p.root)
        .args(["--kind", p.kind.label(), "terminal", "serve", name])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: setsid is async-signal-safe. The supervisor owns no controlling tty.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Never retain the caller's output pipes in the detached supervisor.
        cmd.creation_flags(0x0000_0008 | 0x0000_0200)
            .inherit_handles(false);
    }
    let mut owner = cmd.spawn()?;
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if owner.try_wait()?.is_some() {
            bail!("El supervisor no pudo abrir la consola {name}. Comprueba el nombre y el soporte de PTY")
        }
        if let Ok(record) = endpoint(p, &path) {
            if record["pid"] == owner.id() {
                if let Ok(info) = status(name, &record) {
                    // A long-running TUI can outlive its supervisor.
                    thread::spawn(move || owner.wait());
                    return Ok(info);
                }
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    let _ = owner.kill();
    let _ = owner.wait();
    bail!("La consola no respondió al inicio")
}

pub fn stop(p: &Project, name: &str) -> Result<()> {
    let path = path(p, name, false)?;
    let record = endpoint(p, &path)?;
    if let Some(_guard) = lock(&path)? {
        fs::remove_file(path)?;
        return Ok(());
    }
    let mut stream = connect(&record, STOP)?;
    ensure!(
        read::<1>(&mut stream)? == [STOP],
        "No se pudo cerrar la consola"
    );
    Ok(())
}

pub fn attach(p: &Project, name: &str) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "attach necesita una terminal interactiva"
    );
    let path = path(p, name, false)?;
    let record = endpoint(p, &path)?;
    ensure!(lock(&path)?.is_none(), "La consola ya terminó");
    let mut stream = connect(&record, ATTACH)?;
    ensure!(
        read::<1>(&mut stream)? == [ATTACH],
        "La consola ya está conectada a otro cliente"
    );
    client::interact(stream)
}
