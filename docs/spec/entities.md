# AST Entity Extraction

This specification defines Tokei's AST-based entity counting data model, per-language extraction rules, and report aggregation (`src/entities.rs`).

## Entity Data Model

> [spec:tokei:def:entities]
> AST entity analysis represents extracted declarations through `EntityCounts` (cross-language normalized counters `functions`, `types`, `modules`, `tests`), `EntityReport` (combining `normalized: EntityCounts` with language-specific `detailed: BTreeMap<String, usize>`, omitted from serialization when empty), and `EntityOutput` (`BTreeMap<LanguageType, EntityReport>`). `EntityReport::merge` additively combines both `normalized` counters and per-key `detailed` entries from another report, and `EntityReport::is_empty` returns true when `normalized` equals `EntityCounts::default()` and `detailed` is empty.

## Per-Language Entity Extraction

> [spec:tokei:req:entities.rust+1]
> When walking named AST nodes for `LanguageType::Rust`, `collect_rust_entities` MUST record detailed and normalized counts as follows:
> - `function_item`: increment detailed `"functions"` and `normalized.functions`; additionally increment detailed `"tests"` and `normalized.tests` when the file path matches Rust test-path conventions (`/tests/`, `\tests\`, or filename ending in `_test.rs`) or an attached `attribute_item` contains `#[test]`, `#[bench]`, or `tokio::test` (without matching doc comments or function body text).
> - `mod_item`: increment detailed `"modules"` and `normalized.modules`; additionally increment detailed `"test_modules"` when the file path matches Rust test-path conventions, the module's `name` is `"tests"`, or an attached `attribute_item` / `inner_attribute_item` contains `cfg(test)`.
> - `struct_item` (`"structs"`), `enum_item` (`"enums"`), `union_item` (`"unions"`), `trait_item` (`"traits"`), and `type_item` (`"type_aliases"`): increment their respective detailed keys and `normalized.types`.
> - `impl_item` (`"impls"`), `const_item` (`"consts"`), and `static_item` (`"statics"`): increment only their detailed keys without modifying `normalized`.

> [spec:tokei:req:entities.js-ts]
> When walking named AST nodes for `LanguageType::JavaScript`, `LanguageType::TypeScript`, or `LanguageType::Tsx`, `collect_js_like_entities` MUST record detailed and normalized counts as follows:
> - `function_declaration` and `generator_function_declaration`: increment detailed `"functions"` and `normalized.functions`.
> - `method_definition`: increment detailed `"methods"` and `normalized.functions`.
> - `class_declaration` and `abstract_class_declaration` (`"classes"`), `interface_declaration` (`"interfaces"`), `enum_declaration` (`"enums"`), and `type_alias_declaration` (`"type_aliases"`): increment their respective detailed keys and `normalized.types`.
> - `call_expression`: inspect the `function` field (or first named child); callees matching `"test"` or `"it"` (exact, `<callee>.` prefix, or `.<callee>` suffix) MUST increment detailed `"tests"` and `normalized.tests`, whereas callees matching `"describe"` or `"suite"` MUST increment detailed `"test_suites"` only.

> [spec:tokei:req:entities.python]
> When walking named AST nodes for `LanguageType::Python`, `collect_python_entities` MUST record detailed and normalized counts as follows:
> - `function_definition`: increment detailed `"functions"` and `normalized.functions`; additionally increment detailed `"tests"` and `normalized.tests` when the `name` field starts with `"test_"`.
> - `class_definition`: increment detailed `"classes"` and `normalized.types`; additionally increment detailed `"test_classes"` when the `name` field starts with `"Test"` or the first line of the node's UTF-8 text contains `"TestCase"`.

## Empty/Unsupported Handling & Aggregation

> [spec:tokei:sem:entities.aggregation]
> `analyze_entities` parses the source via `parse_tree`, traverses all named AST nodes for Rust, JavaScript/TypeScript/TSX, and Python, and returns `None` when parsing fails, when the language has no entity extractor (including `Styx` and non-AST languages), or when no entities are collected (`report.is_empty()`). `aggregate_report_entities` clones `report.entities`, and `aggregate_language_entities` merges every `Some(EntityReport)` across `language.reports`, returning `None` when no report contains entity counts.
