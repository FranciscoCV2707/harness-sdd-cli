use super::Kit;
use crate::project::clean;
use anyhow::{ensure, Context, Result};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::Read,
    path::Path,
};

const MAX_FILES: usize = 16_384;
const MAX_DIRS: usize = 512;
const MAX_DEPTH: usize = 3;

fn skip(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        // Junctions are reparse points but not necessarily symbolic links.
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

fn include_dir(name: &str) -> bool {
    !name.starts_with('.')
        && !matches!(
            name,
            "node_modules"
                | "vendor"
                | "third_party"
                | "target"
                | "dist"
                | "build"
                | "out"
                | "bin"
                | "obj"
                | "coverage"
                | "venv"
                | "__pycache__"
                | "tests"
                | "test"
                | "fixtures"
                | "examples"
                | "docs"
                | "scripts"
                | "skills"
                | "tools"
                | "specs"
                | "progress"
        )
}

fn sdk_version(path: &Path) -> Result<Option<Kit>> {
    let mut data = vec![];
    fs::File::open(path)?
        .take(64 * 1024 + 1)
        .read_to_end(&mut data)?;
    ensure!(data.len() <= 64 * 1024, "global.json supera 64 KiB");
    let value: serde_json::Value =
        serde_json::from_slice(&data).context("Revisa el JSON de global.json")?;
    let Some(version) = value["sdk"]["version"].as_str() else {
        return Ok(None);
    };
    match version.split('.').next() {
        Some("8") => Ok(Some(Kit::Dotnet8)),
        Some("9") => Ok(Some(Kit::Dotnet9)),
        Some("10") => Ok(Some(Kit::Dotnet10)),
        _ => anyhow::bail!("Versión de SDK .NET no incluida. Revisa global.json antes de instalar"),
    }
}

fn identify(name: &str) -> Option<Kit> {
    match name {
        "cargo.toml" => Some(Kit::Rust),
        "cmakelists.txt" => Some(Kit::Cmake),
        "pyproject.toml" | "pipfile" | "requirements.txt" | "setup.py" => Some(Kit::Python),
        "package.json" | "tsconfig.json" | "pnpm-workspace.yaml" => Some(Kit::Node),
        "go.mod" | "go.work" => Some(Kit::Go),
        "pom.xml" | "build.gradle" | "build.gradle.kts" => Some(Kit::Java),
        _ => match name.rsplit_once('.')?.1 {
            "csproj" | "fsproj" | "vbproj" | "cs" | "fs" => Some(Kit::Dotnet),
            "rs" => Some(Kit::Rust),
            "vcxproj" | "c" | "cc" | "cpp" | "cxx" => Some(Kit::Cpp),
            "java" => Some(Kit::Java),
            "py" => Some(Kit::Python),
            "js" | "cjs" | "mjs" | "ts" | "tsx" | "jsx" => Some(Kit::Node),
            "go" => Some(Kit::Go),
            _ => None,
        },
    }
}

pub(super) fn manifests(
    root: &Path,
    files: &mut BTreeMap<Kit, String>,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let mut queue = VecDeque::from([(root.to_path_buf(), 0)]);
    let mut count = 0;
    let mut dirs = 1;
    while let Some((dir, depth)) = queue.pop_front() {
        let mut entries = fs::read_dir(&dir)?
            .take(MAX_FILES + 1 - count)
            .collect::<std::io::Result<Vec<_>>>()?;
        count += entries.len();
        if count > MAX_FILES {
            warnings
                .push("Demasiados archivos. Indica una aplicación concreta con -C RUTA.".into());
            break;
        }
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
                continue;
            };
            let name = file.to_ascii_lowercase();
            let metadata = fs::symlink_metadata(&path)?;
            if skip(&metadata) {
                continue;
            }
            if metadata.is_dir() {
                if depth >= MAX_DEPTH || !include_dir(&name) || path == root.join("lib/harness") {
                    continue;
                }
                if dirs >= MAX_DIRS {
                    warnings.push(
                        "Demasiadas subcarpetas. Indica una aplicación concreta con -C RUTA."
                            .into(),
                    );
                    return Ok(());
                }
                dirs += 1;
                queue.push_back((path, depth + 1));
                continue;
            }
            if !metadata.is_file() {
                continue;
            }
            // The Roblox template ships its optional terminal UI as source.
            // Playing, testing and building Luau do not require compiling it.
            if files.contains_key(&Kit::Roblox) && path == root.join("tui/main.rs") {
                continue;
            }
            let relative = || {
                clean(&path.strip_prefix(root).unwrap_or(&path).to_string_lossy())
                    .replace('\\', "/")
            };
            let kit = if name == "global.json" {
                match sdk_version(&path) {
                    Ok(kit) => kit,
                    Err(e) => {
                        warnings.push(format!("{} · {e}", relative()));
                        None
                    }
                }
            } else {
                identify(&name)
            };
            if let Some(kit) = kit {
                if kit == Kit::Cmake || kit == Kit::Rust && cfg!(windows) {
                    files.entry(Kit::Cpp).or_insert_with(relative);
                }
                files.entry(kit).or_insert_with(relative);
            }
        }
    }
    if files
        .keys()
        .any(|k| matches!(k, Kit::Dotnet8 | Kit::Dotnet9 | Kit::Dotnet10))
    {
        files.remove(&Kit::Dotnet);
    }
    Ok(())
}
