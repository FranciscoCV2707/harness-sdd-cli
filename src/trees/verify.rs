use super::*;
use std::{
    fmt,
    io::{Read, Seek, SeekFrom},
};

#[derive(Debug)]
struct Failed(String);
impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Falló la verificación local. {}", self.0)
    }
}
impl std::error::Error for Failed {}
pub fn test_failure(error: &anyhow::Error) -> bool {
    error.is::<Failed>()
}

pub(crate) fn test_configured(at: &Path) -> Result<bool> {
    let s = fs::read_to_string(at.join("init.config.sh"))?;
    Ok(s.lines()
        .filter_map(|line| line.trim().strip_prefix("TEST_CMD="))
        .next_back()
        .is_some_and(|rhs| {
            let cmd = rhs
                .split(" #")
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches(['\'', '"'])
                .trim();
            !matches!(cmd, "" | "true" | ":" | "exit 0" | "false")
        }))
}
fn passed(text: &str) -> bool {
    text.contains("TEST_CMD terminó correctamente")
        || text.contains("Tests pasados")
        || text
            .lines()
            .filter_map(|l| l.trim().strip_prefix("Pruebas acreditadas: "))
            .any(|n| n.trim().parse::<usize>().is_ok_and(|v| v > 0))
}
fn verify_tap(dir: &Path) -> Result<()> {
    let config = crate::roadmap::parse_json(&fs::read(dir.join("rbx.json"))?)?;
    let tests = config["tests"].as_array().context("Sin requisitos Luau")?;
    policy::regular(dir, "build/tests.tap")?;
    let report = fs::read_to_string(dir.join("build/tests.tap"))?;
    let mut lines = report.trim().lines().collect::<Vec<_>>();
    let plan = lines.pop().context("Falta el resultado de Luau")?;
    ensure!(
        !tests.is_empty() && plan == format!("1..{}", lines.len()),
        "El informe TAP está incompleto"
    );
    let mut seen = BTreeSet::new();
    for (i, line) in lines.iter().enumerate() {
        let prefix = format!("ok {} - ", i + 1);
        let (name, detail) = line
            .strip_prefix(&prefix)
            .and_then(|l| l.split_once(char::is_whitespace))
            .context("Caso TAP inválido")?;
        let valid_id = name.rsplit_once("-R").is_some_and(|(prefix, number)| {
            !prefix.is_empty()
                && prefix
                    .bytes()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-')
                && !number.is_empty()
                && !number.starts_with('0')
                && number.bytes().all(|c| c.is_ascii_digit())
        });
        let omitted = detail.split('#').skip(1).any(|part| {
            let directive = part.split_whitespace().next().unwrap_or("");
            directive.eq_ignore_ascii_case("skip") || directive.eq_ignore_ascii_case("todo")
        });
        ensure!(
            valid_id && seen.insert(name) && !detail.trim().is_empty() && !omitted,
            "Revisa las pruebas Luau duplicadas u omitidas"
        );
    }
    ensure!(
        tests
            .iter()
            .all(|t| t.as_str().is_some_and(|name| seen.contains(name))),
        "Faltan pruebas Luau en el resultado"
    );
    Ok(())
}

pub(super) fn test(p: &Project, dir: &Path) -> Result<()> {
    let exe = env::current_exe()?;
    run_checks(p, dir, &exe)
}

pub(super) fn run_checks(p: &Project, dir: &Path, exe: &Path) -> Result<()> {
    if p.kind == Kind::Sdd {
        ensure!(
            test_configured(dir)?,
            "Configura TEST_CMD con una suite real antes de integrar"
        );
    } else {
        ensure!(
            !dir.join("build/tests.tap").try_exists()?,
            "No se permiten informes TAP previos en Git"
        );
    }
    let mut log = tempfile::tempfile()?;
    let mut c = Command::new(exe);
    project::local(&mut c)
        .current_dir(project::native(dir))
        .args(["--kind", p.kind.label()])
        .env_remove("HARNESS_SKIP_TESTS")
        .env_remove("HARNESS_DEVELOPMENT")
        .env_remove("HARNESS_TEST_REPORT")
        .env("HARNESS_FRESH", "1")
        .env("RBX_SKILLS_OFFLINE", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", "/dev/null")
        .env("CARGO_BUILD_JOBS", "1")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?);
    if let Some(power) = p.power {
        use clap::ValueEnum;
        c.arg("--power")
            .arg(power.to_possible_value().unwrap().get_name());
    }
    let status = c
        .args(["supervise", "verify", "--timeout", "1200"])
        .status()?;
    let len = log.metadata()?.len();
    log.seek(SeekFrom::Start(len.saturating_sub(65536)))?;
    let mut bytes = Vec::new();
    log.take(65536).read_to_end(&mut bytes)?;
    let tail = String::from_utf8_lossy(&bytes);
    if !status.success() {
        let code = status.code().unwrap_or(130);
        // An infrastructure failure should not spend another AI turn.
        ensure!(
            !matches!(code, 74 | 75 | 124 | 126 | 127 | 130 | 137 | 143)
                && ![
                    "Error de supervisión",
                    "Permiso denegado",
                    "Permission denied",
                    "No space left on device",
                    "rustup could not choose a version",
                    "Ejecuta python harness.py setup",
                    "command not found",
                    "no se reconoce como un comando",
                    "is not recognized as an internal or external command",
                ].iter().any(|signal| tail.contains(signal)),
            "La supervisión se interrumpió (código {code}). Revisa herramientas, recursos y permisos"
        );
        // Logs may contain credentials. Do not relay full runner output.
        let summary = tail
            .lines()
            .rev()
            .find(|s| !s.trim().is_empty())
            .unwrap_or("");
        let message = if policy::sensitive(summary) {
            format!("Código {code}")
        } else {
            project::clean(summary).chars().take(200).collect()
        };
        return Err(Failed(message).into());
    }
    if p.kind == Kind::Sdd {
        ensure!(
            passed(&tail),
            "SDD no confirmó la ejecución de TEST_CMD. Revisa el perfil y el informe de pruebas"
        );
    } else {
        verify_tap(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdd_requires_a_test_command_and_positive_evidence() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("init.config.sh");
        for cmd in ["", "TEST_CMD=''", "TEST_CMD='true' # pending", "TEST_CMD=:"] {
            fs::write(&file, cmd)?;
            assert!(!test_configured(dir.path())?);
        }
        fs::write(file, "TEST_CMD='python -m unittest'\n")?;
        assert!(test_configured(dir.path())?);
        assert!(!passed("Pruebas acreditadas: 0\n"));
        assert!(passed("Pruebas acreditadas: 3\r\n"));
        assert!(passed("TEST_CMD terminó correctamente"));
        Ok(())
    }

    #[test]
    fn luau_requires_all_cases_without_skips_or_duplicates() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("build"))?;
        fs::write(root.join("rbx.json"), r#"{"tests":["RBX-003-R1"]}"#)?;
        let file = root.join("build/tests.tap");
        for tap in [
            "ok 1 - RBX-001-R1 otro\n1..1",
            "ok 1 - RBX-003-R1 salto #SKIP\n1..1",
            "ok 1 - RBX-003-R1 fallo #  todo pendiente\n1..1",
            "ok 1 - RBX-003-R1 único\n1..2",
            "ok 1 - RBX-003-R1 a\nok 2 - RBX-003-R1 b\n1..2",
        ] {
            fs::write(&file, tap)?;
            assert!(verify_tap(root).is_err());
        }
        fs::write(&file, "ok 1 - RBX-003-R1 pasa\r\n1..1\r\n")?;
        verify_tap(root)
    }
}
