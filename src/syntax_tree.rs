use std::path::Path;

use ntreesitter_runtime::{Language, Node, Parser, Tree};

use crate::LanguageType;

// [spec:tokei:def:syntax-tree]
const SUPPORTED_IDS: &[(LanguageType, &str)] = &[
    (LanguageType::JavaScript, "javascript"),
    (LanguageType::Python, "python"),
    (LanguageType::Rust, "rust"),
    (LanguageType::Styx, "styx"),
    (LanguageType::Tsx, "tsx"),
    (LanguageType::TypeScript, "typescript"),
];

// [spec:tokei:def:syntax-tree]
// [spec:tokei:req:syntax-tree.catalog-dispatch]
pub(crate) fn parse_tree(language: LanguageType, source: &[u8]) -> Option<Tree> {
    let canonical_id = SUPPORTED_IDS
        .iter()
        .find_map(|(candidate, id)| (*candidate == language).then_some(*id))?;
    let descriptor = ntreesitter_catalog::DESCRIPTORS
        .iter()
        .find(|descriptor| descriptor.canonical_id == canonical_id)?;
    let runtime_language: Language = descriptor.language.into();
    let mut parser = Parser::new();
    parser.set_language(&runtime_language).ok()?;
    parser.parse(source, None)
}

pub(crate) fn walk(node: Node<'_>, visit: &mut impl FnMut(Node<'_>)) {
    visit(node);

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk(child, visit);
    }
}

pub(crate) fn is_js_callee(name: &str, callees: &[&str]) -> bool {
    callees.iter().any(|callee| {
        name == *callee
            || name
                .strip_prefix(callee)
                .is_some_and(|rest| rest.starts_with('.'))
            || name
                .strip_suffix(callee)
                .is_some_and(|rest| rest.ends_with('.'))
    })
}

pub(crate) fn rust_item_has_attr(node: Node<'_>, source: &[u8], markers: &[&str]) -> bool {
    let matches_marker = |attr: Node<'_>| {
        attr.utf8_text(source)
            .ok()
            .is_some_and(|text| markers.iter().any(|marker| text.contains(marker)))
    };

    if let Some(attrs) = node.child_by_field_name("attributes") {
        let mut cursor = attrs.walk();
        for child in attrs.named_children(&mut cursor) {
            if child.kind() == "attribute_item" && matches_marker(child) {
                return true;
            }
        }
    }

    let mut prev = node.prev_sibling();
    while let Some(sibling) = prev {
        match sibling.kind() {
            "attribute_item" if matches_marker(sibling) => return true,
            "attribute_item" | "line_comment" | "block_comment" => {}
            _ => break,
        }
        prev = sibling.prev_sibling();
    }

    if node.kind() == "mod_item" {
        if let Some(body) = node.child_by_field_name("body") {
            let mut cursor = body.walk();
            for child in body.named_children(&mut cursor) {
                if child.kind() == "inner_attribute_item" && matches_marker(child) {
                    return true;
                }
            }
        }
    }

    false
}

pub(crate) fn rust_item_start_row(node: Node<'_>) -> usize {
    let mut start_row = node.start_position().row;
    let mut prev = node.prev_sibling();
    while let Some(sibling) = prev {
        match sibling.kind() {
            "attribute_item" => {
                start_row = sibling.start_position().row;
            }
            "line_comment" | "block_comment" => {}
            _ => break,
        }
        prev = sibling.prev_sibling();
    }
    start_row
}

// [spec:tokei:req:fidelity.path-test-scope]
pub(crate) fn path_is_test_for_lang(language: LanguageType, path: &Path) -> bool {
    let normalized = path
        .to_string_lossy()
        .to_ascii_lowercase()
        .replace('\\', "/");
    let filename = normalized.rsplit('/').next().unwrap_or("");
    let has_dir = |dirs: &[&str]| dirs.iter().any(|dir| normalized.contains(dir));

    match language {
        LanguageType::Rust => has_dir(&["/tests/"]) || filename.ends_with("_test.rs"),
        LanguageType::JavaScript | LanguageType::TypeScript | LanguageType::Tsx => {
            const JS_TEST_SUFFIXES: &[&str] = &[
                ".test.js",
                ".test.jsx",
                ".test.ts",
                ".test.tsx",
                ".spec.js",
                ".spec.jsx",
                ".spec.ts",
                ".spec.tsx",
            ];
            has_dir(&["/__tests__/", "/tests/", "/test/"])
                || JS_TEST_SUFFIXES.iter().any(|s| filename.ends_with(s))
        }
        LanguageType::Python => {
            has_dir(&["/tests/"]) || filename.starts_with("test_") || filename.ends_with("_test.py")
        }
        LanguageType::Styx => {
            const STYX_TEST_SUFFIXES: &[&str] = &["_test.styx", ".test.styx", ".spec.styx"];
            has_dir(&["/tests/", "/test/"])
                || STYX_TEST_SUFFIXES.iter().any(|s| filename.ends_with(s))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // [spec:tokei:def:syntax-tree/test]
    // [spec:tokei:req:syntax-tree.catalog-dispatch/test]
    fn selected_provider_profile_is_complete() {
        let selected = ntreesitter_catalog::DESCRIPTORS
            .iter()
            .map(|descriptor| descriptor.canonical_id)
            .collect::<Vec<_>>();
        let expected = SUPPORTED_IDS
            .iter()
            .map(|(_, canonical_id)| *canonical_id)
            .collect::<Vec<_>>();
        assert_eq!(selected, expected);
    }

    #[test]
    // [spec:tokei:def:syntax-tree/test]
    // [spec:tokei:req:syntax-tree.catalog-dispatch/test]
    fn selected_providers_parse_their_source_languages() {
        for (language, source) in [
            (LanguageType::JavaScript, b"function f() {}".as_slice()),
            (LanguageType::Python, b"def f():\n    pass\n".as_slice()),
            (LanguageType::Rust, b"fn f() {}".as_slice()),
            (LanguageType::Styx, b"name \"styx\"\nport 8080\n".as_slice()),
            (
                LanguageType::Tsx,
                b"const view = <main>ok</main>;".as_slice(),
            ),
            (
                LanguageType::TypeScript,
                b"interface Value { n: number }".as_slice(),
            ),
        ] {
            let tree = parse_tree(language, source).expect("selected provider must parse");
            assert!(!tree.root_node().has_error());
        }
    }

    #[test]
    // [spec:tokei:req:syntax-tree.catalog-dispatch/test]
    fn parse_tree_returns_none_for_unsupported() {
        assert!(parse_tree(LanguageType::C, b"int main() { return 0; }").is_none());
        assert!(parse_tree(LanguageType::Json, b"{\"ok\": true}").is_none());
    }
}
