#![cfg(unix)]

use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

#[test]
fn local_and_saved_remote_observe_only_the_selected_project() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir_all(dir.join("tools/rbx")).unwrap();
    fs::write(dir.join("harness.py"), "raise AssertionError()").unwrap();
    let herdr = dir.join("herdr");
    fs::write(
        &herdr,
        r#"#!/usr/bin/env python3
import json, os, sys
args=sys.argv[1:]
assert 'OPENAI_API_KEY' not in os.environ
assert args[:2] in (['--session','roblox'],['--machine','mi equipo'])
cwd = '/mnt/proyecto' if args[0]=='--machine' else os.getcwd()
if args[2:] == ['api','snapshot']:
    print(json.dumps({'result': {'snapshot': {'workspaces': [], 'agents': [
        {'pane_id':'w1:p1','agent':'codex','agent_status':'blocked','cwd':cwd},
        {'pane_id':'w1:p2','name':'hidden','agent_status':'working','cwd':cwd+'-old'}
    ]}}}))
elif args[2:] == ['agent','focus','w1:p1']:
    open('focused','w').close()
    print(json.dumps({'result': {'agent': {'pane_id':'w1:p1'}}}))
else:
    open('unexpected','w').close()
    raise AssertionError(args)
"#,
    )
    .unwrap();
    fs::set_permissions(&herdr, fs::Permissions::from_mode(0o700)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(dir.to_owned())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_harness"))
            .current_dir(dir)
            .env("PATH", &path)
            .env("OPENAI_API_KEY", "removed")
            .arg("herdr")
            .args(args)
            .output()
            .unwrap()
    };
    for args in [
        vec!["status", "--session", "roblox", "--json"],
        vec![
            "watch",
            "--machine",
            "mi equipo",
            "--remote-root",
            "/mnt/proyecto",
            "--count",
            "1",
        ],
    ] {
        let output = run(&args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let v: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(v["blocked"], 1);
        assert_eq!(v["agents"].as_array().unwrap().len(), 1);
        assert!(!v.to_string().contains("hidden"));
    }
    assert!(!run(&["focus", "w1:p2", "--session", "roblox"])
        .status
        .success());
    assert!(!dir.join("focused").exists());
    assert!(run(&["focus", "w1:p1", "--session", "roblox"])
        .status
        .success());
    assert!(dir.join("focused").exists());
    assert!(!run(&["status", "--machine", "mi equipo"]).status.success());
    assert!(!dir.join("unexpected").exists());
}
