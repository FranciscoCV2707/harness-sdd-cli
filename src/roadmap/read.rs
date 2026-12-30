//! Inputs are non-executable. Check the complete JSON tree, including duplicate
//! keys, before displaying a proposal or handing it to either adapter.
use super::*;
use serde::{
    de::{self, MapAccess, SeqAccess, Visitor},
    Deserialize,
};
use std::{collections::BTreeMap, io::Read, path::Path};

const MAX: u64 = 8 * 1024 * 1024;

pub(super) fn bytes(path: &Path) -> Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path).with_context(|| {
        format!(
            "Falta {}. Vuelve a la conversación o consulta harness roadmap --example",
            path.display()
        )
    })?;
    ensure!(
        meta.file_type().is_file() && meta.len() <= MAX,
        "Se necesita un archivo regular de hasta 8 MiB · {}",
        path.display()
    );
    let mut data = Vec::new();
    fs::File::open(path)?.take(MAX + 1).read_to_end(&mut data)?;
    ensure!(
        data.len() as u64 <= MAX,
        "Archivo demasiado grande · {}",
        path.display()
    );
    Ok(data)
}

pub(super) fn parse(raw: &[u8], name: &str) -> Result<Value> {
    let data = raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw);
    let v: Unique =
        serde_json::from_slice(data).with_context(|| format!("Revisa el JSON de {name}"))?;
    Ok(v.0)
}

struct Unique(Value);
struct Checked;
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_any(Checked)
    }
}
impl<'de> Visitor<'de> for Checked {
    type Value = Unique;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("JSON sin claves duplicadas")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<Unique, M::Error> {
        let mut result = serde_json::Map::new();
        while let Some((k, v)) = map.next_entry::<String, Unique>()? {
            if result.insert(k, v.0).is_some() {
                return Err(de::Error::custom("Campo JSON duplicado"));
            }
        }
        Ok(Unique(Value::Object(result)))
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> std::result::Result<Unique, S::Error> {
        let mut out = Vec::new();
        while let Some(Unique(v)) = seq.next_element()? {
            out.push(v);
        }
        Ok(Unique(Value::Array(out)))
    }
    fn visit_str<E>(self, v: &str) -> std::result::Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_unit<E>(self) -> std::result::Result<Unique, E> {
        Ok(Unique(Value::Null))
    }
    fn visit_bool<E>(self, v: bool) -> std::result::Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_i64<E>(self, v: i64) -> std::result::Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_u64<E>(self, v: u64) -> std::result::Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_f64<E>(self, v: f64) -> std::result::Result<Unique, E> {
        Ok(Unique(v.into()))
    }
}

fn reserved(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(stem.as_str(), "con" | "aux" | "prn" | "nul")
        || (stem.len() == 4
            && (stem.starts_with("com") || stem.starts_with("lpt"))
            && stem.as_bytes()[3].is_ascii_digit())
}

fn printable(s: &str) -> bool {
    !s.chars()
        .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn line<'a>(v: &'a Value, key: &str, min: usize, max: usize) -> Result<&'a str> {
    let text = v[key].as_str().unwrap_or("");
    ensure!(
        printable(text) && (min..=max).contains(&text.trim().chars().count()),
        "Revisa {key} · de {min} a {max} caracteres en una línea"
    );
    Ok(text)
}

fn only(v: &Value, keys: &[&str]) -> Result<()> {
    let map = v.as_object().context("Se esperaba un objeto JSON")?;
    for key in map.keys() {
        ensure!(
            keys.contains(&key.as_str()),
            "Clave no admitida · {}. Consulta harness roadmap --example",
            project::clean(key)
        );
    }
    Ok(())
}

fn strings(v: &Value) -> Result<Vec<&str>> {
    v.as_array()
        .context("Se esperaba una lista")?
        .iter()
        .map(|s| s.as_str().context("Se esperaba texto"))
        .collect()
}

fn validate_feature(v: &Value, rbx: bool) -> Result<()> {
    only(v, &["slug", "goal", "files", "depends_on", "criteria"])?;
    let slug = line(v, "slug", 2, 51)?;
    ensure!(
        slug.as_bytes()[0].is_ascii_lowercase()
            && slug
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !reserved(slug),
        "Usa un slug que empiece con letra y contenga solo a-z, 0-9 o guiones"
    );
    line(v, "goal", 12, 500)?;
    let mut paths = BTreeSet::new();
    for path in strings(&v["files"]).context("Revisa files")? {
        let clean = path
            .split('/')
            .all(|s| !s.is_empty() && !s.ends_with([' ', '.']) && !reserved(s));
        ensure!(
            clean
                && printable(path)
                && !path.contains(['\\', ':', '*', '?', '<', '>', '|', '"'])
                && path.chars().count() <= 200
                && paths.insert(path.to_lowercase()),
            "Se requieren archivos únicos con rutas relativas seguras"
        );
        if rbx {
            ensure!(
                path.contains('/')
                    && matches!(
                        path.split('/').next(),
                        Some("src" | "tests" | "assets" | "docs" | "maps")
                    ),
                "En Roblox usa archivos en src, tests, assets, docs o maps"
            );
        }
    }
    ensure!(
        !paths.is_empty(),
        "Falta al menos un archivo previsto en files"
    );
    let deps = strings(&v["depends_on"]).context("Revisa depends_on")?;
    ensure!(
        deps.iter().collect::<BTreeSet<_>>().len() == deps.len(),
        "Dependencia repetida"
    );
    let criteria = v["criteria"]
        .as_array()
        .context("Falta la lista criteria")?;
    ensure!(
        !criteria.is_empty(),
        "Añade criterios de aceptación con una prueba"
    );
    let mut seen = BTreeSet::new();
    for case in criteria {
        if rbx {
            only(case, &["accept", "test", "mode"])?;
            ensure!(
                matches!(case["mode"].as_str(), Some("luau" | "studio")),
                "mode debe ser luau o studio"
            );
        } else {
            only(case, &["accept", "test"])?;
        }
        let accept = line(case, "accept", 12, 500)?;
        let test = line(case, "test", 12, 500)?;
        ensure!(test!=accept && seen.insert(accept.to_lowercase()),"Los criterios deben ser únicos y cada prueba debe explicar cómo verificar el resultado");
    }
    Ok(())
}

pub(super) fn plan(data: &Value, kind: Kind) -> Result<&[Value]> {
    let rbx = kind == Kind::Roblox;
    let mut keys = vec!["name", "schema", "features"];
    if rbx {
        keys.push("genre");
        line(data, "genre", 2, 120)?;
        for key in [
            "vision",
            "audience",
            "loop",
            "rules",
            "controls",
            "multiplayer",
            "persistence",
            "art",
            "performance",
            "scope",
            "completion",
            "risks",
        ] {
            keys.push(key);
            line(data, key, 12, 3000)?;
        }
        ensure!(
            data["performance"]
                .as_str()
                .unwrap_or("")
                .contains(|ch: char| ch.is_ascii_digit()),
            "Indica un límite numérico en performance"
        );
    }
    only(data, &keys)?;
    ensure!(data["schema"].as_u64() == Some(1), "Usa schema 1");
    let name = line(data, "name", 1, 64)?;
    if rbx {
        ensure!(
            name.trim() == name
                && name.chars().next().is_some_and(char::is_alphanumeric)
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-')),
            "Revisa el nombre de Roblox · usa letras, números, espacios, _ y -"
        );
    }
    let features = data["features"]
        .as_array()
        .context("Falta la lista features")?;
    ensure!(
        (1..=500).contains(&features.len()),
        "Incluye entre 1 y 500 tareas"
    );
    let mut names = BTreeSet::new();
    for (idx, f) in features.iter().enumerate() {
        validate_feature(f, rbx).with_context(|| format!("Tarea {}", idx + 1))?;
        ensure!(
            names.insert(f["slug"].as_str().unwrap()),
            "Tarea repetida en la posición {}",
            idx + 1
        );
    }
    Ok(features)
}

pub(super) fn board(rows: &[Value]) -> Result<i64> {
    let mut max_id = 0;
    let mut ids = BTreeSet::new();
    let mut tasks = BTreeMap::new();
    let mut dependents = BTreeMap::new();
    let mut candidates = Vec::new();
    for row in rows {
        let id = row["id"]
            .as_i64()
            .context("Cada tarea necesita un id entero")?;
        ensure!(
            id.unsigned_abs() <= 9_007_199_254_740_991 && ids.insert(id),
            "El tablero tiene identificadores repetidos o fuera del rango seguro"
        );
        max_id = max_id.max(id);
        let name = row["name"].as_str().context("Falta name en el tablero")?;
        ensure!(
            !name.is_empty() && printable(name) && !name.contains('|'),
            "Nombre de tarea no válido en el tablero"
        );
        ensure!(
            matches!(
                row["status"].as_str(),
                Some("pending" | "spec_ready" | "in_progress" | "done")
            ),
            "Estado de tarea no reconocido en el tablero"
        );
        for key in ["description", "priority", "external_id"] {
            ensure!(
                row.get(key).is_none_or(Value::is_string),
                "Revisa {key} en el tablero"
            );
        }
        for key in ["files_affected", "acceptance_criteria"] {
            if let Some(v) = row.get(key) {
                strings(v).with_context(|| format!("Revisa {key} en el tablero"))?;
            }
        }
        let deps = row
            .get("depends_on")
            .map(strings)
            .transpose()?
            .unwrap_or_default();
        ensure!(
            tasks.insert(name, deps.len()).is_none(),
            "El tablero contiene tareas duplicadas"
        );
        if deps.is_empty() {
            candidates.push(name);
        }
        for dep in deps {
            dependents.entry(dep).or_insert_with(Vec::new).push(name);
        }
    }
    for &dep in dependents.keys() {
        ensure!(
            tasks.contains_key(dep),
            "Falta la dependencia {} en el plan o tablero",
            project::clean(dep)
        );
    }
    // Iterative traversal keeps even a long dependency chain off the stack.
    while let Some(name) = candidates.pop() {
        tasks.remove(name);
        for child in dependents.get(name).into_iter().flatten() {
            let count = tasks.get_mut(child).unwrap();
            *count -= 1;
            if *count == 0 {
                candidates.push(child);
            }
        }
    }
    ensure!(
        tasks.is_empty(),
        "Las dependencias forman un ciclo. Rompe el ciclo antes de continuar"
    );
    Ok(max_id)
}
