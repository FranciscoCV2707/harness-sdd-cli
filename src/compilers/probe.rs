//! Presence checks only. Running even "cargo --version" could honor a project's
//! rust-toolchain.toml and start a download, so discovery never spawns tools.
use super::Kit;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn binary(name: &str, root: &Path) -> Option<PathBuf> {
    let file = format!("{name}{}", env::consts::EXE_SUFFIX);
    env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|dir| dir.is_absolute())
        .filter(|dir| !cfg!(windows) || !dir.ends_with("WindowsApps"))
        .map(|dir| dir.join(&file))
        .find_map(|p| {
            let resolved = p.canonicalize().ok()?;
            if resolved.starts_with(root) || !resolved.is_file() {
                return None;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if resolved.metadata().ok()?.permissions().mode() & 0o111 == 0 {
                    return None;
                }
            }
            Some(resolved)
        })
}

fn children(path: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .take(256)
        .filter_map(|d| d.ok().map(|e| e.path()))
}

fn dirs<'a>(names: &'a [&'a str]) -> impl Iterator<Item = PathBuf> + 'a {
    names
        .iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
}

fn dotnet(root: &Path, kit: Kit) -> bool {
    let prefix = match kit {
        Kit::Dotnet8 => "8.",
        Kit::Dotnet9 => "9.",
        Kit::Dotnet10 => "10.",
        _ => "",
    };
    let path = binary("dotnet", root).and_then(|p| p.parent().map(Path::to_owned));
    dirs(&["DOTNET_ROOT", "DOTNET_ROOT_X64"])
        .chain(path)
        .chain(dirs(&["ProgramFiles"]).map(|d| d.join("dotnet")))
        .filter(|d| !d.starts_with(root))
        .any(|dir| {
            children(&dir.join("sdk")).any(|sdk| {
                sdk.file_name()
                    .is_some_and(|v| v.to_string_lossy().starts_with(prefix))
                    && sdk.join("dotnet.dll").is_file()
            })
        })
}

#[cfg(windows)]
fn visual_cpp() -> bool {
    let programs = ["ProgramFiles", "ProgramFiles(x86)"];
    let tools = dirs(&["VCToolsInstallDir"]).chain(
        dirs(&programs)
            .flat_map(|dir| children(&dir.join("Microsoft Visual Studio")))
            .flat_map(|version| children(&version))
            .flat_map(|edition| children(&edition.join(r"VC\Tools\MSVC"))),
    );
    let msvc = tools.into_iter().any(|kit| {
        let bin = kit.join(r"bin\Hostx64\x64");
        bin.join("cl.exe").is_file()
            && bin.join("link.exe").is_file()
            && kit.join(r"lib\x64\libcmt.lib").is_file()
    });
    let mut kits =
        dirs(&["WindowsSdkDir"]).chain(dirs(&programs).map(|d| d.join(r"Windows Kits\10")));
    msvc && kits.any(|sdk| {
        children(&sdk.join("Lib")).any(|lib| {
            let Some(version) = lib.file_name() else {
                return false;
            };
            lib.join(r"um\x64\kernel32.lib").is_file()
                && lib.join(r"ucrt\x64\ucrt.lib").is_file()
                && sdk
                    .join("Include")
                    .join(version)
                    .join(r"um\Windows.h")
                    .is_file()
        })
    })
}

fn roblox(root: &Path) -> bool {
    let os = if cfg!(target_os = "macos") {
        "darwin"
    } else {
        env::consts::OS
    };
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        env::consts::ARCH
    };
    let cache = root.join(".rbx").join(format!("{os}-{arch}"));
    cache.join("globalTypes.d.luau").is_file()
        && ["rojo", "lune", "stylua", "selene", "luau-lsp"]
            .iter()
            .all(|name| {
                cache
                    .join("bin")
                    .join(format!("{name}{}", env::consts::EXE_SUFFIX))
                    .is_file()
            })
}

pub(super) fn present(kit: Kit, root: &Path) -> bool {
    let has = |name| binary(name, root).is_some();
    match kit {
        Kit::Base => {
            #[cfg(windows)]
            let bash = crate::project::windows::git_bash().is_some();
            #[cfg(not(windows))]
            let bash = has("bash");
            bash && has("git") && present(Kit::Python, root)
        }
        Kit::Cpp => {
            #[cfg(windows)]
            {
                visual_cpp()
            }
            #[cfg(not(windows))]
            {
                has("c++") || has("clang++") || has("g++")
            }
        }
        Kit::Cmake => has("cmake"),
        Kit::Rust => has("rustc") && has("cargo"),
        Kit::Python => has(if cfg!(windows) { "python" } else { "python3" }),
        Kit::Node => has("node"),
        Kit::Go => has("go"),
        Kit::Java => {
            has("javac")
                || dirs(&["JAVA_HOME"]).any(|dir| {
                    dir.join("bin")
                        .join(format!("javac{}", env::consts::EXE_SUFFIX))
                        .is_file()
                })
        }
        Kit::Dotnet | Kit::Dotnet8 | Kit::Dotnet9 | Kit::Dotnet10 => dotnet(root, kit),
        Kit::Roblox => roblox(root),
    }
}
