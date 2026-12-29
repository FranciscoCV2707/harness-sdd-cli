use super::*;
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize};
use std::{
    net::TcpListener,
    sync::{mpsc, Arc, Mutex},
};
use vt100::{MouseProtocolEncoding, MouseProtocolMode, Parser};

struct Screen {
    parser: Parser,
    master: Box<dyn MasterPty + Send>,
    revision: u64,
    activity: u64,
}

#[derive(Clone)]
struct Console {
    view: Arc<Mutex<Screen>>,
    keys: mpsc::SyncSender<Vec<u8>>,
}

struct Shell(Box<dyn Child + Send + Sync>);

impl Drop for Shell {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn shell_command(p: &Project) -> CommandBuilder {
    #[cfg(unix)]
    let mut shell = {
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.arg("-i");
        cmd.env("HISTFILE", "/dev/null");
        cmd
    };
    #[cfg(windows)]
    let mut shell = {
        let system = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let mut cmd = CommandBuilder::new(system.join("System32").join("cmd.exe"));
        cmd.arg("/D");
        cmd
    };
    let mut env = Command::new("harness");
    for (key, value) in project::local(&mut env).get_envs() {
        match value {
            Some(v) => shell.env(key, v),
            None => shell.env_remove(key),
        }
    }
    shell.env("TERM", "xterm-256color");
    shell.cwd(&p.root);
    shell
}

fn open(p: &Project) -> Result<(Shell, Console)> {
    let size = PtySize {
        rows: 24,
        cols: 80,
        ..Default::default()
    };
    let pair = portable_pty::native_pty_system().openpty(size)?;
    let mut output = pair.master.try_clone_reader()?;
    let mut input = pair.master.take_writer()?;
    let shell = Shell(pair.slave.spawn_command(shell_command(p))?);
    drop(pair.slave);
    let view = Arc::new(Mutex::new(Screen {
        parser: Parser::new(size.rows, size.cols, 256),
        master: pair.master,
        revision: 1,
        activity: journal::now()?,
    }));
    let (keys, rx) = mpsc::sync_channel::<Vec<u8>>(16);
    #[cfg(windows)]
    let cursor = keys.clone();
    let reader = view.clone();
    thread::spawn(move || {
        let mut buf = [0; 8192];
        #[cfg(windows)]
        let mut initial = Vec::<u8>::new();
        loop {
            match output.read(&mut buf) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    // ConPTY requests the initial cursor position. It can block
                    // before cmd.exe prints its first prompt without a response.
                    #[cfg(windows)]
                    if initial.len() < 2048 {
                        let len = (2048 - initial.len()).min(n);
                        initial.extend_from_slice(&buf[..len]);
                        if initial.windows(4).any(|s| s == b"\x1b[6n") {
                            let _ = cursor.try_send(b"\x1b[1;1R".to_vec());
                            initial.resize(2048, 0);
                        }
                    }
                    let Ok(mut view) = reader.lock() else { break };
                    view.parser.process(&buf[..n]);
                    view.revision += 1;
                    view.activity = journal::now().unwrap_or_default();
                }
            }
        }
    });
    // A child that stops reading must never block the supervisor or the stop command.

    thread::spawn(move || {
        for data in rx {
            if input.write_all(&data).and_then(|_| input.flush()).is_err() {
                break;
            }
        }
    });
    Ok((shell, Console { view, keys }))
}

impl Console {
    fn session(&self, mut stream: TcpStream) -> Result<()> {
        configure(&stream, TIMEOUT)?;
        stream.write_all(&[ATTACH])?;
        let mut revision = 0;
        let mut offset = 0usize;
        loop {
            let rows = u16::from_be_bytes(read(&mut stream)?).clamp(2, 150);
            let cols = u16::from_be_bytes(read(&mut stream)?).clamp(2, 350);
            let [scroll] = read(&mut stream)?;
            let len = u32::from_be_bytes(read(&mut stream)?) as usize;
            ensure!(len <= MAX_INPUT, "Entrada demasiado grande");
            if len > 0 {
                let mut buf = vec![0; len];
                stream.read_exact(&mut buf)?;
                self.keys
                    .try_send(buf)
                    .map_err(|_| anyhow::anyhow!("Entrada saturada"))?;
            }
            let (flags, frame) = {
                let mut view = self.view.lock().unwrap();
                if view.parser.screen().size() != (rows, cols) {
                    view.master.resize(PtySize {
                        rows,
                        cols,
                        ..Default::default()
                    })?;
                    view.parser.set_size(rows, cols);
                    view.revision += 1;
                    offset = 0;
                }
                if len > 0 {
                    view.activity = journal::now()?;
                }
                let previous = offset;
                // vt100 0.15 expects an offset no larger than the visible page.
                offset = if len > 0 {
                    0
                } else {
                    offset
                        .saturating_add_signed(scroll as i8 as isize)
                        .min(rows as usize)
                };
                let changed = revision != view.revision || previous != offset;
                revision = view.revision;
                let parser = &mut view.parser;
                parser.set_scrollback(offset);
                offset = parser.screen().scrollback();
                let screen = parser.screen();
                let flags = screen.application_cursor() as u8
                    | (screen.bracketed_paste() as u8) << 1
                    | ((screen.mouse_protocol_mode() != MouseProtocolMode::None
                        && screen.mouse_protocol_encoding() == MouseProtocolEncoding::Sgr)
                        as u8)
                        << 2;
                // Reconstruct the screen. Never relay raw OSCs, title or clipboard writes.
                let frame = if changed {
                    screen.contents_formatted()
                } else {
                    Vec::new()
                };
                parser.set_scrollback(0);
                (flags, frame)
            };
            ensure!(frame.len() <= MAX_FRAME, "Pantalla demasiado grande");
            stream.write_all(&[flags])?;
            stream.write_all(&(frame.len() as u32).to_be_bytes())?;
            stream.write_all(&frame)?;
        }
    }
}

fn secret() -> Result<String> {
    let mut raw = [0; 16];
    getrandom::fill(&mut raw)
        .map_err(|e| anyhow::anyhow!("No se pudo crear una clave local: {e}"))?;
    Ok(format!("{:032x}", u128::from_be_bytes(raw)))
}

fn authenticate(stream: &mut TcpStream, hello: &str, key: &str) -> Result<u8> {
    configure(stream, Duration::from_millis(250))?;
    stream.write_all(hello.as_bytes())?;
    let bytes = read::<33>(stream)?;
    ensure!(&bytes[..32] == key.as_bytes(), "Cliente desconocido");
    Ok(bytes[32])
}

pub(super) fn serve(p: &Project, name: &str) -> Result<()> {
    let path = path(p, name, true)?;
    let guard = lock(&path)?.context("Sesión en uso")?;
    if path.try_exists()? {
        endpoint(p, &path)?;
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    listener.set_nonblocking(true)?;
    let key = secret()?;
    let hello = secret()?;
    let (mut shell, console) = open(p)?;
    let record = json!({"project":p.description(),"pid":std::process::id(),"shell_pid":shell.0.process_id(),
        "port":listener.local_addr()?.port(),"key":key,"hello":hello});
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer(&mut tmp, &record)?;
    tmp.flush()?;
    tmp.persist(&path)?;
    let mut client: Option<thread::JoinHandle<()>> = None;
    let mut ack = None;
    while shell.0.try_wait()?.is_none() {
        let mut stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        stream.set_nonblocking(false)?;
        let Ok(op) = authenticate(&mut stream, &hello, &key) else {
            continue;
        };
        let attached = client.as_ref().is_some_and(|h| !h.is_finished());
        match op {
            STATUS => {
                let activity = console.view.lock().unwrap().activity;
                let _ = stream
                    .write_all(&[attached as u8])
                    .and_then(|_| stream.write_all(&activity.to_be_bytes()));
            }
            STOP => {
                #[cfg(unix)]
                if let Some(group) = console
                    .view
                    .lock()
                    .unwrap()
                    .master
                    .process_group_leader()
                    .filter(|g| *g > 1)
                {
                    // SAFETY: the group is reported by our own PTY, never read from disk.
                    unsafe {
                        libc::killpg(group, libc::SIGHUP);
                    }
                }
                ack = Some(stream);
                break;
            }
            ATTACH if !attached => {
                let console = console.clone();
                client = Some(thread::spawn(move || {
                    let _ = console.session(stream);
                }));
            }
            _ => {
                let _ = stream.write_all(b"!");
            }
        }
    }
    drop(shell);
    fs::remove_file(path)?;
    drop(guard);
    if let Some(mut stream) = ack {
        stream.write_all(&[STOP])?;
    }
    Ok(())
}
