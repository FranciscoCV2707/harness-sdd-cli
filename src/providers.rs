//! Subscription clients used by the parallel coordinator. Inspecting quota
//! never starts a model turn. A caller must authorize the batch and confirm
//! overages are off independently of the measured percentage.
mod capture;
mod limits;
mod transport;

use crate::{
    assistant::clients::{go_model, Agent, Program},
    journal,
    project::Project,
};
use anyhow::{bail, ensure, Context, Result};
pub use capture::capture;
use serde_json::{json, Value};
use std::{
    env,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub const IDS: [&str; 4] = ["codex", "claude", "agy", "opencode"];

// Do not forward parsing diagnostics containing keys or client output.
fn parse_json(data: &[u8]) -> Result<Value> {
    crate::roadmap::parse_json(data)
        .map_err(|_| anyhow::anyhow!("Lectura de cuota no válida o con claves duplicadas"))
}

fn client(id: &str, base: &Path) -> Result<(Agent, Program)> {
    let a = match id {
        "codex" => Agent::Codex,
        "claude" => Agent::Claude,
        "agy" => Agent::Antigravity,
        "opencode" => Agent::Opencode,
        _ => bail!("Cliente desconocido"),
    };
    let tool = Program::find(a, base)
        .with_context(|| format!("Falta {id}. Configúralo con harness ai"))?;
    ensure!(
        tool.account(a)?,
        "Sesión de {id} sin confirmar. Compruébala en harness ai"
    );
    Ok((a, tool))
}

/// No live response means no capacity. A missing Go credential selects
/// the optional offline provider report. Failed requests never do.
pub fn quota(p: &Project, id: &str) -> Result<Value> {
    let (a, tool) = client(id, &p.root)?;
    match a {
        Agent::Codex => {
            let report = transport::codex(&tool)?;
            limits::codex(&report, journal::now()?)
        }
        Agent::Antigravity => {
            let (ok, raw) = tool.inspect(&["usage", "--json"])?;
            ensure!(
                ok,
                "No se pudo consultar agy usage --json con una sesión personal"
            );
            limits::agy(&parse_json(raw.as_bytes())?, journal::now()?)
        }
        Agent::Opencode if env::var_os("HARNESS_GO_USAGE_KEY").is_some() => {
            let report = transport::go(p)?;
            limits::go(&report, journal::now()?)
        }
        Agent::Claude | Agent::Opencode => capture::read(id, &tool, &p.root),
    }
}

fn agy_model() -> Result<String> {
    let model = env::var("HARNESS_AGY_MODEL").unwrap_or_else(|_| "gemini-4-hydrogen-medium".into());
    ensure!(
        model.starts_with("gemini-")
            && !model.contains("orchestrator")
            && model.len() <= 80
            && model
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b)),
        "Se requiere un modelo Gemini individual de tu plan. Revisa agy models y HARNESS_AGY_MODEL"
    );
    Ok(model)
}

/// Work in an already authorized, isolated checkout. The caller owns the
/// deadline, process group, tests, changed-file checks and final integration.
pub fn worker(
    p: &Project,
    id: &str,
    dir: &Path,
    prompt: &str,
    go_model_id: &str,
) -> Result<Command> {
    ensure!(
        !prompt.trim().is_empty()
            && !prompt.trim_start().starts_with(['-', '/'])
            && !prompt.contains('\0'),
        "Encargo de agente no válido"
    );
    let (a, tool) = client(id, &p.root)?;
    if id == "claude" || (id == "opencode" && env::var_os("HARNESS_GO_USAGE_KEY").is_none()) {
        let q = capture::read(id, &tool, &p.root)?;
        ensure!(q["remaining"] != 0, "Cliente sin cuota disponible");
    }
    let review = prompt.starts_with("REVIEW ONLY");
    let mut cmd = tool.command(dir);
    cmd.stdin(Stdio::null()).env("NO_COLOR", "1");
    for (key, _) in env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if ["_TOKEN", "_SECRET", "_PASSWORD", "_API_KEY", "_PRIVATE_KEY"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
        {
            cmd.env_remove(key);
        }
    }
    match a {
        Agent::Codex => {
            cmd.args([
                "exec",
                "-c",
                "forced_login_method=\"chatgpt\"",
                "-c",
                "model_provider=\"openai\"",
                "-c",
                "features.multi_agent=false",
                "--ephemeral",
                "--color",
                "never",
                "--sandbox",
                if review {
                    "read-only"
                } else {
                    "workspace-write"
                },
            ]);
        }
        Agent::Claude => {
            // Only file tools, no subagents or shell. The task was approved
            // separately. Background runs cannot answer interactive prompts.
            cmd.args([
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--strict-mcp-config",
                "--no-session-persistence",
                "--max-turns",
                "24",
                "--tools",
                if review {
                    "Read,Glob,Grep"
                } else {
                    "Read,Glob,Grep,Edit,Write"
                },
                "--permission-mode",
                if review { "plan" } else { "acceptEdits" },
            ]);
        }
        Agent::Antigravity => {
            cmd.args([
                "--mode",
                "default",
                "--model",
                &agy_model()?,
                "--output-format",
                "text",
                "-p",
            ]);
        }
        Agent::Opencode => {
            ensure!(
                go_model(go_model_id),
                "Elige un modelo incluido con el prefijo opencode-go/"
            );
            let (ok, raw) = tool.inspect(&["--version"])?;
            let version = raw
                .trim()
                .trim_start_matches("opencode ")
                .trim_start_matches('v');
            ensure!(
                ok && (version.starts_with("1.") || version.starts_with("2.")),
                "Se necesita OpenCode 1 o 2"
            );
            cmd.arg("run");
            if version.starts_with("2.") {
                cmd.arg("--standalone");
            } else {
                cmd.env("OPENCODE_CONFIG_CONTENT", json!({"model":go_model_id,"small_model":go_model_id,"enabled_providers":["opencode-go"],
                    "permission":{"external_directory":"deny","webfetch":"deny","websearch":"deny","task":"deny","bash":"deny"}
                }).to_string());
            }
            cmd.args([
                "--format",
                "json",
                "--agent",
                if review { "plan" } else { "build" },
                "--model",
                go_model_id,
            ]);
        }
    }
    cmd.arg(prompt);
    Ok(cmd)
}

/// Never treat an echoed prompt or a tool's stdout as a review verdict.
pub fn render_output(p: &Project, id: &str, raw: &str) -> Result<String> {
    if id == "opencode" {
        return go_stream(raw);
    }
    if id != "claude" {
        return Ok(raw.to_owned());
    }
    let (answer, observation) = claude_stream(raw, journal::now()?)?;
    if let Some(q) = observation {
        capture::refresh(p, q)?;
    }
    answer.context("Claude no devolvió un resultado final válido")
}

// In both OpenCode 1 and 2 a text event can be the last event. A
// step_finish is optional, and tool calls must invalidate an earlier verdict.
fn go_stream(raw: &str) -> Result<String> {
    let mut answer = String::new();
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let event = parse_json(line.as_bytes()).context("Respuesta de OpenCode no válida")?;
        match event["type"].as_str() {
            Some("error") => bail!("OpenCode informó de un error"),
            Some("step_start" | "tool_use") => answer.clear(),
            Some("text") if event["part"]["type"] == "text" => {
                if !answer.is_empty() {
                    answer.push('\n');
                }
                answer.push_str(
                    event["part"]["text"]
                        .as_str()
                        .context("Texto de OpenCode no válido")?,
                );
            }
            _ => {}
        }
    }
    ensure!(
        !answer.trim().is_empty(),
        "Falta la respuesta final de OpenCode"
    );
    Ok(answer)
}

fn claude_stream(raw: &str, now: u64) -> Result<(Option<String>, Option<Result<Value>>)> {
    let mut answer = None;
    let mut usage: Option<Result<Value>> = None;
    let mut completed = false;
    for line in raw.lines().filter(|l| !l.trim().is_empty()) {
        let event = parse_json(line.as_bytes()).context("Respuesta de Claude no válida")?;
        match event["type"].as_str() {
            Some("rate_limit_event") => {
                let info = &event["rate_limit_info"];
                if usage.as_ref().is_some_and(|q| q.is_err()) {
                    continue;
                }
                if info["isUsingOverage"] == true
                    || info.get("status").is_some_and(|s| s != "allowed")
                {
                    usage = Some(Err(anyhow::anyhow!(
                        "Claude indicó un límite o consumo adicional. Revisa tu plan"
                    )));
                } else if info.get("unifiedWindows").is_some()
                    && info["isUsingOverage"] == false
                    && info["status"] == "allowed"
                {
                    usage = Some(limits::claude_event(info, now));
                }
            }
            Some("result") => {
                ensure!(!completed, "Resultado duplicado de Claude");
                completed = true;
                if event["is_error"] == false && event["subtype"] == "success" {
                    answer = event["result"].as_str().map(str::to_owned);
                }
            }
            _ => {}
        }
    }
    Ok((answer, usage))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn go_requires_final_assistant_text() {
        let raw = r#"{"type":"text","part":{"type":"text","text":"HARNESS_REVIEW_OK"}}
{"type":"tool_use","part":{"type":"tool","text":"HARNESS_REVIEW_OK"}}"#;
        assert!(go_stream(raw).is_err());
        assert_eq!(
            go_stream(&format!(
                "{raw}\n{}",
                r#"{"type":"text","part":{"type":"text","text":"error"}}"#
            ))
            .unwrap(),
            "error"
        );
    }
    #[test]
    fn review_uses_only_final_result_not_the_prompt_or_tools() {
        let raw = r#"{"type":"user","message":"HARNESS_REVIEW_OK"}
{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","isUsingOverage":false,"unifiedWindows":{"five_hour":{"status":"allowed","utilization":0.25,"resetsAt":2000},"seven_day":{"status":"allowed","utilization":0.1,"resetsAt":2000}}}}
{"type":"result","is_error":false,"subtype":"success","result":"error"}"#;
        let (out, quota) = claude_stream(raw, 1000).unwrap();
        assert_eq!(out.as_deref(), Some("error"));
        assert_eq!(quota.unwrap().unwrap()["remaining"], 75);
        assert!(
            claude_stream(&raw.replace("Overage\":false", "Overage\":true"), 1000)
                .unwrap()
                .1
                .unwrap()
                .is_err()
        );
        assert!(claude_stream(
            r#"{"type":"assistant","message":"HARNESS_REVIEW_OK"}"#,
            1000
        )
        .unwrap()
        .0
        .is_none());
    }
}
