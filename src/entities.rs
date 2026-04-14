use std::collections::BTreeMap;
use std::path::Path;

use arborium_tree_sitter::{Node, Parser, Tree};

use crate::{Language, LanguageType, Report};

/// Cross-language normalized entity counters.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct EntityCounts {
    /// Count of function-like declarations.
    pub functions: usize,
    /// Count of type-like declarations.
    pub types: usize,
    /// Count of module-like declarations.
    pub modules: usize,
    /// Count of executable test cases.
    pub tests: usize,
}

impl EntityCounts {
    fn merge(&mut self, other: &Self) {
        self.functions += other.functions;
        self.types += other.types;
        self.modules += other.modules;
        self.tests += other.tests;
    }
}

/// Typed entity counts for a file, language, or total aggregate.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct EntityReport {
    /// Cross-language normalized counts.
    pub normalized: EntityCounts,
    /// Language-specific detailed counts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub detailed: BTreeMap<String, usize>,
}

impl EntityReport {
    /// Merge another entity report into this one.
    pub fn merge(&mut self, other: &Self) {
        self.normalized.merge(&other.normalized);
        for (key, value) in &other.detailed {
            *self.detailed.entry(key.clone()).or_default() += value;
        }
    }

    /// Returns true when the report has no counts.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.normalized == EntityCounts::default() && self.detailed.is_empty()
    }
}

/// Structured entity aggregates keyed by language type.
pub type EntityOutput = BTreeMap<LanguageType, EntityReport>;

/// Analyze a source file for typed entities when the language supports AST parsing.
#[must_use]
pub fn analyze_entities(
    language: LanguageType,
    path: &Path,
    source: &[u8],
) -> Option<EntityReport> {
    let tree = parse_tree(language, source)?;
    let mut report = EntityReport::default();
    let root = tree.root_node();
    let path_is_test = path_is_test(language, path);

    walk(root, &mut |node| {
        if !node.is_named() {
            return;
        }

        match language {
            LanguageType::Rust => collect_rust_entities(node, source, path_is_test, &mut report),
            LanguageType::JavaScript | LanguageType::TypeScript | LanguageType::Tsx => {
                collect_js_like_entities(node, source, &mut report)
            }
            LanguageType::Python => collect_python_entities(node, source, &mut report),
            _ => {}
        }
    });

    (!report.is_empty()).then_some(report)
}

/// Aggregate entity reports across a language.
#[must_use]
pub fn aggregate_language_entities(language: &Language) -> Option<EntityReport> {
    let mut total = EntityReport::default();
    let mut has_entities = false;

    for report in &language.reports {
        if let Some(entities) = aggregate_report_entities(report) {
            total.merge(&entities);
            has_entities = true;
        }
    }

    has_entities.then_some(total)
}

/// Read the entity report attached to an individual file report.
#[must_use]
pub fn aggregate_report_entities(report: &Report) -> Option<EntityReport> {
    report.entities.clone()
}

fn parse_tree(language: LanguageType, source: &[u8]) -> Option<Tree> {
    let mut parser = Parser::new();

    match language {
        LanguageType::Rust => parser
            .set_language(&arborium_rust::language().into())
            .ok()?,
        LanguageType::JavaScript => parser
            .set_language(&arborium_javascript::language().into())
            .ok()?,
        LanguageType::TypeScript => parser
            .set_language(&arborium_typescript::language().into())
            .ok()?,
        LanguageType::Tsx => parser.set_language(&arborium_tsx::language().into()).ok()?,
        LanguageType::Python => parser
            .set_language(&arborium_python::language().into())
            .ok()?,
        _ => return None,
    }

    parser.parse(source, None)
}

fn collect_rust_entities(
    node: Node<'_>,
    source: &[u8],
    path_is_test: bool,
    report: &mut EntityReport,
) {
    match node.kind() {
        "function_item" => {
            bump(report, "functions");
            report.normalized.functions += 1;
            if rust_is_test_function(node, source, path_is_test) {
                bump(report, "tests");
                report.normalized.tests += 1;
            }
        }
        "mod_item" => {
            bump(report, "modules");
            report.normalized.modules += 1;
            if rust_is_test_module(node, source, path_is_test) {
                bump(report, "test_modules");
            }
        }
        "struct_item" => {
            bump(report, "structs");
            report.normalized.types += 1;
        }
        "enum_item" => {
            bump(report, "enums");
            report.normalized.types += 1;
        }
        "union_item" => {
            bump(report, "unions");
            report.normalized.types += 1;
        }
        "trait_item" => {
            bump(report, "traits");
            report.normalized.types += 1;
        }
        "impl_item" => bump(report, "impls"),
        "type_item" => {
            bump(report, "type_aliases");
            report.normalized.types += 1;
        }
        "const_item" => bump(report, "consts"),
        "static_item" => bump(report, "statics"),
        _ => {}
    }
}

fn collect_js_like_entities(node: Node<'_>, source: &[u8], report: &mut EntityReport) {
    match node.kind() {
        "function_declaration" | "generator_function_declaration" => {
            bump(report, "functions");
            report.normalized.functions += 1;
        }
        "method_definition" => {
            bump(report, "methods");
            report.normalized.functions += 1;
        }
        "class_declaration" | "abstract_class_declaration" => {
            bump(report, "classes");
            report.normalized.types += 1;
        }
        "interface_declaration" => {
            bump(report, "interfaces");
            report.normalized.types += 1;
        }
        "enum_declaration" => {
            bump(report, "enums");
            report.normalized.types += 1;
        }
        "type_alias_declaration" => {
            bump(report, "type_aliases");
            report.normalized.types += 1;
        }
        "call_expression" => {
            if let Some(kind) = js_like_test_kind(node, source) {
                match kind {
                    JsTestKind::Test => {
                        bump(report, "tests");
                        report.normalized.tests += 1;
                    }
                    JsTestKind::Suite => bump(report, "test_suites"),
                }
            }
        }
        _ => {}
    }
}

fn collect_python_entities(node: Node<'_>, source: &[u8], report: &mut EntityReport) {
    match node.kind() {
        "function_definition" => {
            bump(report, "functions");
            report.normalized.functions += 1;
            if python_is_test_function(node, source) {
                bump(report, "tests");
                report.normalized.tests += 1;
            }
        }
        "class_definition" => {
            bump(report, "classes");
            report.normalized.types += 1;
            if python_is_test_class(node, source) {
                bump(report, "test_classes");
            }
        }
        _ => {}
    }
}

fn rust_is_test_function(node: Node<'_>, source: &[u8], path_is_test: bool) -> bool {
    node.kind() == "function_item"
        && (path_is_test
            || node.utf8_text(source).ok().is_some_and(|text| {
                text.contains("#[test]")
                    || text.contains("#[bench]")
                    || text.contains("tokio::test")
            }))
}

fn rust_is_test_module(node: Node<'_>, source: &[u8], path_is_test: bool) -> bool {
    node.kind() == "mod_item"
        && (path_is_test
            || node
                .utf8_text(source)
                .ok()
                .is_some_and(|text| text.contains("cfg(test)") || text.contains("mod tests")))
}

#[derive(Clone, Copy)]
enum JsTestKind {
    Test,
    Suite,
}

fn js_like_test_kind(node: Node<'_>, source: &[u8]) -> Option<JsTestKind> {
    let name = node
        .child_by_field_name("function")
        .or_else(|| node.named_child(0))
        .and_then(|child| child.utf8_text(source).ok())?;

    if is_js_callee(name, &["test", "it"]) {
        Some(JsTestKind::Test)
    } else if is_js_callee(name, &["describe", "suite"]) {
        Some(JsTestKind::Suite)
    } else {
        None
    }
}

fn is_js_callee(name: &str, callees: &[&str]) -> bool {
    callees.iter().any(|callee| {
        name == *callee
            || name.starts_with(&format!("{callee}."))
            || name.ends_with(&format!(".{callee}"))
    })
}

fn python_is_test_function(node: Node<'_>, source: &[u8]) -> bool {
    node.child_by_field_name("name")
        .and_then(|child| child.utf8_text(source).ok())
        .is_some_and(|name| name.starts_with("test_"))
}

fn python_is_test_class(node: Node<'_>, source: &[u8]) -> bool {
    let name_is_test = node
        .child_by_field_name("name")
        .and_then(|child| child.utf8_text(source).ok())
        .is_some_and(|name| name.starts_with("Test"));

    name_is_test
        || node
            .utf8_text(source)
            .ok()
            .and_then(|text| text.lines().next())
            .is_some_and(|header| header.contains("TestCase"))
}

fn path_is_test(language: LanguageType, path: &Path) -> bool {
    let path = path.to_string_lossy().to_ascii_lowercase();
    let filename = path
        .rsplit(std::path::MAIN_SEPARATOR)
        .next()
        .unwrap_or(path.as_str());

    match language {
        LanguageType::Rust => {
            path.contains("/tests/") || path.contains("\\tests\\") || filename.ends_with("_test.rs")
        }
        LanguageType::JavaScript | LanguageType::TypeScript | LanguageType::Tsx => {
            path.contains("/__tests__/")
                || path.contains("\\__tests__\\")
                || path.contains("/tests/")
                || path.contains("\\tests\\")
                || path.contains("/test/")
                || path.contains("\\test\\")
                || filename.ends_with(".test.js")
                || filename.ends_with(".test.jsx")
                || filename.ends_with(".test.ts")
                || filename.ends_with(".test.tsx")
                || filename.ends_with(".spec.js")
                || filename.ends_with(".spec.jsx")
                || filename.ends_with(".spec.ts")
                || filename.ends_with(".spec.tsx")
        }
        LanguageType::Python => {
            path.contains("/tests/")
                || path.contains("\\tests\\")
                || filename.starts_with("test_")
                || filename.ends_with("_test.py")
        }
        _ => false,
    }
}

fn walk(node: Node<'_>, visit: &mut impl FnMut(Node<'_>)) {
    visit(node);

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk(child, visit);
    }
}

fn bump(report: &mut EntityReport, key: &str) {
    *report.detailed.entry(key.to_owned()).or_default() += 1;
}
