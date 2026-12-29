//! Rebuild totals from the active ledger on every read. The index reuses
//! validated entries by content, never by mtime, file length or byte offset.
use super::*;
use crate::project::Kind;

fn folder(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        m => {
            ensure!(m?.is_dir(), "Carpeta de consumo enlazada o inválida");
            Ok(true)
        }
    }
}

fn field(v: &Value, key: &str) -> Result<u64> {
    v[key]
        .as_u64()
        .filter(|n| *n < 1_000_000_000_000)
        .with_context(|| format!("Medición inválida · {key}"))
}

fn decimal(s: &str) -> Result<u64> {
    ensure!(
        !s.is_empty() && s.len() <= 12 && s.bytes().all(|b| b.is_ascii_digit()),
        "Reserva inválida"
    );
    Ok(s.parse()?)
}

fn label(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 160
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_./:+-".contains(&b))
}

fn date(s: &str) -> bool {
    if s.len() != 10 || !s.is_ascii() || &s[4..5] != "-" || &s[7..8] != "-" {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (decimal(&s[0..4]), decimal(&s[5..7]), decimal(&s[8..])) else {
        return false;
    };
    let max = match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    y > 0 && d >= 1 && d <= max
}

fn parse(raw: Option<&[u8]>) -> Result<Option<Value>> {
    raw.map(|b| serde_json::from_slice(b).context("Recibo JSON inválido"))
        .transpose()
}

fn amount(v: &Value) -> Result<(u64, u64)> {
    Ok((field(v, "input_tokens")?, field(v, "output_tokens")?))
}

fn receipt(
    id: &str,
    client: &str,
    bill: Option<&[u8]>,
    observation: Option<&[u8]>,
    tsv: Option<&[u8]>,
) -> Result<Value> {
    let observed = parse(observation)?;
    let measured = observed.as_ref().map(amount).transpose()?;
    let local = if let Some(raw) = tsv {
        let line = std::str::from_utf8(raw)?.trim_end_matches(['\r', '\n']);
        let parts: Vec<_> = line.split('\t').collect();
        ensure!(parts.len() == 3, "Medición TSV inválida");
        Some((decimal(parts[0])?, decimal(parts[1])?, decimal(parts[2])?))
    } else {
        None
    };
    if let (Some((input, output)), Some((a, b, _))) = (measured, local) {
        ensure!((input, output) == (a, b), "Medición local contradictoria");
    }
    let Some(b) = parse(bill)? else {
        let observed = measured
            .or_else(|| local.map(|(a, b, _)| (a, b)))
            .map(|(a, b)| a + b);
        return Ok(json!({"observed":observed}));
    };
    let (input, output) = amount(&b)?;
    let charge = field(&b, "cost_micro_usd")?;
    let provider = b["provider"]
        .as_str()
        .filter(|s| label(s))
        .context("Proveedor de recibo inválido")?;
    let model = b["model"]
        .as_str()
        .filter(|s| label(s))
        .context("Modelo de recibo inválido")?;
    let hash = b["receipt_hash"]
        .as_str()
        .context("Falta el hash del recibo")?;
    ensure!(
        hash.len() == 64
            && hash
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)),
        "Hash de recibo inválido"
    );
    ensure!(
        b["round_id"] == id
            && b["client"] == client
            && (b["basis"] == "billed"
                || (b["basis"] == "included"
                    && matches!(client, "claude" | "codex")
                    && charge == 0
                    && b.get("charged_usd").is_none())),
        "Recibo inconsistente"
    );
    if let Some(o) = observed {
        let compatible = |key: &str, expected: &str| {
            o[key] == expected || matches!(o[key].as_str(), Some("unknown" | "multiple"))
        };
        ensure!(
            measured == Some((input, output))
                && compatible("provider", provider)
                && compatible("model", model),
            "El recibo contradice la observación local"
        );
    }
    ensure!(
        local.is_none_or(|v| v == (input, output, charge)),
        "El recibo contradice usage.tsv"
    );
    Ok(
        json!({"receipt":digest(format!("{provider}|{hash}").as_bytes()),
        "tokens":input+output,"charge":charge}),
    )
}

fn add(v: &mut Value, n: u64) -> Result<()> {
    *v = json!(v
        .as_u64()
        .unwrap_or(0)
        .checked_add(n)
        .context("Medición fuera de rango")?);
    Ok(())
}

pub(super) fn ledger(p: &Project, store: &Store) -> Result<Value> {
    let team = p.root.join(".agent-team");
    let root = team.join("usage");
    let raw = if folder(&team)? && folder(&root)? {
        read(&root.join("rounds.tsv"), 16 * 1024 * 1024)?.unwrap_or_default()
    } else {
        Vec::new()
    };
    let text = std::str::from_utf8(&raw)?.trim_start_matches('\u{feff}');
    let before = store.load("receipts.json")?;
    let mut index = json!({});
    let mut seen = BTreeSet::new();
    let mut out = json!({"rounds":0,"confirmed":0,"confirmed_tokens":0,"billed_micro_usd":0,
        "pending":0,"observed_tokens_pending":0,"reserved_tokens":0,"reused":0,
        "by_agent":{},"by_role":{},"by_day":{}});
    for (n, line) in text.lines().enumerate() {
        ensure!(n < 100_000, "Demasiadas rondas para la lectura local");
        let cols: Vec<_> = line.split('\t').collect();
        let &[id, day, _, role, client, hold, cost] = cols.as_slice() else {
            anyhow::bail!("Fila inválida en rounds.tsv · {}", n + 1);
        };
        ensure!(
            id.strip_prefix("round.").is_some_and(|s| !s.is_empty()
                && s.len() <= 128
                && s.bytes().all(|c| c.is_ascii_alphanumeric()))
                && date(day)
                && matches!(role, "implementer" | "reviewer" | "spec_author" | "query")
                && label(client),
            "Ronda inválida · {}",
            n + 1
        );
        ensure!(index.get(id).is_none(), "Ronda duplicada · {id}");
        let reserve = decimal(hold)?;
        decimal(cost)?;
        let dir = root.join(id);
        ensure!(folder(&dir)?, "Falta la carpeta de {id}");
        let bill = read(&dir.join("billed.json"), 16384)?;
        let observation = read(&dir.join("observed.json"), 16384)?;
        let local = read(&dir.join("usage.tsv"), 64)?;
        let mut fingerprint = Sha256::new();
        fingerprint.update(line.as_bytes());
        for bytes in [&bill, &observation, &local] {
            match bytes {
                Some(b) => {
                    fingerprint.update((b.len() as u64).to_le_bytes());
                    fingerprint.update(b);
                }
                None => fingerprint.update(u64::MAX.to_le_bytes()),
            }
        }
        let key = format!("{:x}", fingerprint.finalize());
        let entry = if before[id]["key"] == key {
            add(&mut out["reused"], 1)?;
            before[id].clone()
        } else {
            let mut item = receipt(
                id,
                client,
                bill.as_deref(),
                observation.as_deref(),
                local.as_deref(),
            )
            .with_context(|| format!("Revisa {id}"))?;
            item["key"] = json!(key);
            item
        };
        if let Some(proof) = entry["receipt"].as_str() {
            ensure!(seen.insert(proof.to_owned()), "Recibo duplicado · {id}");
            let tokens = entry["tokens"]
                .as_u64()
                .context("Índice de consumo dañado")?;
            add(&mut out["confirmed"], 1)?;
            add(&mut out["confirmed_tokens"], tokens)?;
            add(&mut out["billed_micro_usd"], field(&entry, "charge")?)?;
            for (group, name) in [("by_agent", client), ("by_role", role), ("by_day", day)] {
                add(&mut out[group][name], tokens)?;
            }
        } else {
            let observed = entry["observed"].as_u64().unwrap_or(0);
            add(&mut out["pending"], 1)?;
            add(&mut out["observed_tokens_pending"], observed)?;
            add(&mut out["reserved_tokens"], observed.max(reserve))?;
        }
        add(&mut out["rounds"], 1)?;
        index[id] = entry;
    }
    out["complete"] = json!(out["rounds"] != 0 && out["pending"] == 0);
    if index != before {
        store.save("receipts.json", &index)?;
    }
    Ok(out)
}

// Crew's cumulative per-ticket figure can include a review by another
// agent or a conservative reservation. Never add it to settled receipts.
pub(super) fn crew(p: &Project) -> Result<Value> {
    if p.kind != Kind::Roblox {
        return Ok(Value::Null);
    }
    let mut out = json!({"tickets":0,"reported_tokens":0,"uncertain":0});
    let mut dir = p.root.clone();
    for name in [".agent-team", "native", "crew"] {
        dir.push(name);
        if !folder(&dir)? {
            return Ok(out);
        }
    }
    for (i, entry) in fs::read_dir(dir)?.enumerate() {
        ensure!(i < 10_000, "Demasiados tickets de Crew");
        let entry = entry?;
        let id = entry.file_name().to_string_lossy().to_string();
        if id.len() != 24 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        ensure!(entry.file_type()?.is_dir(), "Ticket de Crew enlazado");
        let Some(raw) = read(&entry.path().join("record.json"), 256 * 1024)? else {
            continue;
        };
        let rec: Value = serde_json::from_slice(&raw)?;
        ensure!(rec["ticket"] == id, "Ticket de Crew inconsistente");
        add(&mut out["tickets"], 1)?;
        if rec["uncertain"] == true {
            add(&mut out["uncertain"], 1)?;
        } else {
            add(&mut out["reported_tokens"], field(&rec, "used")?)?;
        }
    }
    Ok(out)
}
