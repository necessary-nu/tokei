use ntreesitter_runtime::{Language, Parser, Tree};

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
}
