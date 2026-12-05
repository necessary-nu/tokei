use std::{collections::BTreeMap, path::Path};

use ntreesitter_runtime::Node;

use crate::{syntax_tree::parse_tree, LanguageType};

use super::{CodeLineMetric, FidelityMode, FidelityTree, Scope, SemanticKind};

/// A per-line scope map for Rust source.
#[derive(Clone, Debug)]
// [spec:tokei:req:fidelity.ast-test-scope]
pub(crate) struct RustScopeMap {
    scopes: Vec<Scope>,
}

impl RustScopeMap {
    // [spec:tokei:req:fidelity.ast-test-scope]
    pub(crate) fn scope_for_span(&self, start_line: usize, end_line: usize) -> Scope {
        let start = start_line.saturating_sub(1);
        let end = end_line.saturating_sub(1);

        if self
            .scopes
            .iter()
            .enumerate()
            .any(|(index, scope)| index >= start && index <= end && *scope == Scope::Test)
        {
            Scope::Test
        } else {
            Scope::Prod
        }
    }

    fn scope_for_line_index(&self, line_index: usize) -> Scope {
        self.scopes.get(line_index).copied().unwrap_or(Scope::Prod)
    }
}

// [spec:tokei:req:fidelity.legacy-invariance]
// [spec:tokei:req:fidelity.path-test-scope]
// [spec:tokei:req:fidelity.ast-test-scope]
pub(crate) fn classify_report(
    language: LanguageType,
    path: &Path,
    source: &[u8],
    mode: FidelityMode,
    code_lines: &[CodeLineMetric],
) -> Option<FidelityTree> {
    if code_lines.is_empty() {
        return None;
    }

    let tree = parse_tree(language, source)?;
    let root = tree.root_node();
    let rust_scopes = (language == LanguageType::Rust)
        .then(|| rust_scope_map(path, source))
        .flatten();
    let default_scope = if path_is_test(language, path) {
        Scope::Test
    } else {
        Scope::Prod
    };
    let mut scopes = vec![default_scope; code_lines.len()];

    if let Some(scope_map) = &rust_scopes {
        for (index, line) in code_lines.iter().enumerate() {
            scopes[index] = scope_map.scope_for_line_index(line.line_index);
        }
    } else {
        mark_test_scopes(language, root, source, code_lines, &mut scopes);
    }

    let mut scope_counts = BTreeMap::new();
    let mut semantic_counts = BTreeMap::new();

    for (index, line) in code_lines.iter().enumerate() {
        let scope = scopes[index];
        *scope_counts.entry(scope).or_insert(0) += 1;

        if mode == FidelityMode::Semantic {
            let kind = classify_semantic_line(language, root, source, line);
            *semantic_counts.entry((scope, kind)).or_insert(0) += 1;
        }
    }

    FidelityTree::from_counts(path, mode, &scope_counts, &semantic_counts)
}

// [spec:tokei:req:fidelity.path-test-scope]
// [spec:tokei:req:fidelity.ast-test-scope]
pub(crate) fn rust_scope_map(path: &Path, source: &[u8]) -> Option<RustScopeMap> {
    let tree = parse_tree(LanguageType::Rust, source)?;
    let root = tree.root_node();
    let mut scopes = vec![
        if path_is_test(LanguageType::Rust, path) {
            Scope::Test
        } else {
            Scope::Prod
        };
        source_line_count(source).max(1)
    ];

    walk(root, &mut |node| {
        if node.is_named() && rust_is_test_node(node, source) {
            mark_line_scope_range(&mut scopes, node_row_range(node), Scope::Test);
        }
    });

    Some(RustScopeMap { scopes })
}

// [spec:tokei:req:fidelity.path-test-scope]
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
        LanguageType::Styx => {
            path.contains("/tests/")
                || path.contains("\\tests\\")
                || path.contains("/test/")
                || path.contains("\\test\\")
                || filename.ends_with("_test.styx")
                || filename.ends_with(".test.styx")
                || filename.ends_with(".spec.styx")
        }
        _ => false,
    }
}

// [spec:tokei:req:fidelity.ast-test-scope]
fn mark_test_scopes(
    language: LanguageType,
    root: Node<'_>,
    source: &[u8],
    code_lines: &[CodeLineMetric],
    scopes: &mut [Scope],
) {
    walk(root, &mut |node| {
        if !node.is_named() {
            return;
        }

        let is_test = match language {
            LanguageType::Rust => rust_is_test_node(node, source),
            LanguageType::JavaScript | LanguageType::TypeScript | LanguageType::Tsx => {
                js_like_is_test_node(node, source)
            }
            LanguageType::Python => python_is_test_node(node, source),
            _ => false,
        };

        if is_test {
            mark_scope_range(code_lines, scopes, node_row_range(node), Scope::Test);
        }
    });
}

// [spec:tokei:req:fidelity.ast-test-scope]
fn rust_is_test_node(node: Node<'_>, source: &[u8]) -> bool {
    match node.kind() {
        "function_item" | "mod_item" => node.utf8_text(source).ok().is_some_and(|text| {
            text.contains("#[test]")
                || text.contains("#[bench]")
                || text.contains("cfg(test)")
                || text.contains("tokio::test")
                || text.contains("rstest")
        }),
        _ => false,
    }
}

// [spec:tokei:req:fidelity.ast-test-scope]
fn js_like_is_test_node(node: Node<'_>, source: &[u8]) -> bool {
    if node.kind() != "call_expression" {
        return false;
    }

    node.child_by_field_name("function")
        .or_else(|| node.named_child(0))
        .and_then(|child| child.utf8_text(source).ok())
        .is_some_and(is_js_test_callee)
}

fn is_js_test_callee(name: &str) -> bool {
    const CALLEES: [&str; 4] = ["test", "it", "describe", "suite"];

    CALLEES.iter().any(|callee| {
        name == *callee
            || name.starts_with(&format!("{callee}."))
            || name.ends_with(&format!(".{callee}"))
    })
}

// [spec:tokei:req:fidelity.ast-test-scope]
fn python_is_test_node(node: Node<'_>, source: &[u8]) -> bool {
    match node.kind() {
        "function_definition" => node
            .child_by_field_name("name")
            .and_then(|child| child.utf8_text(source).ok())
            .is_some_and(|name| name.starts_with("test_")),
        "class_definition" => {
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
        _ => false,
    }
}

fn mark_scope_range(
    code_lines: &[CodeLineMetric],
    scopes: &mut [Scope],
    (start_row, end_row): (usize, usize),
    scope: Scope,
) {
    for (index, line) in code_lines.iter().enumerate() {
        if line.line_index >= start_row && line.line_index <= end_row {
            scopes[index] = scope;
        }
    }
}

fn mark_line_scope_range(scopes: &mut [Scope], (start_row, end_row): (usize, usize), scope: Scope) {
    for (index, line_scope) in scopes.iter_mut().enumerate() {
        if index >= start_row && index <= end_row {
            *line_scope = scope;
        }
    }
}

// [spec:tokei:sem:fidelity.semantic-classification]
fn classify_semantic_line(
    language: LanguageType,
    root: Node<'_>,
    source: &[u8],
    line: &CodeLineMetric,
) -> SemanticKind {
    let Some(mut node) =
        root.descendant_for_byte_range(line.first_code_byte, line.first_code_byte + 1)
    else {
        return SemanticKind::Misc;
    };

    while !node.is_named() {
        let Some(parent) = node.parent() else {
            return SemanticKind::Misc;
        };
        node = parent;
    }

    let mut current = Some(node);
    while let Some(node) = current {
        let kind = match language {
            LanguageType::Rust => rust_semantic_kind(node),
            LanguageType::JavaScript | LanguageType::TypeScript | LanguageType::Tsx => {
                js_like_semantic_kind(language, node, source)
            }
            LanguageType::Python => python_semantic_kind(node, source),
            LanguageType::Styx => styx_semantic_kind(node),
            _ => None,
        };

        if let Some(kind) = kind {
            return kind;
        }

        current = node.parent();
    }

    SemanticKind::Misc
}

// [spec:tokei:sem:fidelity.semantic-classification]
fn rust_semantic_kind(node: Node<'_>) -> Option<SemanticKind> {
    match node.kind() {
        "use_declaration" | "extern_crate_declaration" => Some(SemanticKind::Imports),
        "function_item" | "mod_item" | "struct_item" | "enum_item" | "union_item"
        | "trait_item" | "impl_item" | "type_item" | "const_item" | "static_item"
        | "macro_definition" => Some(SemanticKind::Declarations),
        "let_declaration"
        | "expression_statement"
        | "assignment_expression"
        | "call_expression"
        | "match_expression"
        | "if_expression"
        | "while_expression"
        | "loop_expression"
        | "for_expression"
        | "return_expression"
        | "block"
        | "closure_expression" => Some(SemanticKind::Executable),
        "attribute_item" | "inner_attribute_item" => Some(SemanticKind::Misc),
        _ => None,
    }
}

// [spec:tokei:sem:fidelity.semantic-classification]
fn js_like_semantic_kind(
    language: LanguageType,
    node: Node<'_>,
    source: &[u8],
) -> Option<SemanticKind> {
    match node.kind() {
        "import_statement" | "import_declaration" => Some(SemanticKind::Imports),
        "export_statement" => {
            let text = node.utf8_text(source).ok()?;
            if text.contains(" from ")
                || text.starts_with("export {")
                || text.starts_with("export *")
            {
                Some(SemanticKind::Imports)
            } else if text.starts_with("export function")
                || text.starts_with("export class")
                || text.starts_with("export enum")
                || text.starts_with("export interface")
                || text.starts_with("export type")
                || text.starts_with("export const")
                || text.starts_with("export let")
                || text.starts_with("export var")
            {
                Some(SemanticKind::Declarations)
            } else {
                None
            }
        }
        "function_declaration"
        | "generator_function_declaration"
        | "class_declaration"
        | "method_definition"
        | "interface_declaration"
        | "type_alias_declaration"
        | "enum_declaration"
        | "abstract_class_declaration" => Some(SemanticKind::Declarations),
        "lexical_declaration" | "variable_declaration" => {
            if js_like_is_module_scope(node, language) {
                Some(SemanticKind::Declarations)
            } else {
                Some(SemanticKind::Executable)
            }
        }
        "expression_statement"
        | "assignment_expression"
        | "call_expression"
        | "return_statement"
        | "if_statement"
        | "for_statement"
        | "while_statement"
        | "switch_statement"
        | "try_statement"
        | "statement_block"
        | "jsx_element"
        | "jsx_self_closing_element"
        | "jsx_expression" => Some(SemanticKind::Executable),
        "decorator" => Some(SemanticKind::Misc),
        _ => None,
    }
}

fn js_like_is_module_scope(node: Node<'_>, language: LanguageType) -> bool {
    let function_kinds = match language {
        LanguageType::JavaScript | LanguageType::Tsx => [
            "function_declaration",
            "function_expression",
            "generator_function_declaration",
            "generator_function",
            "arrow_function",
            "method_definition",
        ]
        .as_slice(),
        LanguageType::TypeScript => [
            "function_declaration",
            "function_expression",
            "generator_function_declaration",
            "generator_function",
            "arrow_function",
            "method_definition",
            "abstract_method_signature",
        ]
        .as_slice(),
        _ => &[],
    };

    let mut current = node.parent();
    while let Some(node) = current {
        if function_kinds.contains(&node.kind()) {
            return false;
        }

        if matches!(node.kind(), "program" | "statement_block" | "class_body") {
            return node.kind() == "program";
        }

        current = node.parent();
    }

    true
}

// [spec:tokei:sem:fidelity.semantic-classification]
fn python_semantic_kind(node: Node<'_>, source: &[u8]) -> Option<SemanticKind> {
    match node.kind() {
        "import_statement" | "import_from_statement" | "future_import_statement" => {
            Some(SemanticKind::Imports)
        }
        "function_definition" | "class_definition" => Some(SemanticKind::Declarations),
        "assignment" | "augmented_assignment" => {
            if python_is_module_scope(node) {
                Some(SemanticKind::Declarations)
            } else {
                Some(SemanticKind::Executable)
            }
        }
        "expression_statement"
        | "for_statement"
        | "while_statement"
        | "if_statement"
        | "with_statement"
        | "return_statement"
        | "call"
        | "block"
        | "pass_statement"
        | "assert_statement" => Some(SemanticKind::Executable),
        "decorator" => Some(SemanticKind::Misc),
        "decorated_definition" => node
            .named_child(0)
            .and_then(|child| python_semantic_kind(child, source)),
        _ => None,
    }
}

fn python_is_module_scope(node: Node<'_>) -> bool {
    let mut current = node.parent();
    while let Some(node) = current {
        match node.kind() {
            "module" => return true,
            "function_definition" | "class_definition" | "lambda" => return false,
            _ => current = node.parent(),
        }
    }

    true
}

// [spec:tokei:req:fidelity.styx-semantic]
fn styx_semantic_kind(node: Node<'_>) -> Option<SemanticKind> {
    match node.kind() {
        "entry" => {
            let is_root = node
                .parent()
                .is_some_and(|parent| parent.kind() == "document");
            let is_unit_key = node
                .child_by_field_name("key")
                .and_then(|key| key.child_by_field_name("payload"))
                .is_some_and(|payload| payload.kind() == "unit");
            if is_root && is_unit_key {
                Some(SemanticKind::Imports)
            } else {
                Some(SemanticKind::Declarations)
            }
        }
        "object" | "attribute" | "attributes" => Some(SemanticKind::Declarations),
        _ => None,
    }
}

// [spec:tokei:req:fidelity.ast-test-scope]
fn node_row_range(node: Node<'_>) -> (usize, usize) {
    let start = node.start_position().row;
    let end = node.end_position().row;
    let end = if node.end_position().column == 0 && end > start {
        end - 1
    } else {
        end
    };

    (start, end)
}

fn walk(node: Node<'_>, visit: &mut impl FnMut(Node<'_>)) {
    visit(node);

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk(child, visit);
    }
}

fn source_line_count(source: &[u8]) -> usize {
    if source.is_empty() {
        0
    } else {
        source.iter().filter(|byte| **byte == b'\n').count() + 1
    }
}
