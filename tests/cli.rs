use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

fn write_files(root: &Path, files: &[(&str, &str)]) {
    for (relative, contents) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent directories");
        }
        fs::write(path, contents).expect("write file");
    }
}

fn run_tokei(
    cwd: &Path,
    args: &[&str],
    extra_env: &[(&str, &str)],
    stdin_data: Option<&str>,
) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tokei"));
    cmd.current_dir(cwd)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in extra_env {
        cmd.env(key, value);
    }
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let mut child = cmd.spawn().expect("spawn tokei");
    if let Some(data) = stdin_data {
        child
            .stdin
            .as_mut()
            .expect("stdin")
            .write_all(data.as_bytes())
            .expect("write stdin");
    }
    child.wait_with_output().expect("wait tokei")
}

// [spec:tokei:def:cli+1/test]
// [spec:tokei:req:cli.config-precedence+1/test]
#[test]
fn cli_validates_paths_threshold_and_conflicts() {
    let dir = TempDir::new().unwrap();

    let langs = run_tokei(dir.path(), &["--languages"], &[], None);
    assert!(langs.status.success());
    let langs_out = String::from_utf8_lossy(&langs.stdout);
    assert!(langs_out.contains("Rust") && langs_out.contains("Styx"));

    let missing = run_tokei(dir.path(), &["no_such_path"], &[], None);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("'no_such_path' not found"));

    let bad_threshold = run_tokei(
        dir.path(),
        &["--duplicates", "--duplicate-threshold", "1.5"],
        &[],
        None,
    );
    assert_eq!(bad_threshold.status.code(), Some(1));

    for conflict in [
        &["--files", "--depth", "2"][..],
        &["--sort", "code", "--rsort", "lines"][..],
        &["--output", "json", "--num-format", "commas"][..],
        &["--streaming", "json", "--complexity"][..],
        &["--languages", "."][..],
    ] {
        let out = run_tokei(dir.path(), conflict, &[], None);
        assert!(
            !out.status.success(),
            "expected conflict failure for {conflict:?}"
        );
    }
}

// [spec:tokei:def:cli.formatting/test]
#[test]
fn cli_formatting_numbers_and_badges() {
    let dir = TempDir::new().unwrap();
    let big_rs = (0..1005)
        .map(|i| format!("pub const V{i}: usize = {i};\n"))
        .collect::<String>();
    write_files(
        dir.path(),
        &[("pkg/big.rs", &big_rs), ("pkg/cfg.styx", "key value\n")],
    );

    for (style, expected) in [
        ("commas", "1,005"),
        ("dots", "1.005"),
        ("underscores", "1_005"),
    ] {
        let out = run_tokei(
            dir.path(),
            &["--num-format", style, "--depth", "file"],
            &[("CLICOLOR_FORCE", "1")],
            None,
        );
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.contains(expected), "style={style} stdout={stdout}");
        assert!(stdout.contains("48;2;222;165;132"), "Rust badge RGB");
        assert!(stdout.contains("48;2;88;88;88"), "Fallback badge RGB");
        assert!(stdout.contains('-'), "zero column rendered as dash");
    }

    let compact = run_tokei(
        dir.path(),
        &["--compact", "--depth", "file"],
        &[("CLICOLOR_FORCE", "1")],
        None,
    );
    assert!(compact.status.success());
    let compact_out = String::from_utf8_lossy(&compact.stdout);
    assert!(!compact_out.contains("48;2;222;165;132"));
}

// [spec:tokei:sem:cli.streaming/test]
#[test]
fn cli_streaming_simple_and_json_modes() {
    let dir = TempDir::new().unwrap();
    write_files(
        dir.path(),
        &[("src/main.rs", "fn main() {}\n"), ("app.py", "x = 1\n")],
    );

    let simple = run_tokei(dir.path(), &["--streaming", "simple"], &[], None);
    assert!(simple.status.success());
    let simple_out = String::from_utf8_lossy(&simple.stdout);
    let lines: Vec<&str> = simple_out.lines().collect();
    assert!(lines[0].starts_with('#'));
    assert!(lines[0].contains("language"));
    assert!(lines[1].contains("##########"));
    assert!(lines.len() >= 4);
    assert!(!simple_out.contains("Total"));

    let json_stream = run_tokei(dir.path(), &["--streaming", "json"], &[], None);
    assert!(json_stream.status.success());
    let json_out = String::from_utf8_lossy(&json_stream.stdout);
    let parsed: Vec<Value> = json_out
        .lines()
        .map(|line| serde_json::from_str(line).expect("valid json stream line"))
        .collect();
    assert_eq!(parsed.len(), 2);
    assert!(
        parsed
            .iter()
            .all(|row| row["language"].is_string() && row["stats"].is_object())
    );
    assert!(!json_out.contains("Total"));
}

// [spec:tokei:req:cli.serialization+2/test]
#[test]
fn cli_serialization_input_merge_and_errors() {
    let dir_a = TempDir::new().unwrap();
    let dir_b = TempDir::new().unwrap();
    write_files(dir_a.path(), &[("a.rs", "fn a() {}\n")]);
    write_files(dir_b.path(), &[("b.py", "x = 1\ny = 2\n")]);

    let saved = run_tokei(dir_a.path(), &["--output", "json"], &[], None);
    assert!(saved.status.success());
    let saved_json = String::from_utf8(saved.stdout).unwrap();
    let json_path = dir_a.path().join("prior.json");
    fs::write(&json_path, &saved_json).unwrap();

    let merged = run_tokei(
        dir_b.path(),
        &["-i", json_path.to_str().unwrap(), "--output", "json"],
        &[],
        None,
    );
    assert!(merged.status.success());
    let merged_val: Value = serde_json::from_slice(&merged.stdout).unwrap();
    assert_eq!(merged_val["Rust"]["code"].as_u64(), Some(1));
    assert_eq!(merged_val["Python"]["code"].as_u64(), Some(2));

    let via_stdin = run_tokei(
        dir_b.path(),
        &["-i", "stdin", "--output", "json"],
        &[],
        Some(&saved_json),
    );
    assert!(via_stdin.status.success());
    let stdin_val: Value = serde_json::from_slice(&via_stdin.stdout).unwrap();
    assert_eq!(stdin_val["Rust"]["code"].as_u64(), Some(1));
    assert_eq!(stdin_val["Python"]["code"].as_u64(), Some(2));

    let bad = run_tokei(dir_b.path(), &["-i", "not valid json"], &[], None);
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("Failed to parse input file"));
}

// [spec:tokei:req:cli.summary-table+1/test]
// [spec:tokei:req:cli.tree-view+1/test]
#[test]
fn cli_summary_table_children_and_sorting() {
    let dir = TempDir::new().unwrap();
    write_files(
        dir.path(),
        &[
            ("small.py", "a = 1\n"),
            ("nested/big.py", "a = 1\nb = 2\nc = 3\nd = 4\n"),
            (
                "schema.styx",
                "name demo\nsnippet <<EOF,rust\nfn main() {}\nEOF\n",
            ),
        ],
    );

    let default_out = run_tokei(dir.path(), &["--depth", "file"], &[], None);
    assert!(default_out.status.success());
    let text = String::from_utf8_lossy(&default_out.stdout);
    let py_pos = text.find("Python").expect("Python row");
    let styx_pos = text.find("Styx").expect("Styx row");
    assert!(
        py_pos < styx_pos,
        "simple language should precede language with children"
    );
    assert!(text.contains("├─ Rust"));
    assert!(text.contains("(Total)"));
    let total_line = text
        .lines()
        .find(|line| line.contains("(Total)"))
        .expect("(Total) row");
    assert!(
        total_line.contains("4") && !total_line.contains("5"),
        "expected exact non-doubled Styx (Total) of 4 lines/code: {total_line}"
    );

    let compact_out = run_tokei(dir.path(), &["--compact"], &[], None);
    assert!(compact_out.status.success());
    let compact_text = String::from_utf8_lossy(&compact_out.stdout);
    assert!(!compact_text.contains("├─ Rust"));
    let styx_line = compact_text
        .lines()
        .find(|line| line.contains("Styx"))
        .expect("compact Styx row");
    assert!(
        styx_line.contains("4"),
        "compact Styx row should show summarised 4 lines: {styx_line}"
    );

    let sorted = run_tokei(
        dir.path(),
        &["--sort", "code", "--depth", "file"],
        &[],
        None,
    );
    let rsorted = run_tokei(
        dir.path(),
        &["--rsort", "code", "--depth", "file"],
        &[],
        None,
    );
    let sorted_text = String::from_utf8_lossy(&sorted.stdout);
    let rsorted_text = String::from_utf8_lossy(&rsorted.stdout);
    assert!(sorted_text.find("nested").unwrap() < sorted_text.find("small.py").unwrap());
    assert!(sorted_text.find("schema.styx").unwrap() < sorted_text.find("small.py").unwrap());
    assert!(rsorted_text.find("small.py").unwrap() < rsorted_text.find("schema.styx").unwrap());
}
