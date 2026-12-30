//! Passive discovery, approved launch boundaries and WinGet argument contracts.
use serde_json::{json, Value};
use std::{collections::BTreeSet, fs, path::Path, process::Command};

fn cli(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_harness"));
    cmd.current_dir(root).args(["compilers"]);
    cmd
}

fn report(root: &Path) -> Value {
    let out = cli(root).arg("--json").output().unwrap();
    assert!(out.status.success(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

fn ids(r: &Value) -> BTreeSet<&str> {
    r["requirements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|kit| kit["id"].as_str().unwrap())
        .collect()
}

fn file(root: &Path, name: &str, text: &str) -> std::io::Result<()> {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(path, text)
}

#[test]
fn mixed_workspace_uses_fixed_packages_without_executing_the_checkout() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    for name in [
        "app/Cargo.toml",
        "modules/gui/CMakeLists.txt",
        "server/go.mod",
        "pkg/ui/package.json",
        "pkg/ui/test.ts",
        "tools/ignore/requirements.txt",
        "main.py",
        "docs/java/Main.java",
        "platform/android/build.gradle.kts",
        "src/main.csproj",
    ] {
        file(root, name, "echo surprise > executable")?;
    }
    file(root, "global.json", r#"{"sdk":{"version":"8.0.400"}}"#)?;
    let data = report(root);
    assert_eq!(
        ids(&data),
        BTreeSet::from(["cpp", "cmake", "rust", "python", "node", "go", "java", "dotnet-8"])
    );
    assert!(!root.join("executable").exists());
    for kit in data["requirements"].as_array().unwrap() {
        let args = kit["winget_args"].as_array().unwrap();
        assert_eq!(
            args[..7],
            json!([
                "install",
                "--id",
                kit["winget_id"],
                "--exact",
                "--source",
                "winget",
                "--no-upgrade"
            ])
            .as_array()
            .unwrap()[..]
        );
        if kit["id"] == "cpp" {
            assert_eq!(kit["winget_id"], "Microsoft.VisualStudio.2022.BuildTools");
            assert_eq!(args[7], "--override");
            assert!(args[8]
                .as_str()
                .unwrap()
                .contains("Microsoft.VisualStudio.Workload.VCTools --includeRecommended"));
        } else {
            assert_eq!(args.len(), 7);
        }
        assert!(!args
            .iter()
            .any(|a| a.as_str().unwrap().contains("--accept")));
    }
    Ok(())
}

#[test]
fn scaffold_and_roblox_stay_separate_from_internal_harness_files() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    for name in [
        "scripts/harness",
        "init.config.sh",
        "lib/harness/monitor.py",
        "tools/dev/package.json",
        "node_modules/lib/go.mod",
        ".cache/Main.java",
        "examples/sample/Cargo.toml",
        "app/model.test.mjs",
    ] {
        file(root, name, "touch executed")?;
    }
    let data = report(&root.join("app"));
    assert_eq!(ids(&data), BTreeSet::from(["base", "node"]));
    assert!(!root.join("executed").exists());
    fs::remove_file(root.join("app/model.test.mjs"))?;
    file(
        root,
        "harness.py",
        "from pathlib import Path\nPath('executed').touch()\n",
    )?;
    fs::create_dir_all(root.join("tools/rbx"))?;
    file(root, "tui/main.rs", "fn main() {}")?;
    let data = report(root);
    assert_eq!(ids(&data), BTreeSet::from(["base", "roblox"]));
    assert_eq!(data["ready"], false);
    let out = cli(root).arg("--install").output()?;
    assert!(!out.status.success());
    assert!(!root.join("executed").exists());
    assert!(!root.join(".rbx").exists());
    Ok(())
}

#[test]
fn no_manifest_means_no_install_or_guess() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    for file_name in [
        "target/project/pom.xml",
        "vendor/app/package.json",
        "web/app/sub/deeper/Cargo.toml",
    ] {
        file(root, file_name, "")?;
    }
    #[cfg(unix)]
    {
        let outside = tempfile::tempdir()?;
        file(outside.path(), "go.mod", "")?;
        std::os::unix::fs::symlink(outside.path(), root.join("linked"))?;
        assert!(ids(&report(root)).is_empty());
    }
    let data = report(root);
    assert_eq!(data["ready"], false);
    assert!(ids(&data).is_empty());
    assert!(cli(root)
        .args(["--install", "--yes"])
        .output()?
        .status
        .success());
    for flags in [&["--yes"][..], &["--install", "--json"]] {
        assert!(!cli(root).args(flags).output()?.status.success());
    }
    Ok(())
}

#[test]
fn project_cannot_supply_a_compiler_or_a_package_name() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let candidate = if cfg!(windows) {
        "bin/node.exe"
    } else {
        "bin/node"
    };
    file(root, candidate, "#!/bin/sh\ntouch executed\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root.join(candidate), fs::Permissions::from_mode(0o755))?;
    }
    file(
        root,
        "package.json",
        r#"{"postinstall":"touch executed","winget":"Unsafe.Other"}"#,
    )?;
    let output = cli(root)
        .env("PATH", root.join("bin"))
        .arg("--json")
        .output()?;
    assert!(output.status.success(), "{output:?}");
    let data: Value = serde_json::from_slice(&output.stdout)?;
    assert_eq!(ids(&data), BTreeSet::from(["node"]));
    let kit = &data["requirements"][0];
    assert_eq!(kit["installed"], false);
    assert_eq!(kit["winget_id"], "OpenJS.NodeJS.LTS");
    assert!(!root.join("executed").exists());
    Ok(())
}

#[test]
fn unsupported_sdk_stops_before_installing_anything() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    file(
        root,
        "global.json",
        r#"{"sdk":{"version":"88.0.0 --override"}} "#,
    )?;
    file(root, "src.csproj", "")?;
    let data = report(root);
    assert!(!data["warnings"].as_array().unwrap().is_empty());
    assert!(!data.to_string().contains("--override"));
    let out = cli(root)
        .args(["--install", "--yes"])
        .env("LOCALAPPDATA", tmp.path())
        .output()?;
    assert!(!out.status.success(), "{out:?}");
    Ok(())
}

// Run the real installation branch in CI against our own executable. The
// stub can only write files into its temporary working directory.
#[cfg(windows)]
#[test]
fn winget_is_scoped_to_the_user_and_skips_installed_tools() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let local = tmp.path().join("App Data");
    let project = tmp.path().join("Proyecto con espacios");
    file(&project, "app/package.json", "{}")?;
    file(&project, "winget.exe", "not executable")?;
    file(
        &local,
        "fake.rs",
        r#"
        use std::{env,fs};
        fn main() {
            let args:Vec<_>=env::args().skip(1).collect();
            assert_eq!(args,["install","--id","OpenJS.NodeJS.LTS","--exact","--source","winget","--no-upgrade"]);
            assert!(env::var_os("OPENAI_API_KEY").is_none());
            assert!(!std::path::Path::new("node.exe").exists());
            fs::write("node.exe",b"simulation").unwrap();
        }
    "#,
    )?;
    let alias = local.join("Microsoft/WindowsApps/winget.exe");
    fs::create_dir_all(alias.parent().unwrap())?;
    let result = Command::new("rustc")
        .arg(local.join("fake.rs"))
        .arg("-o")
        .arg(&alias)
        .output()?;
    assert!(result.status.success(), "{result:?}");
    let mut install = cli(&project);
    install
        .env("LOCALAPPDATA", &local)
        .env("OPENAI_API_KEY", "test-only")
        .env("HARNESS_RUNTIME_DIR", local.join("empty"))
        .env("PATH", &local)
        .args(["--install", "--yes"]);
    for _ in 0..2 {
        let out = install.output()?;
        assert!(out.status.success(), "{out:?}");
        assert!(local.join("node.exe").is_file());
    }
    assert!(!project.join("node.exe").exists());
    Ok(())
}
