#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use tempfile::TempDir;

fn make_fake_cli(
    dir: &Path,
    name: &str,
    log_file: &Path,
    exit_code: i32,
    stdout: &str,
    stderr: &str,
) {
    let script = format!(
        "#!/bin/sh\necho \"$@\" >> \"{}\"\nif [ \"$1\" = \"--version\" ]; then\n  echo \"{name} 1.0.0\"\n  exit 0\nfi\nif [ -n \"{stdout}\" ]; then echo \"{stdout}\"; fi\nif [ -n \"{stderr}\" ]; then echo \"{stderr}\" >&2; fi\nexit {exit_code}\n",
        log_file.display()
    );
    let path = dir.join(name);
    fs::write(&path, script).expect("write fake cli");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod fake cli");
}

fn run_install(path_dir: &Path, flags: &[&str], stdin_data: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_tokei-mcp"))
        .arg("install")
        .args(flags)
        .env("PATH", path_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn tokei-mcp install");

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(stdin_data.as_bytes()).expect("write stdin");
    }

    child.wait_with_output().expect("wait install")
}

// [spec:tokei:req:mcp-install/test]
// [spec:tokei:req:mcp-install.codex/test]
#[test]
fn install_exits_one_when_no_clients_found() {
    let empty_path = TempDir::new().unwrap();
    let output = run_install(empty_path.path(), &[], "");
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stdout.contains("skip claude: not found in PATH"));
    assert!(stdout.contains("skip codex: not found in PATH"));
    assert!(stderr.contains("no supported AI client found in PATH"));
}

// [spec:tokei:req:mcp-install/test]
// [spec:tokei:req:mcp-install.claude/test]
#[test]
fn install_claude_flag_prompts_and_runs_exact_args() {
    let dir = TempDir::new().unwrap();
    let log = dir.path().join("claude.log");
    make_fake_cli(dir.path(), "claude", &log, 0, "added claude", "");

    let output = run_install(dir.path(), &["--claude"], "y\n");
    assert!(output.status.success());

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains(
        "Detected claude => run `claude mcp add --transport stdio tokei-mcp -- tokei-mcp` [y/N] ?"
    ));
    assert!(stdout.contains("added claude"));
    assert!(stdout.contains("ok"));
    assert!(stdout.contains("registered tokei-mcp with 1 client(s)"));

    let logged = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = logged.lines().collect();
    assert_eq!(
        lines,
        vec![
            "--version",
            "mcp add --transport stdio tokei-mcp -- tokei-mcp",
        ]
    );
}

// [spec:tokei:req:mcp-install.codex/test]
#[test]
fn install_codex_flag_checks_version_and_registers() {
    let dir = TempDir::new().unwrap();
    let log = dir.path().join("codex.log");
    make_fake_cli(dir.path(), "codex", &log, 0, "added codex", "");

    let output = run_install(dir.path(), &["--codex"], "YES\n");
    assert!(output.status.success());

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("added codex"));
    assert!(stdout.contains("registered tokei-mcp with 1 client(s)"));

    let logged = fs::read_to_string(&log).unwrap();
    let lines: Vec<&str> = logged.lines().collect();
    assert_eq!(lines, vec!["--version", "mcp add tokei-mcp -- tokei-mcp"]);
}

// [spec:tokei:req:mcp-install/test]
// [spec:tokei:req:mcp-install.claude/test]
// [spec:tokei:req:mcp-install.codex/test]
#[test]
fn install_default_order_decline_and_failure() {
    let dir = TempDir::new().unwrap();
    let claude_log = dir.path().join("claude.log");
    let codex_log = dir.path().join("codex.log");
    make_fake_cli(dir.path(), "claude", &claude_log, 0, "claude ok", "");
    make_fake_cli(dir.path(), "codex", &codex_log, 1, "", "codex boom");

    let failed = run_install(dir.path(), &[], "n\ny\n");
    assert_eq!(failed.status.code(), Some(1));
    let failed_out = String::from_utf8_lossy(&failed.stdout);
    let failed_err = String::from_utf8_lossy(&failed.stderr);
    assert!(failed_out.contains("skip claude: declined"));
    assert!(failed_err.contains("codex boom"));
    assert!(failed_err.contains("failed"));
    assert!(failed_err.contains("no registration succeeded"));

    let partial = run_install(dir.path(), &[], "y\nn\n");
    assert!(partial.status.success());
    let partial_out = String::from_utf8_lossy(&partial.stdout);
    assert!(partial_out.contains("claude ok"));
    assert!(partial_out.contains("skip codex: declined"));
    assert!(partial_out.contains("registered tokei-mcp with 1 client(s)"));
}
