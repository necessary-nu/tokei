# Syntax Tree Parsing

This specification defines Tokei's internal AST parsing facade over the `ntreesitter` grammar catalog and runtime (`src/syntax_tree.rs`). Higher-level analyses—fidelity classification, entity extraction, and Rust complexity analysis—build on this shared entry point.

## Grammar Catalog & Parser Dispatch

> [spec:tokei:def:syntax-tree]
> The syntax-tree subsystem is the internal AST parsing facade (`parse_tree`) that bridges `LanguageType` values to `ntreesitter_catalog::DESCRIPTORS` and `ntreesitter_runtime::Parser`, producing an `ntreesitter_runtime::Tree` from raw UTF-8 source bytes for the supported AST languages: `JavaScript`, `Python`, `Rust`, `Styx`, `Tsx`, and `TypeScript`.

> [spec:tokei:req:syntax-tree.catalog-dispatch]
> `parse_tree(language, source)` MUST map supported `LanguageType` variants to their canonical `ntreesitter_catalog` identifiers (`JavaScript` → `"javascript"`, `Python` → `"python"`, `Rust` → `"rust"`, `Styx` → `"styx"`, `Tsx` → `"tsx"`, `TypeScript` → `"typescript"`), look up the matching descriptor in `ntreesitter_catalog::DESCRIPTORS` by `canonical_id`, configure an `ntreesitter_runtime::Parser` with that runtime language, and parse `source` with no previous tree (`None`). For any `LanguageType` outside the supported table, or if descriptor lookup, parser language configuration, or parsing fails, `parse_tree` MUST return `None`.
