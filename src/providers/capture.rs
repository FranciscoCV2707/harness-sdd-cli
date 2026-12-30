//! Callback for client-generated usage events. Never save a complete event:
//! statusLine can carry paths, session metadata and other private fields.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, IsTerminal, Read, Write},
};

const TTL: u64 = 300;
fn file(id: &str, base: &Path) -> Result<PathBuf> {
    ensure!(matches!(id, "claude" | "opencode"), "Usa claude u opencode");
    let state = journal::base()?;
    let root = Project::find(base, None).ok().map(|p| p.root);
    if let Some(project) = root.as_ref() {
        ensure!(
            !state.starts_with(project),
            "Usa HARNESS_STATE_DIR fuera del proyecto"
        );
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(&state)?;
    let dir = state.canonicalize()?;
    ensure!(
        state.symlink_metadata()?.is_dir()
            && root.is_none_or(|r| !dir.starts_with(r))
            && Project::find(&dir, None).is_err(),
        "Usa un directorio de estado privado fuera del proyecto"
    );
    Ok(dir.join(format!("quota-{id}.json")))
}

fn identity(id: &str, tool: &Program) -> Result<String> {
    let label = if id == "claude" {
        let (ok, msg) = tool.inspect(&["auth", "status", "--json"])?;
        let v = parse_json(msg.as_bytes())?;
        ensure!(
            ok && v["loggedIn"] == true
                && v["authMethod"] == "claude.ai"
                && v["apiProvider"] == "firstParty",
            "Se requiere una sesión personal de Claude.ai"
        );
        let email = v["email"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("Claude Code no expuso el identificador de cuenta")?;
        format!("{}|{}", email, v["orgId"].as_str().unwrap_or(""))
    } else {
        ensure!(
            tool.account(Agent::Opencode)?,
            "Inicia sesión con OpenCode Go"
        );
        // Most versions only expose provider labels. A different listing or
        // configuration invalidates the snapshot, not proof of a matching key.
        let (ok, msg) = tool.inspect(&["auth", "list"])?;
        ensure!(
            ok && !msg.trim().is_empty(),
            "OpenCode Go no pudo confirmar la sesión"
        );
        msg
    };
    Ok(format!("{:x}", Sha256::digest(label)))
}

fn load(id: &str, base: &Path) -> Result<Value> {
    let path = file(id, base)?;
    let meta = path.symlink_metadata().with_context(|| {
        format!("Falta la lectura de {id}. Configura harness quota-capture {id}")
    })?;
    ensure!(
        meta.is_file() && meta.len() <= 4096,
        "Lectura local de cuota no válida"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            meta.mode() & 0o077 == 0,
            "La lectura de cuota debe ser privada"
        );
    }
    let mut data = Vec::new();
    fs::File::open(path)?.take(4097).read_to_end(&mut data)?;
    ensure!(data.len() <= 4096, "Lectura de cuota demasiado grande");
    parse_json(&data)
}
pub(super) fn read(id: &str, tool: &Program, base: &Path) -> Result<Value> {
    let v = load(id, base)?;
    validate(id, &v, &identity(id, tool)?, journal::now()?)
}

fn validate(id: &str, v: &Value, fingerprint: &str, now: u64) -> Result<Value> {
    ensure!(
        v["client"] == id && v["identity"] == fingerprint,
        "Cambió la sesión. Actualiza la lectura de cuota"
    );
    let q = &v["quota"];
    let ts = q["observed"]
        .as_u64()
        .context("Lectura de cuota desconocida")?;
    let left = q["remaining"]
        .as_u64()
        .filter(|n| *n <= 100)
        .context("Cuota no válida")?;
    ensure!(
        ts <= now
            && now - ts < TTL
            && ["reset", "expires"].iter().all(
                |k| q[*k].as_u64().is_some_and(|t| t > now) || (q[*k].is_null() && left == 100)
            ),
        "La lectura de {id} venció. Actualízala antes de seguir"
    );
    let expires = q["expires"].as_u64().map_or(ts + TTL, |t| t.min(ts + TTL));
    let source = match (id, q["source"].as_str()) {
        ("claude", Some("Claude Code stream-json")) => "Claude Code stream-json",
        ("claude", _) => "Claude Code statusLine",
        _ => "OpenCode Go /usage (captura)",
    };
    Ok(json!({
        "remaining":left, "reset":q["reset"], "observed":ts,
        "expires":expires, "source":source,
    }))
}

pub fn capture(id: &str) -> Result<i32> {
    let base = env::current_dir()?;
    let path = file(id, &base)?;
    ensure!(
        !io::stdin().is_terminal(),
        "Redirige por entrada estándar la salida JSON de uso. No escribas claves"
    );
    let mut data = Vec::new();
    io::stdin().take(1_048_577).read_to_end(&mut data)?;
    let observed = journal::now()?;
    let measurement = (|| -> Result<Value> {
        ensure!(data.len() <= 1_048_576, "Evento de uso demasiado grande");
        let v = parse_json(&data)?;
        if id == "claude" {
            limits::claude(&v, observed)
        } else {
            limits::go(&v, observed)
        }
    })();
    // Never fall back to an older, more favorable measurement on bad input.
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().context("Falta el directorio de estado")?)?;
    let q = match measurement {
        Ok(v) => v,
        Err(e) => {
            tmp.write_all(b"{}")?;
            tmp.persist(&path)?;
            if id == "claude" {
                println!("Claude · cuota desconocida");
                return Ok(0);
            }
            return Err(e);
        }
    };
    let a = if id == "claude" {
        Agent::Claude
    } else {
        Agent::Opencode
    };
    let tool = Program::find(a, &base).context("Falta el cliente para vincular esta lectura")?;
    let fingerprint = identity(id, &tool)?;
    let record = json!({"client":id,"quota":q,"identity":fingerprint});
    serde_json::to_writer(&mut tmp, &record)?;
    tmp.flush()?;
    tmp.persist(path)?;
    println!("{} · queda {}%", a.name(), q["remaining"]);
    Ok(0)
}

// A background result may only refresh the snapshot used to authorize it.
// Never attach the previous session's event to a newly signed-in account.
pub(super) fn refresh(p: &Project, quota: Result<Value>) -> Result<()> {
    let path = file("claude", &p.root)?;
    let mut tmp =
        tempfile::NamedTempFile::new_in(path.parent().context("Falta el directorio de estado")?)?;
    let quota = match quota {
        Ok(q) => q,
        Err(e) => {
            tmp.write_all(b"{}")?;
            tmp.persist(path)?;
            return Err(e);
        }
    };
    let current = load("claude", &p.root)?;
    let (_, tool) = client("claude", &p.root)?;
    let fingerprint = identity("claude", &tool)?;
    ensure!(
        current["identity"] == fingerprint,
        "Cambió la sesión de Claude"
    );
    let record = json!({"client":"claude","quota":quota,"identity":fingerprint});
    serde_json::to_writer(&mut tmp, &record)?;
    tmp.flush()?;
    tmp.persist(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshots_are_scoped_sanitized_and_short_lived() {
        let record = json!({"client":"claude","identity":"user1","quota":{"remaining":75,"observed":1000,"reset":2000,"expires":1800,"source":"private","extra":"private"}});
        let clean = validate("claude", &record, "user1", 1020).unwrap();
        assert_eq!(clean["expires"], 1300);
        assert!(!clean.to_string().contains("private"));
        assert!(validate("claude", &record, "user1", 1300).is_err());
        assert!(validate("claude", &record, "user1", 999).is_err());
        assert!(validate("claude", &record, "user2", 1020).is_err());
        assert!(validate("opencode", &record, "user1", 1020).is_err());
    }
}
