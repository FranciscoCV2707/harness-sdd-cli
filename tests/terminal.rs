use anyhow::{ensure, Context, Result};
#[cfg(unix)]
use portable_pty::{CommandBuilder, PtySize};
use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    path::PathBuf,
    process::{Command, Output},
    time::Duration,
};

#[cfg(unix)]
use std::{sync::mpsc, thread, time::Instant};

const BIN: &str = env!("CARGO_BIN_EXE_harness");
const LIMIT: Duration = Duration::from_secs(6);

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    state: PathBuf,
}

impl Fixture {
    fn new() -> Result<Self> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("proyecto de prueba");
        let state = tmp.path().join("estado local");
        fs::create_dir_all(root.join("scripts"))?;
        fs::create_dir_all(root.join("tools/rbx"))?;
        for file in ["init.config.sh", "scripts/harness", "harness.py"] {
            fs::write(root.join(file), "")?;
        }
        Ok(Self {
            _tmp: tmp,
            root,
            state,
        })
    }

    fn command(&self, kind: &str) -> Command {
        let mut cmd = Command::new(BIN);
        cmd.env("HARNESS_STATE_DIR", &self.state)
            .env("OPENAI_API_KEY", "NEVER_EXPOSE")
            .arg("-C")
            .arg(&self.root)
            .args(["--kind", kind, "terminal"]);
        cmd
    }

    fn output(&self, kind: &str, args: &[&str]) -> Result<Output> {
        let mut command = self.command(kind);
        command.args(args);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(command.output());
        });
        Ok(rx
            .recv_timeout(Duration::from_secs(15))
            .with_context(|| format!("Tiempo agotado en terminal {kind} {args:?}"))??)
    }

    fn json(&self, kind: &str, args: &[&str]) -> Result<Value> {
        let out = self.output(kind, args)?;
        ensure!(
            out.status.success(),
            "{args:?} {:?}",
            String::from_utf8_lossy(&out.stderr)
        );
        Ok(serde_json::from_slice(&out.stdout)?)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for kind in ["roblox", "sdd"] {
            let _ = self.output(kind, &["stop", "unit"]);
        }
    }
}

#[test]
fn sessions_are_private_exclusive_and_scoped_by_adapter() -> Result<()> {
    let f = Fixture::new()?;
    assert!(!f.output("sdd", &["start", "../unsafe"])?.status.success());
    assert!(!f
        .command("sdd")
        .env("HARNESS_STATE_DIR", &f.root)
        .args(["start", "unit"])
        .output()?
        .status
        .success());
    assert_eq!(f.json("sdd", &["list"])?, serde_json::json!([]));
    let started = f.json("sdd", &["start", "unit"])?;
    assert_eq!(started["state"], "running");
    assert!(started.get("key").is_none());
    assert!(!f.output("sdd", &["start", "unit"])?.status.success());
    assert_eq!(f.json("roblox", &["list"])?, serde_json::json!([]));
    let folder = fs::read_dir(&f.state)?
        .next()
        .context("state")??
        .path()
        .join("terminals");
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(folder.metadata()?.mode() & 0o077, 0);
    }
    let endpoint: Value = serde_json::from_slice(&fs::read(folder.join("session-unit.json"))?)?;
    let mut stranger =
        TcpStream::connect(("127.0.0.1", endpoint["port"].as_u64().unwrap() as u16))?;
    stranger.set_read_timeout(Some(LIMIT))?;
    stranger.read_exact(&mut [0; 32])?;
    stranger.write_all(b"00000000000000000000000000000000X")?;
    assert!(stranger.read_exact(&mut [0]).is_err());
    assert_eq!(f.json("sdd", &["list"])?[0]["pid"], started["pid"]);
    let second = f.json("roblox", &["start", "unit"])?;
    assert_ne!(started["pid"], second["pid"]);
    f.json("sdd", &["stop", "unit"])?;
    assert_eq!(f.json("sdd", &["list"])?, serde_json::json!([]));
    // A stale record has no owner lock. Clearing it must not contact any PID.
    fs::write(
        folder.join("session-unit.json"),
        serde_json::to_vec(&endpoint)?,
    )?;
    assert_eq!(f.json("sdd", &["list"])?[0]["state"], "stale");
    f.json("sdd", &["stop", "unit"])?;
    assert_eq!(f.json("roblox", &["list"])?[0]["pid"], second["pid"]);
    f.json("roblox", &["stop", "unit"])?;
    Ok(())
}

#[cfg(unix)]
fn interact(f: &Fixture, command: &str, expected: &str, disconnect: bool) -> Result<()> {
    let size = PtySize {
        rows: 24,
        cols: 80,
        ..Default::default()
    };
    let pair = portable_pty::native_pty_system().openpty(size)?;
    let mut cmd = CommandBuilder::new(BIN);
    cmd.arg("-C");
    cmd.arg(&f.root);
    cmd.args(["--kind", "sdd", "terminal", "attach", "unit"]);
    cmd.env("HARNESS_STATE_DIR", &f.state);
    let mut input = pair.master.take_writer()?;
    let mut output = pair.master.try_clone_reader()?;
    let mut client = pair.slave.spawn_command(cmd)?;
    drop(pair.slave);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut buf = [0; 4096];
        while let Ok(n) = output.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + LIMIT;
    let wait = |expected: &str| -> Result<()> {
        let mut text = String::new();
        while !text.contains(expected) {
            let bytes = rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .with_context(|| format!("waiting for {expected:?}, received {text:?}"))?;
            text.push_str(&String::from_utf8_lossy(&bytes));
        }
        Ok(())
    };
    wait("\x1b[?1049h")?;
    assert_eq!(f.json("sdd", &["list"])?[0]["attached"], true);
    pair.master.resize(PtySize {
        rows: 29,
        cols: 91,
        ..Default::default()
    })?;
    thread::sleep(Duration::from_millis(100));
    input.write_all(command.as_bytes())?;
    input.flush()?;
    wait(expected)?;
    if disconnect {
        input.write_all(&[0x1d])?;
        input.flush()?;
    }
    loop {
        if let Some(exit) = client.try_wait()? {
            ensure!(exit.success(), "attach failed: {exit}");
            return Ok(());
        }
        if Instant::now() > deadline {
            client.kill()?;
            anyhow::bail!("attach did not return");
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
#[cfg(unix)]
fn real_pty_resize_detach_reattach_and_exit() -> Result<()> {
    let f = Fixture::new()?;
    f.json("sdd", &["start", "unit"])?;
    interact(
        &f,
        "V=survived; echo $V-$HARNESS_SPEND_POLICY-$OPENAI_API_KEY-$(stty size)\r",
        "survived-subscription--29 91",
        true,
    )?;
    assert_eq!(f.json("sdd", &["list"])?[0]["attached"], false);
    interact(
        &f,
        "echo $V-again; sleep .2; exit\r",
        "survived-again",
        false,
    )?;
    assert_eq!(f.json("sdd", &["list"])?, serde_json::json!([]));
    Ok(())
}
