use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::FromRawFd;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn write_executable(path: &Path, contents: &str) {
    fs::write(path, contents).unwrap();
    let mut permissions = fs::metadata(path).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(path, permissions).unwrap();
}

fn workspace(module_count: usize) -> (TempDir, std::path::PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("workspace");
    fs::create_dir(&root).unwrap();
    fs::write(root.join(".cuetroot.cue"), "").unwrap();
    for index in 0..module_count {
        let module = root.join(format!("module-{index}"));
        fs::create_dir(&module).unwrap();
        fs::write(module.join("cuet.cue"), "").unwrap();
    }
    (temp, root)
}

fn write_cue(path: &Path) {
    write_executable(
        path,
        r#"#!/usr/bin/env bash
# Fake CUE discovers one environment and writes requested Terraform exports.
set -euo pipefail
expression=""
output=""
while [[ $# -gt 0 ]]; do
	case $1 in
	-e) expression=$2; shift 2 ;;
	-o) output=$2; shift 2 ;;
	*) shift ;;
	esac
done
if [[ $expression == *'["in"]'* ]]; then
	printf '["dev"]'
	exit 0
fi
if [[ -n $output ]]; then
	printf '{}' > "$output"
fi
"#,
    );
}

#[test]
fn test_modules_check_keeps_result_when_stderr_is_a_terminal() {
    let (temp, root) = workspace(1);
    let cue = temp.path().join("cue");
    write_cue(&cue);
    let mut master = -1;
    let mut slave = -1;
    let mut size = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // openpty writes two new descriptors and borrows the terminal size.
    assert_eq!(
        unsafe {
            libc::openpty(
                &raw mut master,
                &raw mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &raw mut size,
            )
        },
        0
    );
    // The successful call returned ownership of both descriptors.
    let (master, mut slave) =
        unsafe { (fs::File::from_raw_fd(master), fs::File::from_raw_fd(slave)) };
    let output = Command::new(env!("CARGO_BIN_EXE_cuet"))
        .env("TERM", "xterm")
        .env_remove("NO_COLOR")
        .args(["--workspace", root.to_str().unwrap()])
        .args(["--cue-path", cue.to_str().unwrap()])
        .args(["modules", "check", "/module-0:dev"])
        .stderr(slave.try_clone().unwrap())
        .output()
        .unwrap();
    // Keep the slave open while reading, since closing it can discard unread output.
    let end_marker = "end-of-check-output";
    writeln!(slave, "{end_marker}").unwrap();
    let lines: Vec<_> = BufReader::new(master)
        .lines()
        .map(Result::unwrap)
        .take_while(|line| !line.ends_with(end_marker))
        .collect();

    assert!(output.status.success());
    assert_eq!(output.stdout, b"" as &[u8]);
    assert!(
        lines
            .iter()
            .any(|line| line.contains("\x1b[32m✓\x1b[0m") && line.ends_with("module-0:dev")),
        "{lines:?}"
    );
}

#[test]
fn test_drift_progress_distinguishes_changes_from_failures() {
    let (temp, root) = workspace(3);
    let cue = temp.path().join("cue");
    write_cue(&cue);
    let tofu = temp.path().join("tofu");
    write_executable(
        &tofu,
        r#"#!/usr/bin/env bash
# One clean plan, one replacement, and one planning failure.
set -euo pipefail
case "$1:$PWD" in
    plan:*/module-1/*) exit 2 ;;
    plan:*/module-2/*) exit 1 ;;
    show:*/module-1/*)
        echo '{"format_version":"1.2","resource_changes":[{"address":"example.a","mode":"managed","change":{"actions":["delete","create"]}}]}' ;;
    show:*) echo '{"format_version":"1.2"}' ;;
esac
"#,
    );

    let output = Command::new(env!("CARGO_BIN_EXE_cuet"))
        .arg("--workspace")
        .arg(root)
        .arg("--cue-path")
        .arg(cue)
        .arg("--tf-path")
        .arg(tofu)
        .args(["modules", "check", "--drift"])
        .output()
        .unwrap();

    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    let rows: Vec<_> = stderr
        .lines()
        .filter(|line| line.contains(" Checking "))
        .collect();
    assert_eq!(
        rows,
        [
            "PASS Checking module-0:dev",
            "CHANGED Checking module-1:dev (+1 -1 ~0)",
            "FAIL Checking module-2:dev",
        ],
        "{stderr}"
    );
}

#[test]
fn test_modules_check_drift_runs_all_plans_concurrently_and_suppresses_output() {
    let (temp, root) = workspace(3);
    let cue = temp.path().join("cue");
    write_cue(&cue);
    let markers = temp.path().join("markers");
    fs::create_dir(&markers).unwrap();
    let tofu = temp.path().join("tofu");
    write_executable(
        &tofu,
        &format!(
            r#"#!/usr/bin/env bash
# Fake OpenTofu waits for every plan to prove they overlap.
set -euo pipefail
if [[ $1 == show ]]; then
	printf '{{"format_version":"1.2"}}\n'
	printf 'terraform stderr sentinel\n' >&2
	exit 0
fi
printf 'terraform stdout sentinel\n'
printf 'terraform stderr sentinel\n' >&2
if [[ $1 == init ]]; then
	exit 0
fi
module=$(basename "$(dirname "$(dirname "$PWD")")")
touch '{markers}/'"$module"
for ((attempt = 0; attempt < 200; attempt++)); do
	shopt -s nullglob
	files=('{markers}/'*)
	if (( ${{#files[@]}} == 3 )); then
		exit 0
	fi
	sleep 0.01
done
exit 12
"#,
            markers = markers.display()
        ),
    );

    let output = Command::new(env!("CARGO_BIN_EXE_cuet"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "--cue-path",
            cue.to_str().unwrap(),
            "--tf-path",
            tofu.to_str().unwrap(),
            "modules",
            "check",
            "--drift",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"" as &[u8]);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(!stderr.contains("terraform stdout sentinel"));
    assert!(!stderr.contains("terraform stderr sentinel"));
    for index in 0..3 {
        assert!(stderr.contains(&format!("PASS Checking module-{index}:dev")));
    }
    assert!(!stderr.contains('\r'));
    assert!(!stderr.contains("\u{1b}["));
}

#[test]
fn test_modules_check_jobs_caps_concurrent_plans() {
    let (temp, root) = workspace(4);
    let cue = temp.path().join("cue");
    write_cue(&cue);
    let slots = temp.path().join("slots");
    fs::create_dir(&slots).unwrap();
    let overflow = temp.path().join("overflow");
    let tofu = temp.path().join("tofu");
    write_executable(
        &tofu,
        &format!(
            r#"#!/usr/bin/env bash
# Fake OpenTofu fails if more than two plans are active.
set -euo pipefail
if [[ $1 == show ]]; then
	printf '{{"format_version":"1.2"}}\n'
	exit 0
fi
if [[ $1 == init ]]; then
	exit 0
fi
if mkdir '{slots}/one' 2>/dev/null; then
	slot='{slots}/one'
elif mkdir '{slots}/two' 2>/dev/null; then
	slot='{slots}/two'
else
	touch '{overflow}'
	exit 13
fi
cleanup() {{
	rmdir "$slot"
}}
trap cleanup EXIT
sleep 0.05
"#,
            slots = slots.display(),
            overflow = overflow.display(),
        ),
    );

    let output = Command::new(env!("CARGO_BIN_EXE_cuet"))
        .args([
            "--workspace",
            root.to_str().unwrap(),
            "--cue-path",
            cue.to_str().unwrap(),
            "--tf-path",
            tofu.to_str().unwrap(),
            "modules",
            "check",
            "--drift",
            "--jobs",
            "2",
        ])
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!overflow.exists());
}
