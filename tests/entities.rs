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

#[test]
// [spec:tokei:def:entities/test]
// [spec:tokei:req:entities.rust+1/test]
// [spec:tokei:req:entities.js-ts/test]
// [spec:tokei:req:entities.python/test]
fn entities_detailed_counts_all_languages() {
    let tempdir = TempDir::new().expect("create tempdir");
    write_files(
        tempdir.path(),
        &[
            (
                "src/items.rs",
                r#"
pub union Raw { a: u8 }
pub trait Run {}
pub type Alias = u8;
pub const LIMIT: usize = 1;
pub static COUNT: usize = 0;
impl Run for Alias {}
#[bench]
fn bench_it() {}
#[tokio::test]
async fn async_it() {}
"#,
            ),
            (
                "web/app.tsx",
                r#"
enum Mode { A }
type Id = string;
abstract class Base {
    run() { return 1; }
}
function* gen() { yield 1; }
suite("grp", () => {
    it("one", () => {});
    test.only("two", () => {});
});
"#,
            ),
            (
                "py/checks.py",
                r#"
class TestOnlyName:
    pass
class CustomSuite(TestCase):
    pass
"#,
            ),
        ],
    );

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

    let rs = languages[&LanguageType::Rust].reports[0]
        .entities
        .as_ref()
        .expect("rust entities");
    assert_eq!(rs.detailed.get("unions"), Some(&1));
    assert_eq!(rs.detailed.get("traits"), Some(&1));
    assert_eq!(rs.detailed.get("type_aliases"), Some(&1));
    assert_eq!(rs.detailed.get("impls"), Some(&1));
    assert_eq!(rs.detailed.get("consts"), Some(&1));
    assert_eq!(rs.detailed.get("statics"), Some(&1));
    assert_eq!(rs.normalized.types, 3);
    assert_eq!(rs.normalized.tests, 2);

    let tsx = languages[&LanguageType::Tsx].reports[0]
        .entities
        .as_ref()
        .expect("tsx entities");
    assert_eq!(tsx.detailed.get("methods"), Some(&1));
    assert_eq!(tsx.detailed.get("functions"), Some(&1));
    assert_eq!(tsx.detailed.get("classes"), Some(&1));
    assert_eq!(tsx.detailed.get("enums"), Some(&1));
    assert_eq!(tsx.detailed.get("type_aliases"), Some(&1));
    assert_eq!(tsx.detailed.get("test_suites"), Some(&1));
    assert_eq!(tsx.normalized.functions, 2);
    assert_eq!(tsx.normalized.types, 3);
    assert_eq!(tsx.normalized.tests, 2);

    let py = languages[&LanguageType::Python].reports[0]
        .entities
        .as_ref()
        .expect("py entities");
    assert_eq!(py.detailed.get("test_classes"), Some(&2));
}

#[test]
// [spec:tokei:sem:entities.aggregation/test]
fn entities_empty_and_unsupported_return_none() {
    assert!(tokei::analyze_entities(LanguageType::Styx, Path::new("a.styx"), b"k v\n").is_none());
    assert!(tokei::analyze_entities(LanguageType::C, Path::new("a.c"), b"int f(){}").is_none());
    assert!(
        tokei::analyze_entities(LanguageType::Rust, Path::new("a.rs"), b"// only comment\n")
            .is_none()
    );
    let empty_lang = tokei::Language::new();
    assert!(tokei::aggregate_language_entities(&empty_lang).is_none());
}
