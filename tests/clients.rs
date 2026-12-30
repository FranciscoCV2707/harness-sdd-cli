//! End-to-end login and inventory tests with native offline stand-ins.
//! One small Rust program acts as the four clients on Unix and Windows.
use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::OnceLock,
};

fn binary(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

fn stub(path: PathBuf) -> std::io::Result<()> {
    static COMPILED: OnceLock<Vec<u8>> = OnceLock::new();
    let bytes = COMPILED.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("offline.rs");
        fs::write(&source, MOCK).unwrap();
        let out = Command::new("rustc")
            .args(["--edition=2021", "--crate-name", "offline"])
            .arg(source)
            .arg("-o")
            .arg(dir.path().join(binary("offline")))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        fs::read(dir.path().join(binary("offline"))).unwrap()
    });
    fs::write(&path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

const MOCK: &str = r##"
use std::{env,fs,io::Write,path::PathBuf,process::exit};
fn main(){
    let dir=PathBuf::from(env::var_os("MOCK_LOG").unwrap());
    let mut log=fs::OpenOptions::new().append(true).create(true).open(dir).unwrap();
    let exe=env::current_exe().unwrap().canonicalize().unwrap();
    let project=PathBuf::from(env::var_os("MOCK_ROOT").unwrap()).canonicalize().unwrap();
    if exe.starts_with(&project)||env::current_dir().unwrap().canonicalize().unwrap().starts_with(&project){
        writeln!(log,"unsafe path").unwrap();
        exit(70);
    }
    for path in env::split_paths(&env::var_os("PATH").unwrap()){
        assert!(path.is_absolute()&&!path.canonicalize().unwrap().starts_with(&project));
    }
    let mut args=env::args().skip(1).collect::<Vec<_>>();
    let mut name=exe.file_stem().unwrap().to_string_lossy().to_string();
    if name=="node"{
        let script=PathBuf::from(args.remove(0));
        assert!(script.ends_with("@openai/codex/bin/codex.js"));
        name="codex".into();
    }
    let op=format!("{} {}",name,args.join(" "));
    writeln!(log,"{}",op).unwrap();
    for key in env::var("MOCK_DENY").unwrap().split(','){
        assert!(env::var_os(key).is_none(),"unexpected variable {}",key);
    }
    assert_eq!(env::var("HARNESS_SPEND_POLICY").unwrap(),"subscription");
    let mode=env::var("MOCK_MODE").unwrap();
    let account="private-account@example.invalid";
    match op.as_str(){
        "codex login"|"claude auth login"|"agy login"|"opencode auth login"=>return,
        "codex login status"=>match mode.as_str(){
            "mixed"=>eprintln!("Logged in using ChatGPT\nLogged in using an API key"),
            "api"=>eprintln!("Logged in using an API key: {account}"),
            "large"=>eprintln!("{}",account.repeat(3000)),
            _=>eprintln!("Logged in using ChatGPT"),
        },
        "claude auth status --json"=>match mode.as_str(){
            "api"=>println!(r#"{{"loggedIn":true,"authMethod":"api_key","apiProvider":"firstParty"}}"#),
            "third"=>println!(r#"{{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"thirdParty"}}"#),
            "bad"=>println!("{{malformed {account}"),
            _=>println!(r#"{{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","email":"{account}"}}"#),
        },
        "agy login --status"=>{println!("{account}");}
        "opencode auth list"=>match mode.as_str(){
            "api"=>println!("Credentials ~/.local/opencode-go/auth.json\nOther provider api"),
            _=>println!("Credentials\nOpenCode Go api"),
        },
        _=>exit(71),
    }
    if mode=="denied"{exit(1)}
}
"##;

const DENY:&str="OPENAI_API_KEY,ANTHROPIC_API_KEY,ANTHROPIC_AUTH_TOKEN,ANTHROPIC_BASE_URL,CODEX_API_KEY,OPENAI_BASE_URL,CLAUDE_CODE_OAUTH_TOKEN,AGY_API_KEY,GOOGLE_API_KEY,GOOGLE_APPLICATION_CREDENTIALS,ANTIGRAVITY_API_KEY,OPENCODE_API_KEY,OPENCODE_GO_API_KEY,OPENCODE_CONFIG_CONTENT,OPENCODE_PROVIDER,OPENCODE_AUTH_CONTENT,NODE_OPTIONS,NODE_PATH,CODEX_HOME,CLAUDE_CONFIG_DIR";

struct Lab {
    tmp: tempfile::TempDir,
    bin: PathBuf,
    root: PathBuf,
}

impl Lab {
    fn new() -> std::io::Result<Self> {
        let tmp = tempfile::tempdir()?;
        let bin = tmp.path().join("Test & tools");
        let root = tmp.path().join("Proyecto café");
        for path in [
            &bin,
            &root,
            &tmp.path().join("home"),
            &tmp.path().join("temp"),
        ] {
            fs::create_dir(path)?;
        }
        for name in ["codex", "claude", "agy", "opencode"] {
            stub(bin.join(binary(name)))?;
        }
        Ok(Self { tmp, bin, root })
    }
    fn command(&self) -> Command {
        let home = self.tmp.path().join("home");
        let temp = self.tmp.path().join("temp");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_harness"));
        cmd.env_clear().current_dir(&self.root);
        for var in ["SystemRoot", "WINDIR", "COMSPEC", "PATHEXT"] {
            if let Some(value) = env::var_os(var) {
                cmd.env(var, value);
            }
        }
        cmd.env("HOME", &home)
            .env("USERPROFILE", &home)
            .env("APPDATA", &home)
            .env("LOCALAPPDATA", &home)
            .env("TMP", &temp)
            .env("TEMP", &temp)
            .env("TMPDIR", &temp)
            .env("PATH", &self.bin)
            .env("HARNESS_RUNTIME_DIR", home.join("private"))
            .env("HARNESS_STATE_DIR", self.tmp.path().join("state"))
            .env("MOCK_LOG", self.tmp.path().join("log"))
            .env("MOCK_ROOT", &self.root)
            .env("MOCK_DENY", DENY)
            .env("MOCK_MODE", "session");
        for key in DENY.split(',') {
            cmd.env(key, "fixture-value");
        }
        cmd.arg("ai");
        cmd
    }
    fn inventory(&self) -> Value {
        let out = self.command().arg("--json").output().unwrap();
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn calls(&self) -> String {
        fs::read_to_string(self.tmp.path().join("log")).unwrap_or_default()
    }
    fn status(&self, id: &str, mode: &str) -> Output {
        let out = self
            .command()
            .args(["--status", id])
            .env("MOCK_MODE", mode)
            .output()
            .unwrap();
        for stream in [&out.stdout, &out.stderr] {
            let msg = String::from_utf8_lossy(stream);
            assert!(
                !msg.contains("private-account") && !msg.contains("fixture-value"),
                "{msg}"
            );
        }
        out
    }
    fn state(&self) -> PathBuf {
        self.tmp.path().join("state/client.txt")
    }
}

#[test]
fn inventory_is_passive_and_not_a_payment_check() -> std::io::Result<()> {
    let lab = Lab::new()?;
    let data = lab.inventory();
    assert_eq!(data["scope"], "installation_only");
    assert!(data["preferred"].is_null());
    let rows = data["clients"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    for name in ["codex", "claude", "antigravity", "opencode"] {
        let row = rows.iter().find(|r| r["client"] == name).unwrap();
        assert_eq!(row["installed"], true);
        assert!(row["setup"].as_str().unwrap().starts_with("https://"));
    }
    fs::remove_file(lab.bin.join(binary("agy")))?;
    let missing = lab.inventory();
    assert!(missing["clients"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c["client"] == "antigravity" && c["installed"] == false));
    for flags in [
        ["--login", "codex", "--json"],
        ["--status", "claude", "--json"],
    ] {
        assert!(!lab.command().args(flags).output()?.status.success());
    }
    assert!(lab.calls().is_empty());
    assert!(!lab.state().exists());
    Ok(())
}

#[test]
fn checks_only_the_requested_client_without_printing_its_response() -> std::io::Result<()> {
    let lab = Lab::new()?;
    for name in ["codex", "claude", "agy", "opencode-go"] {
        let out = lab.status(name, "session");
        assert!(out.status.success(), "{name} · {out:?}");
    }
    assert_eq!(
        lab.calls(),
        "codex login status\nclaude auth status --json\nagy login --status\nopencode auth list\n"
    );
    assert!(!lab.state().exists());
    Ok(())
}

#[test]
fn ambiguous_api_and_failed_logins_cannot_authorize_work() -> std::io::Result<()> {
    let lab = Lab::new()?;
    for (name, mode) in [
        ("codex", "api"),
        ("codex", "mixed"),
        ("codex", "large"),
        ("claude", "api"),
        ("claude", "third"),
        ("claude", "bad"),
        ("opencode", "api"),
        ("antigravity", "denied"),
        ("codex", "denied"),
        ("claude", "denied"),
        ("opencode", "denied"),
    ] {
        let out = lab.status(name, mode);
        assert!(!out.status.success(), "{name} · {mode} · {out:?}");
    }
    assert!(!lab.state().exists());
    Ok(())
}

#[test]
fn only_an_explicit_verified_login_persists_the_preference() -> std::io::Result<()> {
    let lab = Lab::new()?;
    let out = lab.command().args(["--login", "claude"]).output()?;
    assert!(out.status.success(), "{out:?}");
    let data = lab.inventory();
    assert_eq!(data["preferred"], "claude");
    assert_eq!(fs::read_to_string(lab.state())?.trim(), "claude");
    let failed = lab
        .command()
        .args(["--login", "codex"])
        .env("MOCK_MODE", "api")
        .output()?;
    assert!(!failed.status.success());
    assert_eq!(fs::read_to_string(lab.state())?.trim(), "claude");
    assert_eq!(
        lab.calls(),
        "claude auth login\nclaude auth status --json\ncodex login\ncodex login status\n"
    );
    Ok(())
}

#[test]
fn a_nested_working_directory_cannot_select_a_client_supplied_by_the_project() -> std::io::Result<()>
{
    let lab = Lab::new()?;
    fs::create_dir(lab.root.join("scripts"))?;
    fs::write(lab.root.join("scripts/harness"), "")?;
    fs::write(lab.root.join("init.config.sh"), "")?;
    fs::create_dir(lab.root.join("app"))?;
    stub(lab.root.join(binary("codex")))?;
    let path = env::join_paths([Path::new("."), &lab.root, &lab.bin]).unwrap();
    let out = lab
        .command()
        .current_dir(lab.root.join("app"))
        .env("PATH", path)
        .args(["--status", "codex"])
        .output()?;
    assert!(out.status.success(), "{out:?} · {}", lab.calls());
    assert_eq!(lab.calls(), "codex login status\n");
    Ok(())
}

#[cfg(windows)]
#[test]
fn npm_shim_is_not_run_as_a_shell_script() -> std::io::Result<()> {
    let lab = Lab::new()?;
    fs::rename(lab.bin.join("codex.exe"), lab.bin.join("node.exe"))?;
    fs::write(lab.bin.join("codex.cmd"), "@exit /b 31")?;
    let dir = lab.bin.join("node_modules/@openai/codex/bin");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("codex.js"), "mock-only")?;
    let out = lab.status("codex", "session");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(lab.calls(), "codex login status\n");
    Ok(())
}

#[test]
fn home_directory_does_not_hide_clients_in_the_user_bin() -> std::io::Result<()> {
    let lab = Lab::new()?;
    let home = lab.tmp.path().join("home");
    let local = home.join(".local/bin");
    fs::create_dir_all(&local)?;
    fs::rename(lab.bin.join(binary("codex")), local.join(binary("codex")))?;
    let out = lab
        .command()
        .current_dir(home)
        .env("PATH", &local)
        .args(["--status", "codex"])
        .output()?;
    assert!(out.status.success(), "{out:?}");
    assert_eq!(lab.calls(), "codex login status\n");
    Ok(())
}

#[test]
fn login_preference_cannot_be_saved_inside_the_checkout() -> std::io::Result<()> {
    let lab = Lab::new()?;
    fs::create_dir(lab.root.join(".git"))?;
    fs::create_dir(lab.root.join("app"))?;
    let store = lab.root.join("preferences");
    let out = lab
        .command()
        .current_dir(lab.root.join("app"))
        .env("HARNESS_STATE_DIR", &store)
        .args(["--login", "codex"])
        .output()?;
    assert!(!out.status.success(), "{out:?}");
    assert!(!store.join("client.txt").exists());
    Ok(())
}
