//! Accept only recognizable measurements. Missing evidence never means 100%.
//! Every adapter reports the most constrained included window, not a sum.
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};

fn utc(s: &str) -> Option<u64> {
    // The two ISO timestamps used here (Go and Gemini) are UTC, with optional
    // fractional seconds. Refuse local time, nonexistent dates and leap seconds.
    let s = s.strip_suffix('Z').or_else(|| s.strip_suffix("+00:00"))?;
    let (t, frac) = s.split_once('.').map_or((s, None), |(a, b)| (a, Some(b)));
    if !t.is_ascii()
        || t.len() != 19
        || &t[4..5] != "-"
        || &t[7..8] != "-"
        || &t[10..11] != "T"
        || &t[13..14] != ":"
        || &t[16..17] != ":"
        || frac
            .is_some_and(|f| f.is_empty() || f.len() > 9 || !f.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let num = |part: &str| {
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse::<u64>().ok())
            .flatten()
    };
    let (year, month, day) = (num(&t[..4])?, num(&t[5..7])?, num(&t[8..10])?);
    let (hour, min, sec) = (num(&t[11..13])?, num(&t[14..16])?, num(&t[17..])?);
    if !(1970..=2286).contains(&year)
        || !(1..=12).contains(&month)
        || hour >= 24
        || min >= 60
        || sec >= 60
    {
        return None;
    }
    let leap = |y: u64| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let months = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let index = month as usize - 1;
    if !(1..=months[index]).contains(&day) {
        return None;
    }
    let days: u64 = (1970..year)
        .map(|y| if leap(y) { 366 } else { 365 })
        .sum::<u64>()
        + months[..index].iter().sum::<u64>()
        + day
        - 1;
    Some(((days * 24 + hour) * 60 + min) * 60 + sec)
}

#[derive(Default)]
struct Limits {
    lowest: Option<(u64, Option<u64>)>,
    expires: Option<u64>,
    blocked: bool,
}
fn percentage(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|n| (0.0..=100.).contains(n))
        .context("Porcentaje de cuota inválido")
}
impl Limits {
    fn add(&mut self, now: u64, left: f64, at: &Value) -> Result<()> {
        ensure!((0.0..=100.).contains(&left), "Cuota fuera de rango");
        let reset = if at.is_null() && left == 100. {
            None
        } else {
            let ts = at
                .as_u64()
                .or_else(|| at.as_str().and_then(utc))
                .filter(|t| *t > now && *t < 10_000_000_000)
                .context("Falta un reinicio de cuota válido y futuro")?;
            self.expires = Some(self.expires.map_or(ts, |x| x.min(ts)));
            Some(ts)
        };
        // Round down fractional availability, and prefer the later reset on ties.
        let percent = left.floor() as u64;
        if self
            .lowest
            .is_none_or(|(p, r)| percent < p || (percent == p && reset > r))
        {
            self.lowest = Some((percent, reset));
        }
        Ok(())
    }
    fn finish(self, source: &str, now: u64) -> Result<Value> {
        let (remaining, reset) = self
            .lowest
            .context("El cliente no informó ventanas de cuota")?;
        Ok(
            json!({"remaining":if self.blocked{0}else{remaining},"reset":reset,"source":source,"observed":now,"expires":self.expires}),
        )
    }
}

pub(super) fn codex(v: &Value, now: u64) -> Result<Value> {
    let mut m = Limits {
        blocked: v.get("ordinaryUsageAllowed").is_some_and(|b| b != true),
        ..Default::default()
    };
    let mut buckets = vec![];
    if !v["rateLimits"].is_null() {
        buckets.push(&v["rateLimits"]);
    }
    if !v["rateLimitsByLimitId"].is_null() {
        buckets.push(
            v["rateLimitsByLimitId"]
                .get("codex")
                .context("No aparece el límite general de Codex")?,
        );
    }
    for data in buckets {
        ensure!(
            data.is_object() && (data["limitId"].is_null() || data["limitId"] == "codex"),
            "Se necesita el cupo personal de Codex"
        );
        m.blocked |= !data["rateLimitReachedType"].is_null();
        for key in ["primary", "secondary"] {
            let row = &data[key];
            if !row.is_null() {
                m.add(
                    now,
                    100. - percentage(&row["usedPercent"])?,
                    &row["resetsAt"],
                )?;
            }
        }
    }
    m.finish("codex app-server", now)
}

pub(super) fn agy(v: &Value, now: u64) -> Result<Value> {
    let mut m = Limits::default();
    ensure!(
        v["status"] == "SUCCESS",
        "Antigravity no pudo consultar el uso"
    );
    let groups = v["command"]["data"]["groups"]
        .as_array()
        .context("Formato desconocido de agy usage --json")?;
    // The worker is pinned to Gemini. Other model groups can have different
    // windows or be metered separately, so they do not confer eligibility.
    let mut gemini = groups.iter().filter(|g| g["name"] == "Gemini Models");
    let group = gemini.next().context("No hay cuota incluida de Gemini")?;
    ensure!(gemini.next().is_none(), "Grupo de cuota Gemini repetido");
    for row in group["buckets"]
        .as_array()
        .context("Sin límites de Gemini")?
    {
        ensure!(
            matches!(row["window"].as_str(), Some("5h" | "weekly")),
            "Ventana de Gemini desconocida"
        );
        let fraction = percentage(&row["remaining_fraction"])?;
        ensure!(fraction <= 1.0, "Fracción de cuota fuera de rango");
        // A new window may have no reset time until the first request.
        let reset = &row["reset_time"];
        let reset = if reset == "" { &Value::Null } else { reset };
        m.add(now, fraction * 100., reset)?;
    }
    m.finish("agy usage --json", now)
}

pub(super) fn go(v: &Value, now: u64) -> Result<Value> {
    let mut m = Limits::default();
    for key in ["rolling", "weekly", "monthly"] {
        let row = &v["usage"][key];
        match row["status"].as_str() {
            Some("ok") => {}
            Some("rate-limited") => m.blocked = true,
            _ => bail!("OpenCode Go no informó los tres límites"),
        }
        m.add(now, 100. - percentage(&row["percent"])?, &row["resetsAt"])?;
    }
    m.finish("OpenCode Go /usage", now)
}

pub(super) fn claude(v: &Value, now: u64) -> Result<Value> {
    let mut m = Limits::default();
    let limits = &v["rate_limits"];
    ensure!(
        limits.is_object() && limits.get("spend_limit").is_none(),
        "Falta rate_limits de la suscripción de Claude"
    );
    for key in ["five_hour", "seven_day"] {
        let row = &limits[key];
        if !row.is_null() {
            m.add(
                now,
                100. - percentage(&row["used_percentage"])?,
                &row["resets_at"],
            )?;
        }
    }
    m.finish("Claude Code statusLine", now)
}

pub(super) fn claude_event(info: &Value, now: u64) -> Result<Value> {
    let mut m = Limits::default();
    for key in ["five_hour", "seven_day"] {
        let row = &info["unifiedWindows"][key];
        if !row.is_null() {
            let used = percentage(&row["utilization"])?;
            ensure!(
                row["status"] == "allowed" && used <= 1.,
                "Claude no confirmó la cuota incluida"
            );
            m.add(now, 100. - used * 100., &row["resetsAt"])?;
        }
    }
    m.finish("Claude Code stream-json", now)
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: u64 = 1_800_000_000;
    #[test]
    fn timestamp_format_is_utc() {
        assert_eq!(utc("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(utc("2024-02-29T00:00:00.120+00:00"), Some(1709164800));
        for bad in [
            "2025-02-29T00:00:00Z",
            "2026-01-01T00:00:00",
            "2026-01-00T10:01:00Z",
            "2026-01-0xT10:01:00Z",
            "2027-01-01T10:01:00.Z",
        ] {
            assert_eq!(utc(bad), None);
        }
    }
    #[test]
    fn keep_worst_window_and_reject_extra_spend() {
        let mut data = json!({"rateLimits":{"primary":{"usedPercent":20,"resetsAt":NOW+10},"secondary":{"usedPercent":63.7,"resetsAt":NOW+30}}});
        let quota = codex(&data, NOW).unwrap();
        assert_eq!(quota["remaining"], 36);
        assert_eq!(quota["reset"], NOW + 30);
        assert_eq!(quota["expires"], NOW + 10);
        data["ordinaryUsageAllowed"] = json!(false);
        assert_eq!(codex(&data, NOW).unwrap()["remaining"], 0);
        data["rateLimits"]["primary"]["resetsAt"] = json!(NOW);
        assert!(codex(&data, NOW).is_err());
        let mut data = json!({"rate_limits":{"five_hour":{"used_percentage":20,"resets_at":NOW+10},"seven_day":{"used_percentage":84,"resets_at":NOW+20}}});
        assert_eq!(claude(&data, NOW).unwrap()["remaining"], 16);
        data["rate_limits"]["spend_limit"] = json!({});
        assert!(claude(&data, NOW).is_err());
    }
    #[test]
    fn google_never_borrows_a_different_model_group() {
        let mut data = json!({"status":"SUCCESS","command":{"data":{"groups":[{"name":"Gemini Models","buckets":[{"window":"5h","remaining_fraction":1,"reset_time":""},{"window":"weekly","remaining_fraction":0.2,"reset_time":"2030-01-03T12:00:00Z"}]}]}}});
        assert_eq!(agy(&data, NOW).unwrap()["remaining"], 20);
        data["command"]["data"]["groups"][0]["name"] = json!("Otro");
        assert!(agy(&data, NOW).is_err());
    }
    #[test]
    fn open_code_needs_all_windows() {
        let row = json!({"percent":2,"status":"ok","resetsAt":"2030-01-03T12:00:00Z"});
        let mut data = json!({"usage":{"rolling":row,"weekly":row,"monthly":row}});
        data["usage"]["monthly"]["percent"] = json!(95);
        assert_eq!(go(&data, NOW).unwrap()["remaining"], 5);
        data["usage"]["weekly"]["status"] = json!("rate-limited");
        assert_eq!(go(&data, NOW).unwrap()["remaining"], 0);
        data["usage"]["monthly"] = Value::Null;
        assert!(go(&data, NOW).is_err());
    }
}
