use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Map, Value, json};
use tokei::{LanguageType, Scope};

use crate::state::{AnalysisRecord, AnalysisSections};

use super::params::{SortMetric, display_path};

#[derive(Clone)]
pub(super) struct FileRecord {
    pub(super) language: String,
    pub(super) path: String,
    pub(super) parent: String,
    pub(super) depth: usize,
    pub(super) lines: usize,
    pub(super) code: usize,
    pub(super) comments: usize,
    pub(super) blanks: usize,
    pub(super) tests: usize,
    pub(super) entities: Option<tokei::EntityReport>,
}

#[derive(Default)]
struct DirectoryRollup {
    path: String,
    depth: usize,
    files: usize,
    lines: usize,
    code: usize,
    comments: usize,
    blanks: usize,
    tests: usize,
    test_files: usize,
    languages: BTreeMap<String, usize>,
    entities: Option<tokei::EntityReport>,
}

pub(super) fn top_languages(record: &AnalysisRecord, sort: SortMetric, limit: usize) -> Vec<Value> {
    let mut languages = record
        .output
        .languages
        .iter()
        .map(|(language_type, language)| {
            let summary = language.summarise();
            let entity_totals = language
                .reports
                .iter()
                .filter_map(|report| report.entities.as_ref())
                .fold(tokei::EntityReport::default(), |mut total, entities| {
                    total.merge(entities);
                    total
                });
            json!({
                "language": language_type.name(),
                "files": language.reports.len(),
                "lines": summary.lines(),
                "code": summary.code,
                "comments": summary.comments,
                "blanks": summary.blanks,
                "inaccurate": summary.inaccurate,
                "entities": (!entity_totals.is_empty()).then_some(entity_summary_value(&entity_totals)),
            })
        })
        .collect::<Vec<_>>();
    sort_objects(&mut languages, sort, "language");
    languages.truncate(limit);
    languages
}

pub(super) fn top_files(record: &AnalysisRecord, sort: SortMetric, limit: usize) -> Vec<Value> {
    let mut files = file_records(record)
        .into_iter()
        .map(|file| {
            json!({
                "language": file.language,
                "path": file.path,
                "directory": file.parent,
                "depth": file.depth,
                "lines": file.lines,
                "code": file.code,
                "comments": file.comments,
                "blanks": file.blanks,
                "tests": file.tests,
                "entities": file.entities.as_ref().map(entity_summary_value),
            })
        })
        .collect::<Vec<_>>();
    sort_objects(&mut files, sort, "path");
    files.truncate(limit);
    files
}

// [spec:tokei:def:mcp.discovery+1]
pub(super) fn test_locations(record: &AnalysisRecord, limit: usize) -> Vec<Value> {
    let mut files = file_records(record)
        .into_iter()
        .filter(|file| file.tests > 0 || is_test_like_path(&file.path))
        .map(|file| {
            json!({
                "language": file.language,
                "path": file.path,
                "directory": file.parent,
                "lines": file.lines,
                "code": file.code,
                "tests": file.tests,
                "entities": file.entities.as_ref().map(entity_summary_value),
            })
        })
        .collect::<Vec<_>>();
    sort_objects(&mut files, SortMetric::Lines, "path");
    files.truncate(limit);
    files
}

// [spec:tokei:sem:mcp.refactor+1]
pub(super) fn complexity_hotspots(record: &AnalysisRecord) -> Vec<Value> {
    record
        .output
        .complexity
        .as_ref()
        .and_then(|complexity| complexity.languages.get(&LanguageType::Rust))
        .map(|report| {
            report
                .functions
                .iter()
                .map(|function| {
                    json!({
                        "name": function.name,
                        "path": display_path(&function.path, &record.cwd),
                        "scope": function.scope,
                        "startLine": function.start_line,
                        "endLine": function.end_line,
                        "cyclomatic": function.cyclomatic,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

// [spec:tokei:sem:mcp.refactor+1]
pub(super) fn duplicate_hotspots(record: &AnalysisRecord) -> Vec<Value> {
    record
        .output
        .duplication
        .as_ref()
        .map(|duplication| {
            duplication
                .rust
                .groups
                .iter()
                .map(|group| {
                    json!({
                        "kind": group.kind,
                        "scope": group.scope,
                        "duplicatedLines": group.duplicated_lines,
                        "similarity": group.similarity,
                        "memberCount": group.members.len(),
                        "members": group.members.iter().map(|member| {
                            json!({
                                "name": member.name,
                                "path": display_path(&member.path, &record.cwd),
                                "scope": member.scope,
                                "startLine": member.start_line,
                                "endLine": member.end_line,
                            })
                        }).collect::<Vec<_>>(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

// [spec:tokei:def:mcp.discovery+1]
pub(super) fn build_directory_rollups(
    record: &AnalysisRecord,
    max_depth: usize,
    limit: usize,
    tests_only: bool,
) -> Vec<Value> {
    let mut directories = BTreeMap::<String, DirectoryRollup>::new();

    for file in file_records(record) {
        let parents = parent_directories(&file.path, max_depth);
        for (directory, depth) in parents {
            let entry = directories
                .entry(directory.clone())
                .or_insert_with(|| DirectoryRollup {
                    path: directory.clone(),
                    depth,
                    ..DirectoryRollup::default()
                });
            entry.files += 1;
            entry.lines += file.lines;
            entry.code += file.code;
            entry.comments += file.comments;
            entry.blanks += file.blanks;
            entry.tests += file.tests;
            entry.test_files += usize::from(file.tests > 0 || is_test_like_path(&file.path));
            *entry.languages.entry(file.language.clone()).or_default() += file.code;
            if let Some(entities) = file.entities.as_ref() {
                entry
                    .entities
                    .get_or_insert_with(tokei::EntityReport::default)
                    .merge(entities);
            }
        }
    }

    let mut items = directories
        .into_values()
        .filter(|dir| !tests_only || dir.tests > 0 || dir.test_files > 0)
        .map(|dir| {
            let mut languages = dir
                .languages
                .into_iter()
                .map(|(language, code)| json!({ "language": language, "code": code }))
                .collect::<Vec<_>>();
            sort_objects(&mut languages, SortMetric::Code, "language");
            json!({
                "path": dir.path,
                "depth": dir.depth,
                "files": dir.files,
                "lines": dir.lines,
                "code": dir.code,
                "comments": dir.comments,
                "blanks": dir.blanks,
                "tests": dir.tests,
                "testFiles": dir.test_files,
                "languages": languages,
                "entities": dir.entities.as_ref().map(entity_summary_value),
            })
        })
        .collect::<Vec<_>>();
    sort_objects(&mut items, SortMetric::Code, "path");
    items.truncate(limit);
    items
}

pub(super) fn file_records(record: &AnalysisRecord) -> Vec<FileRecord> {
    record
        .output
        .languages
        .iter()
        .flat_map(|(language_type, language)| {
            language.reports.iter().map(move |report| {
                let path = display_path(&report.name, &record.cwd);
                let parent = Path::new(&path)
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .map(|parent| parent.display().to_string())
                    .unwrap_or_else(|| ".".to_owned());
                let tests = report
                    .entities
                    .as_ref()
                    .map(|entities| entities.normalized.tests)
                    .unwrap_or_else(|| usize::from(is_test_like_path(&path)));
                let depth = Path::new(&path).components().count().saturating_sub(1);

                FileRecord {
                    language: language_type.name().to_owned(),
                    path,
                    parent,
                    depth,
                    lines: report.stats.lines(),
                    code: report.stats.code,
                    comments: report.stats.comments,
                    blanks: report.stats.blanks,
                    tests,
                    entities: report.entities.clone(),
                }
            })
        })
        .collect()
}

// [spec:tokei:def:mcp.discovery+1]
pub(super) fn parent_directories(path: &str, max_depth: usize) -> Vec<(String, usize)> {
    let parts = path
        .split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    if parts.len() <= 1 {
        return vec![(".".to_owned(), 0)];
    }

    let dir_parts = &parts[..parts.len() - 1];
    let mut directories = vec![(".".to_owned(), 0)];
    for depth in 1..=dir_parts.len().min(max_depth.max(1)) {
        directories.push((dir_parts[..depth].join("/"), depth));
    }
    directories
}

pub(super) fn entity_summary_value(report: &tokei::EntityReport) -> Value {
    json!({
        "normalized": {
            "functions": report.normalized.functions,
            "types": report.normalized.types,
            "modules": report.normalized.modules,
            "tests": report.normalized.tests,
        },
        "detailed": report.detailed,
    })
}

// [spec:tokei:def:mcp.discovery+1]
pub(super) fn is_test_like_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.starts_with("tests/")
        || lower.starts_with("test/")
        || lower.starts_with("__tests__/")
        || lower.contains("/tests/")
        || lower.contains("/test/")
        || lower.contains("/__tests__/")
        || lower.ends_with("_test.rs")
        || lower.ends_with("_test.py")
        || lower.ends_with(".test.ts")
        || lower.ends_with(".test.tsx")
        || lower.ends_with(".test.js")
        || lower.ends_with(".spec.ts")
        || lower.ends_with(".spec.tsx")
        || lower.ends_with(".spec.js")
        || lower
            .rsplit('/')
            .next()
            .is_some_and(|name| name.starts_with("test_"))
}

// [spec:tokei:sem:mcp.refactor+1]
pub(super) fn sort_objects(items: &mut [Value], metric: SortMetric, tie_break_key: &str) {
    items.sort_by(|left, right| {
        metric_value(right, metric)
            .cmp(&metric_value(left, metric))
            .then_with(|| {
                right
                    .get(tie_break_key)
                    .and_then(Value::as_str)
                    .cmp(&left.get(tie_break_key).and_then(Value::as_str))
            })
    });
}

fn metric_value(value: &Value, metric: SortMetric) -> u64 {
    match metric {
        SortMetric::Code => value.get("code").and_then(Value::as_u64).unwrap_or(0),
        SortMetric::Lines => value
            .get("lines")
            .or_else(|| value.get("duplicatedLines"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        SortMetric::Comments => value.get("comments").and_then(Value::as_u64).unwrap_or(0),
        SortMetric::Blanks => value.get("blanks").and_then(Value::as_u64).unwrap_or(0),
    }
}

// [spec:tokei:req:mcp.summary+1]
pub(super) fn build_fidelity_summary(fidelity: &tokei::FidelityOutput) -> Value {
    let total = &fidelity.totals;
    let scopes = total
        .scopes
        .iter()
        .map(|(scope, tree)| {
            let kinds = tree
                .kinds
                .iter()
                .map(|(kind, path_tree)| {
                    (
                        kind.to_string().to_ascii_lowercase(),
                        json!({
                            "code": path_tree.code,
                            "paths": path_tree,
                        }),
                    )
                })
                .collect::<Map<String, Value>>();
            let scope_name = match scope {
                Scope::Prod => "prod",
                Scope::Test => "test",
            };
            (
                scope_name.to_owned(),
                json!({
                    "code": tree.code,
                    "kinds": kinds,
                    "path": tree.path,
                }),
            )
        })
        .collect::<Map<String, Value>>();
    json!({
        "mode": total.mode,
        "scopes": scopes,
    })
}

pub(super) fn available_sections_value(sections: AnalysisSections) -> Value {
    json!({
        "fidelity": { "requested": sections.fidelity.requested, "present": sections.fidelity.present },
        "complexity": { "requested": sections.complexity.requested, "present": sections.complexity.present },
        "entities": { "requested": sections.entities.requested, "present": sections.entities.present },
        "duplication": { "requested": sections.duplication.requested, "present": sections.duplication.present },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // [spec:tokei:def:mcp.discovery+1/test]
    #[test]
    fn parent_directories_root_file() {
        assert_eq!(
            parent_directories("Cargo.toml", 3),
            vec![(".".to_owned(), 0)]
        );
    }

    // [spec:tokei:def:mcp.discovery+1/test]
    #[test]
    fn parent_directories_nested() {
        assert_eq!(
            parent_directories("src/frontend/tests.rs", 3),
            vec![
                (".".to_owned(), 0),
                ("src".to_owned(), 1),
                ("src/frontend".to_owned(), 2),
            ]
        );
    }

    // [spec:tokei:def:mcp.discovery+1/test]
    #[test]
    fn parent_directories_respects_max_depth() {
        assert_eq!(
            parent_directories("a/b/c/d/e.rs", 2),
            vec![
                (".".to_owned(), 0),
                ("a".to_owned(), 1),
                ("a/b".to_owned(), 2),
            ]
        );
    }

    // [spec:tokei:def:mcp.discovery+1/test]
    #[test]
    fn parent_directories_zero_depth_treated_as_one() {
        assert_eq!(
            parent_directories("src/lib.rs", 0),
            vec![(".".to_owned(), 0), ("src".to_owned(), 1)]
        );
    }

    // [spec:tokei:def:mcp.discovery+1/test]
    #[test]
    fn is_test_like_path_matches_test_directories() {
        assert!(is_test_like_path("tests/integration.rs"));
        assert!(is_test_like_path("test/unit.py"));
        assert!(is_test_like_path("__tests__/app.tsx"));
        assert!(is_test_like_path("src/tests/helpers.rs"));
        assert!(is_test_like_path("src/test/util.py"));
        assert!(is_test_like_path("packages/ui/__tests__/button.tsx"));
    }

    // [spec:tokei:def:mcp.discovery+1/test]
    #[test]
    fn is_test_like_path_matches_suffixes() {
        assert!(is_test_like_path("src/foo_test.rs"));
        assert!(is_test_like_path("src/foo_test.py"));
        assert!(is_test_like_path("src/foo.test.ts"));
        assert!(is_test_like_path("src/foo.test.tsx"));
        assert!(is_test_like_path("src/foo.test.js"));
        assert!(is_test_like_path("src/foo.spec.ts"));
    }

    // [spec:tokei:def:mcp.discovery+1/test]
    #[test]
    fn is_test_like_path_matches_test_prefix() {
        assert!(is_test_like_path("src/test_foo.py"));
        assert!(is_test_like_path("pkg/sub/test_helpers.rs"));
    }

    // [spec:tokei:def:mcp.discovery+1/test]
    #[test]
    fn is_test_like_path_rejects_non_tests() {
        assert!(!is_test_like_path("src/lib.rs"));
        assert!(!is_test_like_path("src/testutil.rs"));
        assert!(!is_test_like_path("src/contest.rs"));
    }

    // [spec:tokei:sem:mcp.refactor+1/test]
    #[test]
    fn sort_objects_sorts_by_metric_descending() {
        let mut items = vec![
            json!({ "path": "a", "code": 10 }),
            json!({ "path": "b", "code": 30 }),
            json!({ "path": "c", "code": 20 }),
        ];
        sort_objects(&mut items, SortMetric::Code, "path");
        assert_eq!(items[0]["path"], "b");
        assert_eq!(items[1]["path"], "c");
        assert_eq!(items[2]["path"], "a");
    }

    // [spec:tokei:sem:mcp.refactor+1/test]
    #[test]
    fn sort_objects_tie_break_by_key() {
        let mut items = vec![
            json!({ "path": "z", "code": 10 }),
            json!({ "path": "a", "code": 10 }),
        ];
        sort_objects(&mut items, SortMetric::Code, "path");
        assert_eq!(items[0]["path"], "z");
        assert_eq!(items[1]["path"], "a");
    }

    // [spec:tokei:sem:mcp.refactor+1/test]
    #[test]
    fn sort_objects_lines_falls_back_to_duplicated_lines() {
        let mut items = vec![
            json!({ "kind": "fn", "duplicatedLines": 5 }),
            json!({ "kind": "impl", "duplicatedLines": 20 }),
        ];
        sort_objects(&mut items, SortMetric::Lines, "kind");
        assert_eq!(items[0]["kind"], "impl");
    }
}
