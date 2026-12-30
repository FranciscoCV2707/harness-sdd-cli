//! Bound untrusted machine output, suppress client diagnostics (account IDs,
//! addresses and keys can appear there), use a clean working directory.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, ChildStdout},
    sync::mpsc,
    thread,
    time::Duration,
};

const MAX: u64 = 1_048_576;
type Rpc = BufReader<std::io::Take<ChildStdout>>;

struct Probe(Child);
impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn receive(stream: &mut Rpc, expected: u64) -> Result<Value> {
    let mut line = Vec::new();
    for _ in 0..64 {
        line.clear();
        ensure!(
            stream.read_until(b'\n', &mut line)? > 0 && line.last() == Some(&b'\n'),
            "Respuesta incompleta de Codex"
        );
        let v = parse_json(&line)?;
        if v["id"] == expected {
            ensure!(
                v["error"].is_null() && v["result"].is_object(),
                "Codex no pudo consultar la cuota"
            );
            return Ok(v["result"].clone());
        }
    }
    bail!("Demasiados mensajes en la consulta de Codex")
}

fn rpc(mut input: ChildStdin, output: ChildStdout) -> Result<Value> {
    let mut stream = BufReader::new(output.take(MAX));
    let req = json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"harness_sdd_cli","title":"Harness SDD CLI","version":env!("CARGO_PKG_VERSION")}}});
    writeln!(input, "{req}")?;
    input.flush()?;
    receive(&mut stream, 1)?;
    writeln!(input, r#"{{"method":"initialized","params":{{}}}}"#)?;
    writeln!(
        input,
        r#"{{"id":2,"method":"account/rateLimits/read","params":{{}}}}"#
    )?;
    input.flush()?;
    receive(&mut stream, 2)
}

pub(super) fn codex(tool: &Program) -> Result<Value> {
    let temp = tempfile::tempdir()?;
    let mut probe = Probe(
        tool.command(temp.path())
            .args([
                "app-server",
                "--listen",
                "stdio://",
                "-c",
                "forced_login_method=\"chatgpt\"",
                "-c",
                "model_provider=\"openai\"",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?,
    );
    let input = probe.0.stdin.take().context("Falta la entrada de Codex")?;
    let output = probe.0.stdout.take().context("Falta la salida de Codex")?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let _ = tx.send(rpc(input, output));
    });
    rx.recv_timeout(Duration::from_secs(15))
        .context("Codex tardó demasiado en consultar la cuota")?
}

fn go_key() -> Result<String> {
    let key = env::var("HARNESS_GO_USAGE_KEY").context("Falta la clave personal de Go")?;
    ensure!(
        (8..=2048).contains(&key.len())
            && key
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || b".~_+/=-".contains(&ch)),
        "Revisa HARNESS_GO_USAGE_KEY. No incluyas comillas, espacios ni el prefijo Bearer"
    );
    Ok(key)
}

fn curl() -> Result<PathBuf> {
    // Never accept a project's curl script or follow redirects with a credential.
    #[cfg(windows)]
    let bin = PathBuf::from(env::var_os("SystemRoot").context("Falta SystemRoot")?)
        .join("System32/curl.exe");
    #[cfg(not(windows))]
    let bin = PathBuf::from("/usr/bin/curl");
    ensure!(
        bin.is_absolute() && bin.is_file(),
        "No se encontró curl del sistema para consultar Go"
    );
    Ok(bin)
}
pub(super) fn go(p: &Project) -> Result<Value> {
    let bin = curl()?;
    ensure!(
        !bin.canonicalize()?.starts_with(&p.root),
        "Se necesita curl fuera del proyecto"
    );
    let temp = tempfile::tempdir()?;
    let mut cmd = Command::new(bin);
    cmd.current_dir(temp.path()).env_clear();
    #[cfg(windows)]
    for k in ["SystemRoot", "WINDIR", "TEMP", "TMP"] {
        if let Some(value) = env::var_os(k) {
            cmd.env(k, value);
        }
    }
    let key = go_key()?;
    // Header is sent through an anonymous pipe. curl -q ignores .curlrc.
    let mut probe = Probe(
        cmd.args([
            "-q",
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--max-time",
            "15",
            "--connect-timeout",
            "6",
            "--max-filesize",
            "65536",
            "--header",
            "@-",
            "https://opencode.ai/inference/go/v1/usage",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?,
    );
    {
        let mut pipe = probe
            .0
            .stdin
            .take()
            .context("No se abrió la entrada de curl")?;
        writeln!(pipe, "Authorization: Bearer {key}")?;
    }
    let out = probe
        .0
        .stdout
        .take()
        .context("No se obtuvo respuesta de Go")?;
    let mut bytes = Vec::new();
    out.take(65537).read_to_end(&mut bytes)?;
    ensure!(bytes.len()<=65536 && probe.0.wait()?.success(), "No se pudo confirmar la cuota de Go. Revisa la conexión y la clave personal del suscriptor");
    parse_json(&bytes)
}
