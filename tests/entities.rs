use tempfile::TempDir;
use tokei::{AnalysisOptions, Config, LanguageType, Languages, MachineOutput};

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
pub struct Service;
pub enum State { Ready }

pub mod api {
    pub fn helper() {}
}

#[cfg(test)]
mod tests {
    #[test]
    fn smoke() {}
}
"#,
            ),
            (
                "web/app.ts",
                r#"
interface Config { enabled: boolean }
class Widget {}
function build(config: Config) { return config.enabled; }
describe("widget", () => {
  test("builds", () => {
    build({ enabled: true });
  });
});
"#,
            ),
            (
                "py/service.py",
                r#"
from unittest import TestCase

class Worker:
    pass

def run():
    return 1

class TestWorker(TestCase):
    pass

def test_basic():
    assert run() == 1
"#,
            ),
        ],
    );
    tempdir
}

#[test]
// [spec:tokei:def:entities/test]
// [spec:tokei:req:entities.rust+1/test]
// [spec:tokei:req:entities.js-ts/test]
// [spec:tokei:req:entities.python/test]
// [spec:tokei:sem:entities.aggregation/test]
fn entity_analysis_counts_supported_ast_languages() {
    let tempdir = fixture_project();
    let mut languages = Languages::new();
    languages.get_statistics_with_analysis(
        &[tempdir.path()],
        &[],
        &Config::default(),
        AnalysisOptions {
            fidelity: None,
            complexity: false,
            entities: true,
        },
    );

    let rust = &languages[&LanguageType::Rust];
    let rust_entities = rust.reports[0].entities.as_ref().expect("rust entities");
    assert_eq!(rust_entities.normalized.modules, 2);
    assert_eq!(rust_entities.normalized.types, 2);
    assert_eq!(rust_entities.normalized.tests, 1);

    let ts = &languages[&LanguageType::TypeScript];
    let ts_entities = ts.reports[0].entities.as_ref().expect("ts entities");
    assert_eq!(ts_entities.normalized.functions, 1);
    assert_eq!(ts_entities.normalized.types, 2);
    assert_eq!(ts_entities.normalized.tests, 1);

    let python = &languages[&LanguageType::Python];
    let py_entities = python.reports[0]
        .entities
        .as_ref()
        .expect("python entities");
    assert_eq!(py_entities.normalized.functions, 2);
    assert_eq!(py_entities.normalized.types, 2);
    assert_eq!(py_entities.normalized.tests, 1);
}

#[test]
// [spec:tokei:def:entities/test]
// [spec:tokei:sem:entities.aggregation/test]
fn machine_output_includes_entities_when_requested() {
    let tempdir = fixture_project();
    let mut languages = Languages::new();
    languages.get_statistics_with_analysis(
        &[tempdir.path()],
        &[],
        &Config::default(),
        AnalysisOptions {
            fidelity: None,
            complexity: false,
            entities: true,
        },
    );

    let output = MachineOutput::from_languages(&languages, None, None);
    let json = serde_json::to_value(output).expect("serialize machine output");
    assert!(json.get("Entities").is_some());
    assert_eq!(
        json["Entities"]["Total"]["normalized"]["functions"].as_u64(),
        Some(5)
    );
    assert_eq!(
        json["Entities"]["Total"]["normalized"]["types"].as_u64(),
        Some(6)
    );
    assert_eq!(
        json["Entities"]["Total"]["normalized"]["tests"].as_u64(),
        Some(3)
    );
}
