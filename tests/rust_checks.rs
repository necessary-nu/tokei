use std::{fs, path::Path, process::Command};

use serde_json::Value;
use tempfile::TempDir;
use tokei::{
    AnalysisOptions, Config, DuplicationConfig, LanguageType, Languages, Scope,
    aggregate_language_complexity, analyze_rust_duplication,
};

fn write_files(root: &Path, files: &[(&str, &str)]) {
    for (relative, contents) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent directories");
        }
        fs::write(path, contents).expect("write file");
    }
}

fn complexity_project() -> TempDir {
    let tempdir = TempDir::new().expect("create tempdir");
    write_files(
        tempdir.path(),
        &[(
            "src/lib.rs",
            r#"
pub fn add(a: i32, b: i32) -> i32 {
    let result = a + b;
    result
}

pub fn process(items: &[i32]) -> i32 {
    let mut sum = 0;
    if !items.is_empty() {
        for item in items {
            if *item > 0 {
                sum += item;
            }
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoke() {
        if process(&[1, 2, 3]) > 0 {
            assert_eq!(add(1, 2), 3);
        }
    }
}
"#,
        )],
    );
    tempdir
}

fn duplication_project() -> TempDir {
    let tempdir = TempDir::new().expect("create tempdir");
    write_files(
        tempdir.path(),
        &[
            (
                "src/prod_a.rs",
                r#"
pub fn duplicate_sum(items: &[i32]) -> i32 {
    let mut sum = 0;
    if !items.is_empty() {
        for item in items {
            if *item > 0 {
                sum += item;
            }
        }
    }
    sum
}

pub fn near_calc(value: i32) -> i32 {
    let mut total = value;
    if total > 10 {
        total += 1;
    } else {
        total -= 1;
    }
    total
}
"#,
            ),
            (
                "src/prod_b.rs",
                r#"
pub fn duplicate_sum(items: &[i32]) -> i32 {
    let mut sum = 0;
    if !items.is_empty() {
        for item in items {
            if *item > 0 {
                sum += item;
            }
        }
    }
    sum
}

pub fn near_calc_variant(value: i32) -> i32 {
    let mut total = value;
    if total > 10 {
        total += 1;
    }
    total
}
"#,
            ),
            (
                "tests/integration.rs",
                r#"
pub fn duplicate_sum(items: &[i32]) -> i32 {
    let mut sum = 0;
    if !items.is_empty() {
        for item in items {
            if *item > 0 {
                sum += item;
            }
        }
    }
    sum
}
"#,
            ),
        ],
    );
    tempdir
}

#[test]
// [spec:tokei:req:rust-checks.complexity-scoring/test]
fn complexity_keeps_legacy_counts_stable() {
    let tempdir = complexity_project();

    let mut legacy = Languages::new();
    legacy.get_statistics(&[tempdir.path()], &[], &Config::default());

    let mut analyzed = Languages::new();
    analyzed.get_statistics_with_analysis(
        &[tempdir.path()],
        &[],
        &Config::default(),
        AnalysisOptions {
            fidelity: None,
            complexity: true,
            entities: false,
        },
    );

    let legacy_rust = &legacy[&LanguageType::Rust];
    let analyzed_rust = &analyzed[&LanguageType::Rust];

    assert_eq!(legacy_rust.blanks, analyzed_rust.blanks);
    assert_eq!(legacy_rust.comments, analyzed_rust.comments);
    assert_eq!(legacy_rust.code, analyzed_rust.code);
    assert!(analyzed_rust.reports[0].complexity.is_some());
}

#[test]
// [spec:tokei:def:rust-checks.complexity-model/test]
// [spec:tokei:req:rust-checks.complexity-scoring/test]
// [spec:tokei:req:rust-checks.complexity-aggregation/test]
// [spec:tokei:req:fidelity.ast-test-scope+1/test]
fn rust_complexity_reports_scores_and_scopes() {
    let tempdir = complexity_project();
    let mut languages = Languages::new();
    languages.get_statistics_with_analysis(
        &[tempdir.path()],
        &[],
        &Config::default(),
        AnalysisOptions {
            fidelity: None,
            complexity: true,
            entities: false,
        },
    );

    let complexity = aggregate_language_complexity(&languages[&LanguageType::Rust])
        .expect("missing complexity report");
    let add = complexity
        .functions
        .iter()
        .find(|function| function.name == "add")
        .expect("missing add function");
    let process = complexity
        .functions
        .iter()
        .find(|function| function.name == "process")
        .expect("missing process function");
    let smoke = complexity
        .functions
        .iter()
        .find(|function| function.name == "smoke")
        .expect("missing smoke test");

    assert_eq!(add.cyclomatic, 1);
    assert_eq!(add.scope, Scope::Prod);
    assert_eq!(process.cyclomatic, 4);
    assert_eq!(process.scope, Scope::Prod);
    assert_eq!(smoke.scope, Scope::Test);
    assert!(complexity.summary[&Scope::Prod].functions >= 2);
    assert!(complexity.summary[&Scope::Test].functions >= 1);
}

#[test]
// [spec:tokei:def:rust-checks.duplication-model/test]
// [spec:tokei:req:rust-checks.duplication-grouping/test]
// [spec:tokei:sem:rust-checks.duplication-scoping/test]
fn rust_duplication_detects_exact_near_and_mixed_groups() {
    let tempdir = duplication_project();
    let mut languages = Languages::new();
    languages.get_statistics(&[tempdir.path()], &[], &Config::default());

    let duplication = analyze_rust_duplication(
        &languages[&LanguageType::Rust],
        DuplicationConfig {
            similarity_threshold: 0.8,
            min_nodes: 10,
            min_lines: 0,
        },
    );

    assert!(
        duplication
            .groups
            .iter()
            .any(|group| group.kind.to_string() == "Exact" && group.scope.to_string() == "Mixed")
    );
    assert!(
        duplication
            .groups
            .iter()
            .any(|group| group.kind.to_string() == "Near" && group.scope.to_string() == "Prod")
    );
    assert!(
        duplication
            .summary
            .values()
            .any(|summary| summary.groups > 0)
    );
}

#[test]
// [spec:tokei:def:rust-checks/test]
fn cli_json_output_includes_complexity_and_duplication_sections() {
    let tempdir = duplication_project();
    let bin = env!("CARGO_BIN_EXE_tokei");

    let output = Command::new(bin)
        .current_dir(tempdir.path())
        .args([
            tempdir.path().to_str().expect("tempdir path"),
            "--output",
            "json",
            "--complexity",
            "--duplicates",
            "--duplicate-threshold",
            "0.8",
        ])
        .output()
        .expect("run json analysis output");
    assert!(output.status.success());

    let json: Value = serde_json::from_slice(&output.stdout).expect("valid json output");
    assert!(json.get("Complexity").is_some());
    assert!(json.get("Duplication").is_some());
    assert!(json["Complexity"]["Rust"]["functions"].is_array());
    assert!(json["Duplication"]["Rust"]["groups"].is_array());
}

#[test]
// [spec:tokei:req:cli.tree-view+1/test]
// [spec:tokei:req:cli.summary-table+1/test]
fn cli_text_output_inlines_complexity_and_duplication_on_tree() {
    let tempdir = duplication_project();
    let bin = env!("CARGO_BIN_EXE_tokei");

    let output = Command::new(bin)
        .current_dir(tempdir.path())
        .args([
            tempdir.path().to_str().expect("tempdir path"),
            "--complexity",
            "--duplicates",
            "--duplicate-threshold",
            "0.8",
            "--depth",
            "file",
            "--columns",
            "140",
        ])
        .output()
        .expect("run text analysis output");
    assert!(output.status.success());

    let stdout = String::from_utf8(output.stdout).expect("utf8 output");
    assert!(!stdout.contains("Cyclomatic Complexity (Rust)"));
    assert!(!stdout.contains("Code Duplication (Rust)"));
    assert!(!stdout.contains("Prod"));
}

#[test]
// [spec:tokei:req:rust-checks.complexity-scoring/test]
// [spec:tokei:req:rust-checks.complexity-aggregation/test]
fn rust_complexity_all_decisions_nested_and_sort() {
    let empty_report = tokei::analyze_rust_complexity(
        std::path::Path::new("src/empty.rs"),
        b"pub const X: i32 = 1;\n",
    );
    assert!(empty_report.is_none());

    let source = br#"
pub fn z_simple() -> i32 { 1 }
pub fn a_simple() -> i32 { 2 }
pub fn complex(mut n: i32, a: bool, b: bool) -> i32 {
    fn inner(v: i32) -> i32 { if v > 0 { 1 } else { 0 } }
    if a && b || n > 10 { n += 1; }
    while n > 0 { n -= 1; }
    for _ in 0..2 { n += 1; }
    loop { break; }
    match n {
        0 => inner(0),
        _ => inner(n),
    }
}
"#;
    let report =
        tokei::analyze_rust_complexity(std::path::Path::new("src/c.rs"), source).expect("report");
    assert_eq!(report.functions.len(), 3);
    assert_eq!(report.functions[0].name, "complex");
    assert_eq!(report.functions[0].cyclomatic, 10);
    assert_eq!(report.functions[0].start_line, 4);
    assert_eq!(report.functions[1].name, "z_simple");
    assert_eq!(report.functions[2].name, "a_simple");

    let prod = &report.summary[&Scope::Prod];
    assert_eq!(prod.functions, 3);
    assert_eq!(prod.total_cyclomatic, 12);
    assert_eq!(prod.max_cyclomatic, 10);
    assert!((prod.average_cyclomatic - 4.0).abs() < 1e-9);
}

#[test]
// [spec:tokei:def:rust-checks.duplication-model/test]
// [spec:tokei:req:rust-checks.duplication-grouping/test]
// [spec:tokei:sem:rust-checks.duplication-scoping/test]
fn rust_duplication_test_scope_order_and_warnings() {
    let tempdir = TempDir::new().expect("create tempdir");
    let test_dir = tempdir.path().join("tests");
    fs::create_dir_all(&test_dir).expect("create tests dir");
    let body = r#"
#[test]
fn dup_case() {
    let mut sum = 0;
    for i in 0..10 {
        if i % 2 == 0 {
            sum += i;
        }
    }
    assert!(sum > 0);
}
"#;
    fs::write(test_dir.join("a.rs"), body).expect("write a");
    fs::write(test_dir.join("b.rs"), body).expect("write b");

    let mut languages = Languages::new();
    languages.get_statistics(&[tempdir.path()], &[], &Config::default());

    let mut rust_lang = languages.remove(&LanguageType::Rust).expect("rust lang");
    rust_lang
        .reports
        .push(tokei::Report::new(tempdir.path().join("missing_file.rs")));

    let report = analyze_rust_duplication(
        &rust_lang,
        DuplicationConfig {
            similarity_threshold: 0.8,
            min_nodes: 10,
            min_lines: 0,
        },
    );
    assert!(!report.warnings.is_empty());
    let test_group = report
        .groups
        .iter()
        .find(|g| g.scope.to_string() == "Test" && g.kind.to_string() == "Exact")
        .expect("exact test duplicate group");
    assert!(test_group.similarity.is_none());
    let json = serde_json::to_value(test_group).expect("serialize group");
    assert!(json.get("similarity").is_none());
    assert_eq!(
        report.summary[&tokei::DuplicateScope::Test].affected_files,
        2
    );
}
