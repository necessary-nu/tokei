use std::{fs, path::PathBuf, process::Command};

use serde_json::Value;
use tempfile::TempDir;
use tokei::{Config, FidelityMode, LanguageType, Languages, Scope, SemanticKind};

fn fixture(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)
}

fn temp_copy(path: &str) -> (TempDir, PathBuf) {
    let source = fixture(path);
    let tempdir = TempDir::new().expect("create tempdir");
    let target = tempdir
        .path()
        .join(source.file_name().expect("fixture filename"));
    fs::write(&target, fs::read(&source).expect("read fixture")).expect("write temp fixture");
    (tempdir, target)
}

fn nested_project() -> TempDir {
    let tempdir = TempDir::new().expect("create tempdir");
    let nested = tempdir.path().join("src/nested");
    fs::create_dir_all(&nested).expect("create nested directories");
    fs::write(
        nested.join("deep.rs"),
        r#"
pub fn answer() -> i32 {
    42
}
"#,
    )
    .expect("write nested rust file");
    tempdir
}

#[test]
// [spec:tokei:req:fidelity.legacy-invariance/test]
fn legacy_counts_stay_stable_when_fidelity_is_enabled() {
    let (_tempdir, path) = temp_copy("tests/fidelity/mixed.rs");

    let mut legacy = Languages::new();
    legacy.get_statistics(&[&path], &[], &Config::default());

    let mut with_fidelity = Languages::new();
    with_fidelity.get_statistics_with_fidelity(
        &[&path],
        &[],
        &Config::default(),
        FidelityMode::Semantic,
    );

    let legacy_rust = &legacy[&LanguageType::Rust];
    let fidelity_rust = &with_fidelity[&LanguageType::Rust];

    assert_eq!(legacy_rust.blanks, fidelity_rust.blanks);
    assert_eq!(legacy_rust.comments, fidelity_rust.comments);
    assert_eq!(legacy_rust.code, fidelity_rust.code);
    assert_eq!(legacy_rust.reports.len(), fidelity_rust.reports.len());
    assert!(fidelity_rust.reports[0].fidelity.is_some());
}

#[test]
// [spec:tokei:def:fidelity/test]
// [spec:tokei:req:fidelity.ast-test-scope+1/test]
// [spec:tokei:sem:fidelity.semantic-classification/test]
fn rust_fidelity_splits_prod_and_test_code() {
    let (_tempdir, path) = temp_copy("tests/fidelity/mixed.rs");
    let mut languages = Languages::new();
    languages.get_statistics_with_fidelity(
        &[&path],
        &[],
        &Config::default(),
        FidelityMode::Semantic,
    );

    let report = &languages[&LanguageType::Rust].reports[0];
    let fidelity = report
        .fidelity
        .as_ref()
        .expect("missing Rust fidelity tree");
    let prod = fidelity
        .scopes
        .get(&Scope::Prod)
        .expect("missing prod scope");
    let test = fidelity
        .scopes
        .get(&Scope::Test)
        .expect("missing test scope");

    assert!(prod.code > 0);
    assert!(test.code > 0);
    assert!(prod.kinds.contains_key(&SemanticKind::Declarations));
    assert!(test.kinds.contains_key(&SemanticKind::Declarations));
    assert!(test.kinds.contains_key(&SemanticKind::Imports));
    assert!(test.kinds.contains_key(&SemanticKind::Executable));
}

#[test]
// [spec:tokei:req:fidelity.path-test-scope/test]
// [spec:tokei:sem:fidelity.semantic-classification/test]
fn tsx_test_paths_default_to_test_scope() {
    let path = fixture("tests/fidelity/button.spec.tsx");
    let mut languages = Languages::new();
    languages.get_statistics_with_fidelity(
        &[&path],
        &[],
        &Config::default(),
        FidelityMode::Semantic,
    );

    let report = &languages[&LanguageType::Tsx].reports[0];
    let fidelity = report.fidelity.as_ref().expect("missing TSX fidelity tree");

    assert!(!fidelity.scopes.contains_key(&Scope::Prod));
    let test = fidelity
        .scopes
        .get(&Scope::Test)
        .expect("missing test scope");
    assert!(test.kinds.contains_key(&SemanticKind::Imports));
    assert!(test.kinds.contains_key(&SemanticKind::Declarations));
    assert!(test.kinds.contains_key(&SemanticKind::Executable));
}

#[test]
// [spec:tokei:req:fidelity.ast-test-scope+1/test]
fn python_ast_markers_split_prod_and_test_scope() {
    let (_tempdir, path) = temp_copy("tests/fidelity/mixed_case.py");
    let mut languages = Languages::new();
    languages.get_statistics_with_fidelity(
        &[&path],
        &[],
        &Config::default(),
        FidelityMode::Semantic,
    );

    let report = &languages[&LanguageType::Python].reports[0];
    let fidelity = report
        .fidelity
        .as_ref()
        .expect("missing Python fidelity tree");

    assert!(fidelity.scopes.contains_key(&Scope::Prod));
    assert!(fidelity.scopes.contains_key(&Scope::Test));
}

#[test]
// [spec:tokei:def:cli/test]
// [spec:tokei:req:cli.tree-view/test]
fn cli_text_output_uses_tree_layout_for_fidelity() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bin = env!("CARGO_BIN_EXE_tokei");

    let output = Command::new(bin)
        .current_dir(&manifest_dir)
        .args([
            "tests/fidelity",
            "--fidelity",
            "semantic",
            "--columns",
            "140",
        ])
        .output()
        .expect("run fidelity tree output");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("utf8 tree output");
    assert!(!stdout.contains("Prod"));
    assert!(!stdout.contains("Fidelity ("));
}

#[test]
// [spec:tokei:req:cli.tree-view/test]
fn cli_text_output_honors_terminal_depth() {
    let tempdir = nested_project();
    let bin = env!("CARGO_BIN_EXE_tokei");
    let root = tempdir.path().to_str().expect("tempdir path");

    let shallow = Command::new(bin)
        .current_dir(tempdir.path())
        .args([root, "--depth", "1"])
        .output()
        .expect("run shallow tree output");
    assert!(shallow.status.success());
    let shallow_stdout = String::from_utf8(shallow.stdout).expect("utf8 shallow output");
    assert!(shallow_stdout.contains("src"));
    assert!(!shallow_stdout.contains("deep.rs"));

    let deep = Command::new(bin)
        .current_dir(tempdir.path())
        .args([root, "--depth", "file"])
        .output()
        .expect("run deep tree output");
    assert!(deep.status.success());
    let deep_stdout = String::from_utf8(deep.stdout).expect("utf8 deep output");
    assert!(deep_stdout.contains("nested"));
    assert!(deep_stdout.contains("deep.rs"));
}

#[test]
// [spec:tokei:def:fidelity/test]
// [spec:tokei:req:fidelity.path-truncation/test]
// [spec:tokei:req:fidelity.aggregation/test]
fn cli_json_output_includes_pruned_fidelity_section() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bin = env!("CARGO_BIN_EXE_tokei");

    let output = Command::new(bin)
        .current_dir(&manifest_dir)
        .args([
            "tests/fidelity/mixed.rs",
            "--output",
            "json",
            "--fidelity",
            "semantic",
            "--fidelity-depth",
            "1",
        ])
        .output()
        .expect("run json fidelity output");
    assert!(output.status.success());

    let json: Value = serde_json::from_slice(&output.stdout).expect("valid json output");
    assert!(json.get("Fidelity").is_some());
    assert!(json["Rust"]["reports"][0]["fidelity"].is_object());
    let tests_node =
        &json["Fidelity"]["Rust"]["scopes"]["prod"]["kinds"]["declarations"]["children"]["tests"];
    assert!(tests_node.is_object());
    assert!(
        tests_node.get("children").is_none()
            || tests_node["children"]
                .as_object()
                .expect("path children object")
                .is_empty()
    );
}

#[test]
// [spec:tokei:req:fidelity.styx-semantic/test]
fn styx_fidelity_classifies_schema_imports_and_declarations() {
    let tempdir = TempDir::new().expect("create tempdir");
    let config_path = tempdir.path().join("config.styx");
    fs::write(
        &config_path,
        "\
/// Config header
@ schema.styx

name \"demo\"
server {
    host localhost
    port 8080
}
",
    )
    .expect("write styx fixture");

    let mut languages = Languages::new();
    languages.get_statistics_with_fidelity(
        &[&config_path],
        &[],
        &Config::default(),
        FidelityMode::Semantic,
    );

    let report = &languages[&LanguageType::Styx].reports[0];
    let fidelity = report
        .fidelity
        .as_ref()
        .expect("missing Styx fidelity tree");
    let prod = fidelity
        .scopes
        .get(&Scope::Prod)
        .expect("missing Styx prod scope");
    assert_eq!(prod.code, 6);
    assert_eq!(
        prod.kinds.get(&SemanticKind::Imports).map(|t| t.code),
        Some(1)
    );
    assert_eq!(
        prod.kinds.get(&SemanticKind::Declarations).map(|t| t.code),
        Some(5)
    );
}
