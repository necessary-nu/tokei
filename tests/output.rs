use serde_json::Value;
use tempfile::TempDir;
use tokei::{
    AnalysisOptions, Config, DuplicationConfig, FidelityMode, LanguageType, Languages,
    MachineOutput, analyze_rust_duplication,
};

use std::{fs, path::Path};

fn write_files(root: &Path, files: &[(&str, &str)]) {
    for (relative, contents) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent directories");
        }
        fs::write(path, contents).expect("write file");
    }
}

fn fixture_project() -> TempDir {
    let tempdir = TempDir::new().expect("create tempdir");
    write_files(
        tempdir.path(),
        &[
            (
                "src/lib.rs",
                r#"
pub fn add(a: i32, b: i32) -> i32 {
    let result = a + b;
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {
        assert_eq!(2 + 2, 4);
    }
}
"#,
            ),
            (
                "src/dup_a.rs",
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
            (
                "src/dup_b.rs",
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

// [spec:tokei:def:output/test]
// [spec:tokei:def:output.categories/test]
// [spec:tokei:req:output.analysis-sections/test]
// [spec:tokei:def:walk.sort-and-analysis-options/test]
#[test]
fn machine_output_includes_analysis_sections() {
    let tempdir = fixture_project();
    let mut languages = Languages::new();
    languages.get_statistics_with_analysis(
        &[tempdir.path()],
        &[],
        &Config::default(),
        AnalysisOptions {
            fidelity: Some(FidelityMode::Semantic),
            complexity: true,
            entities: true,
        },
    );

    let duplication = analyze_rust_duplication(
        &languages[&LanguageType::Rust],
        DuplicationConfig {
            similarity_threshold: 0.8,
            min_nodes: 10,
            min_lines: 0,
        },
    );
    let output =
        MachineOutput::from_languages(&languages, Some(Default::default()), Some(&duplication));
    let json: Value = serde_json::to_value(output).expect("serialize machine output");

    assert!(json.get("Rust").is_some());
    assert!(json.get("Total").is_some());
    assert!(json.get("Fidelity").is_some());
    assert!(json.get("Complexity").is_some());
    assert!(json.get("Entities").is_some());
    assert!(json.get("Duplication").is_some());
}

// [spec:tokei:req:output.analysis-sections/test]
// [spec:tokei:def:output.categories/test]
#[test]
fn output_omits_none_sections_and_populates_categories() {
    let tempdir = fixture_project();
    let mut languages = Languages::new();
    languages.get_statistics(&[tempdir.path()], &[], &Config::default());

    let output = MachineOutput::from_languages(&languages, None, None);
    let json: Value = serde_json::to_value(output).expect("serialize machine output");

    assert!(json["Categories"]["Rust"]["code"].as_u64().unwrap_or(0) > 0);
    assert!(json["Categories"]["Total"]["tests"].as_u64().unwrap_or(0) > 0);
    assert!(json.get("Fidelity").is_none());
    assert!(json.get("Complexity").is_none());
    assert!(json.get("Entities").is_none());
    assert!(json.get("Duplication").is_none());
}
