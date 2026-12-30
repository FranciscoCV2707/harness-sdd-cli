#![cfg(windows)]

use std::{fs, process::Command};

#[test]
fn git_bash_runs_native_python_and_preserves_check_failures() -> std::io::Result<()> {
    let tmp = tempfile::tempdir()?;
    let project = tmp.path().join("Prueba & café");
    fs::create_dir_all(project.join("scripts"))?;
    fs::write(project.join("init.config.sh"), "")?;
    fs::write(project.join("feature_list.json"), "[]")?;
    fs::write(
        project.join("scripts/harness"),
        r#"set -eu
[ "$HARNESS_SPEND_POLICY" = subscription ]
[ -z "${OPENAI_API_KEY+x}" ]
[ "$(python3 -I -c 'import sys; print(sys.platform)')" = win32 ]
[ "$(python3 -I -c 'import sys; print(sys.flags.isolated)')" = 1 ]
if [ "$*" = publish ]; then
    exec bash scripts/harness check --fresh
fi
[ "$*" = 'check --fresh' ]
python3 -I lib/harness/workload.py prepare
exec 8<"$HOME/.harness-workloads/slot-1" 9<"$HOME/.harness-workloads/slot-2"
grant="$(python3 -I lib/harness/workload.py enter)"
read -r jobs lease slots <<<"$grant"
[ "$jobs:$slots" = 1:1 ]
python3 -I - "$HOME/.harness-workloads/slot-1" <<'PY'
import msvcrt, sys
with open(sys.argv[1], "r+b") as slot:
    try:
        msvcrt.locking(slot.fileno(), msvcrt.LK_NBLCK, 1)
    except OSError:
        pass
    else:
        sys.exit("Missing Windows lock")
PY
echo 'ejecutado'
exit 42
"#,
    )?;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_harness"));
    cmd.current_dir(&project)
        .env("HOME", tmp.path())
        .env("USERPROFILE", tmp.path())
        .env("OPENAI_API_KEY", "test-only")
        .env("HARNESS_RESOURCE_RAM_MIB", "1")
        .env("HARNESS_RESOURCE_DISK_MIB", "1")
        .env("HARNESS_RESOURCE_GROWTH_MIB", "0")
        .env("HARNESS_RESOURCE_WAIT_SECONDS", "0")
        .env("HARNESS_RESOURCE_LOAD_PERCENT", "0")
        .args(["check", "--fresh"]);
    let failed = cmd.output()?;
    assert_eq!(failed.status.code(), Some(42), "{failed:?}");
    assert_eq!(String::from_utf8_lossy(&failed.stdout).trim(), "ejecutado");
    let nested = Command::new(env!("CARGO_BIN_EXE_harness"))
        .current_dir(&project)
        .env("HOME", tmp.path())
        .env("USERPROFILE", tmp.path())
        .env("HARNESS_RESOURCE_RAM_MIB", "1")
        .env("HARNESS_RESOURCE_DISK_MIB", "1")
        .env("HARNESS_RESOURCE_GROWTH_MIB", "0")
        .env("HARNESS_RESOURCE_WAIT_SECONDS", "0")
        .env("HARNESS_RESOURCE_LOAD_PERCENT", "0")
        .arg("publish")
        .output()?;
    assert_eq!(nested.status.code(), Some(42), "{nested:?}");
    let paused = cmd.env("HARNESS_RESOURCE_RAM_MIB", "999999999").output()?;
    assert_eq!(paused.status.code(), Some(75), "{paused:?}");
    assert!(paused.stdout.is_empty());
    assert!(String::from_utf8_lossy(&paused.stderr).contains("RAM libre"));
    Ok(())
}
