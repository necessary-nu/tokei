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
// [spec:tokei:req:cli.tree-view+1/test]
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
// [spec:tokei:req:cli.tree-view+1/test]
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

#[test]
// [spec:tokei:req:fidelity.styx-semantic/test]
// [spec:tokei:req:fidelity.path-test-scope/test]
fn styx_nested_unit_attrs_and_test_paths() {
    let tempdir = TempDir::new().expect("create tempdir");
    let prod_path = tempdir.path().join("app.styx");
    fs::write(
        &prod_path,
        "@ schema.styx\nbox {\n    @ inner\n    tag>val\n}\n",
    )
    .expect("write prod styx");
    let test_path = tempdir.path().join("app_test.styx");
    fs::write(&test_path, "name \"fixture\"\n").expect("write test styx");

    let mut languages = Languages::new();
    languages.get_statistics_with_fidelity(
        &[tempdir.path()],
        &[],
        &Config::default(),
        FidelityMode::Semantic,
    );

    let reports = &languages[&LanguageType::Styx].reports;
    let prod_report = reports
        .iter()
        .find(|r| r.name.ends_with("app.styx"))
        .expect("prod report");
    let prod_scope = &prod_report.fidelity.as_ref().expect("fidelity").scopes[&Scope::Prod];
    assert_eq!(
        prod_scope.kinds.get(&SemanticKind::Imports).map(|t| t.code),
        Some(1)
    );
    assert_eq!(
        prod_scope
            .kinds
            .get(&SemanticKind::Declarations)
            .map(|t| t.code),
        Some(4)
    );

    let test_report = reports
        .iter()
        .find(|r| r.name.ends_with("app_test.styx"))
        .expect("test report");
    let test_fidelity = test_report.fidelity.as_ref().expect("test fidelity");
    assert!(test_fidelity.scopes.contains_key(&Scope::Test));
    assert!(!test_fidelity.scopes.contains_key(&Scope::Prod));
}

#[test]
// [spec:tokei:req:fidelity.path-truncation/test]
// [spec:tokei:req:fidelity.aggregation/test]
fn fidelity_truncation_tests_mode_and_merge_mismatch() {
    let tempdir = nested_project();
    let mut tests_langs = Languages::new();
    tests_langs.get_statistics_with_fidelity(
        &[tempdir.path()],
        &[],
        &Config::default(),
        FidelityMode::Tests,
    );
    let tree = tests_langs[&LanguageType::Rust].reports[0]
        .fidelity
        .as_ref()
        .expect("tests fidelity");

    let depth0 = tree.truncate_paths(tokei::FidelityDepth::Levels(0));
    assert!(
        depth0.scopes[&Scope::Prod]
            .path
            .as_ref()
            .expect("path")
            .children
            .is_empty()
    );
    assert_eq!(depth0.code(), tree.code());

    let full = tree.truncate_paths(tokei::FidelityDepth::File);
    assert!(
        !full.scopes[&Scope::Prod]
            .path
            .as_ref()
            .expect("path")
            .children
            .is_empty()
    );

    let mut semantic_langs = Languages::new();
    semantic_langs.get_statistics_with_fidelity(
        &[tempdir.path()],
        &[],
        &Config::default(),
        FidelityMode::Semantic,
    );
    let semantic_report = &semantic_langs[&LanguageType::Rust].reports[0];
    let tests_report = &tests_langs[&LanguageType::Rust].reports[0];

    let mut merged = tree.clone();
    merged.merge(semantic_report.fidelity.as_ref().expect("semantic tree"));
    assert_eq!(merged, *tree);
    assert!(tokei::aggregate_report_fidelity([tests_report, semantic_report]).is_none());
}

#[test]
// [spec:tokei:req:fidelity.ast-test-scope+1/test]
// [spec:tokei:sem:fidelity.semantic-classification/test]
fn fidelity_js_rust_python_ast_scopes_and_misc() {
    let tempdir = TempDir::new().expect("create tempdir");
    let ts_path = tempdir.path().join("src_module.ts");
    fs::write(
        &ts_path,
        r#"
export { foo } from "./foo";
const topLevel = 1;
export function prod(x: number) {
    const local = x + 1;
    return local;
}
test.only("works", () => {
    prod(1);
});
suite("group", () => {
    it("checks", () => { prod(2); });
});
"#,
    )
    .expect("write ts");

    let py_path = tempdir.path().join("worker.py");
    fs::write(
        &py_path,
        r#"
CONST = 1
@dec
def prod():
    local = 2
    return local
class TestAlpha:
    pass
class Custom(TestCase):
    pass
"#,
    )
    .expect("write py");

    let rs_path = tempdir.path().join("lib.rs");
    fs::write(
        &rs_path,
        r#"
#[inline]
pub fn prod() -> i32 { 1 }
#[tokio::test]
async fn async_case() { let _ = prod(); }
"#,
    )
    .expect("write rs");

    let mut languages = Languages::new();
    languages.get_statistics_with_fidelity(
        &[tempdir.path()],
        &[],
        &Config::default(),
        FidelityMode::Semantic,
    );

    let ts_fid = languages[&LanguageType::TypeScript].reports[0]
        .fidelity
        .as_ref()
        .expect("ts fidelity");
    assert!(ts_fid.scopes.contains_key(&Scope::Prod));
    assert!(ts_fid.scopes.contains_key(&Scope::Test));
    assert!(
        ts_fid.scopes[&Scope::Prod]
            .kinds
            .contains_key(&SemanticKind::Imports)
    );
    assert!(
        ts_fid.scopes[&Scope::Prod]
            .kinds
            .contains_key(&SemanticKind::Declarations)
    );
    assert!(
        ts_fid.scopes[&Scope::Prod]
            .kinds
            .contains_key(&SemanticKind::Executable)
    );

    let py_fid = languages[&LanguageType::Python].reports[0]
        .fidelity
        .as_ref()
        .expect("py fidelity");
    assert!(py_fid.scopes.contains_key(&Scope::Test));
    assert!(
        py_fid.scopes[&Scope::Prod]
            .kinds
            .contains_key(&SemanticKind::Misc)
    );

    let rs_fid = languages[&LanguageType::Rust].reports[0]
        .fidelity
        .as_ref()
        .expect("rs fidelity");
    assert!(rs_fid.scopes.contains_key(&Scope::Prod));
    assert!(rs_fid.scopes.contains_key(&Scope::Test));
}
