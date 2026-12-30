//! Append only the tests specified in the approved game plan. The workers do
//! not race to edit the shared runner. Each candidate is built on the tested tip.
use super::*;
use crate::{roadmap::parse_json, team};
use serde_json::{json, Value};
const RUN: &str = "tests/luau/run.luau";
const CONFIG: &str = "rbx.json";

fn cases(dir: &Path, slug: &str) -> Result<Vec<(usize, String)>> {
    team::id(slug)?;
    regular(dir, "game.plan.json")?;
    let plan = parse_json(&fs::read(dir.join("game.plan.json"))?)?;
    let (i, feature) = plan["features"]
        .as_array()
        .context("Falta el plan de pruebas")?
        .iter()
        .enumerate()
        .find(|(_, f)| f["slug"] == slug)
        .context("Tarea fuera del plan")?;
    Ok(feature["criteria"]
        .as_array()
        .context("Faltan criterios")?
        .iter()
        .enumerate()
        .filter(|(_, c)| c["mode"] == "luau")
        .map(|(index, _)| (index + 1, format!("RBX-{:03}-R{}", i + 1, index + 1)))
        .collect())
}
fn module(slug: &str) -> String {
    if slug.eq_ignore_ascii_case("run") {
        "auto-run".into()
    } else {
        slug.into()
    }
}
pub(crate) fn scope(dir: &Path, slug: &str, paths: &mut Vec<String>) -> Result<()> {
    if !cases(dir, slug)?.is_empty() && !paths.iter().any(|p| p == RUN) {
        let file = format!("tests/luau/{}.luau", module(slug));
        if !paths.contains(&file) {
            paths.push(file);
        }
    }
    Ok(())
}

fn extend(source: &str, slug: &str, count: usize, extra: &[(usize, String)]) -> Result<String> {
    let body=source.trim_end().strip_suffix(&format!("print(\"1..{count}\")"))
        .context("El ejecutor Luau personalizado necesita integración manual. Conserva su plan TAP o aprueba una tarea sobre tests/luau/run.luau")?;
    ensure!(
        body.ends_with('\n'),
        "Revisa el plan TAP al final de run.luau"
    );
    let mut result = format!(
        "{body}\nlocal cases{} = require(\"./{}\")\n",
        count + 1,
        module(slug)
    );
    for (offset, (index, case)) in extra.iter().enumerate() {
        let number = count + offset + 1;
        result.push_str(&format!("assert(cases{}.R{index}() == true, \"{case}\")\nprint(\"ok {number} - {case} Caso Luau verificado\")\n",count+1));
    }
    result.push_str(&format!("print(\"1..{}\")\n", count + extra.len()));
    Ok(result)
}

pub(super) fn register(dir: &Path, paths: &[String]) -> Result<()> {
    let slug = paths
        .iter()
        .find_map(|p| p.strip_prefix("specs/")?.strip_suffix("/traceability.md"))
        .context("Falta la especificación del juego")?;
    let required = cases(dir, slug)?;
    if required.is_empty() {
        return Ok(());
    }
    regular(dir, CONFIG)?;
    let original = fs::read_to_string(dir.join(CONFIG))?;
    let mut cfg = parse_json(original.as_bytes())?;
    let tests = cfg["tests"]
        .as_array_mut()
        .context("Revisa las pruebas de rbx.json")?;
    let extra = required
        .into_iter()
        .filter(|(_, key)| !tests.contains(&json!(key)))
        .collect::<Vec<_>>();
    if extra.is_empty() {
        return Ok(());
    }
    let mut files = vec![CONFIG];
    if !paths.iter().any(|p| p == RUN) {
        let path = format!("tests/luau/{}.luau", module(slug));
        ensure!(
            paths.contains(&path),
            "Falta autorización para la prueba Luau"
        );
        regular(dir, &path)?;
        let contents = fs::read_to_string(dir.join(&path))?;
        ensure!(
            contents.contains("assert("),
            "La prueba Luau debe comprobar el comportamiento real mediante assert"
        );
        regular(dir, RUN)?;
        let runner = fs::read_to_string(dir.join(RUN))?;
        fs::write(dir.join(RUN), extend(&runner, slug, tests.len(), &extra)?)?;
        files.push(RUN);
    }
    tests.extend(extra.iter().map(|(_, key)| Value::String(key.to_owned())));
    let next = serde_json::to_string_pretty(&cfg)? + "\n";
    policy::content(
        Kind::Roblox,
        dir,
        CONFIG,
        Some(&original),
        &next,
        paths,
        false,
    )?;
    fs::write(dir.join(CONFIG), next)?;
    run(git(dir)?
        .args(["-c", "core.autocrlf=false", "add", "--"])
        .args(files))?;
    Ok(())
}

#[test]
fn append_only_cases_respect_plan_and_existing_runner() -> Result<()> {
    let current = "assert(true)\nprint(\"ok 1 - BASE-R1 base\")\nprint(\"1..1\")\n";
    let cases = vec![(2, "RBX-002-R2".into())];
    let updated = extend(current, "contar", 1, &cases)?;
    assert!(updated.contains("cases2.R2() == true"));
    assert!(updated.contains("ok 2 - RBX-002-R2"));
    assert!(updated.ends_with("print(\"1..2\")\n"));
    assert!(extend(current, "otro", 2, &cases).is_err());
    assert!(extend("custom", "otro", 2, &cases).is_err());
    Ok(())
}
