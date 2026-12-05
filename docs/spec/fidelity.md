# AST-Aware Fidelity Analysis

This specification defines Tokei's AST-aware fidelity reporting model, path-tree aggregation and truncation, test-scope detection, semantic line classification, and invariance with respect to legacy line counts (`src/fidelity/mod.rs`, `src/fidelity/ntreesitter.rs`).

## Fidelity Data Model

> [spec:tokei:def:fidelity]
> AST-aware fidelity reporting models per-code-line classification through `FidelityMode` (`Tests` and `Semantic`, serialized in `snake_case` and parsed case-insensitively from `"tests"` and `"semantic"`), `FidelityDepth` (`Levels(usize)` defaulting to `Levels(0)`, or `File` parsed case-insensitively from `"file"`), `Scope` (`Prod`, `Test`), `SemanticKind` (`Imports`, `Declarations`, `Executable`, `Misc`), and the internal scanner metric `CodeLineMetric` (`line_index`, `first_code_byte`). Aggregated counts are stored in `FidelityTree` (`mode` and `scopes: BTreeMap<Scope, ScopeTree>`), where each `ScopeTree` holds `code`, semantic buckets `kinds: BTreeMap<SemanticKind, PathTree>` (populated in `Semantic` mode), and `path: Option<PathTree>` (populated in `Tests` mode), and each `PathTree` holds `code` and recursive `children: BTreeMap<String, PathTree>`.

## Path Truncation & Aggregation

> [spec:tokei:req:fidelity.path-truncation]
> `PathTree::add_path` MUST increment `code` on the root node and on every `Component::Normal` path segment node along the file path. `FidelityTree::truncate_paths(depth)` MUST return a cloned tree whose path nodes are pruned according to `depth`: under `FidelityMode::Tests` it MUST truncate each scope's `path` tree, and under `FidelityMode::Semantic` it MUST truncate every `PathTree` in each scope's `kinds` map. `FidelityDepth::Levels(0)` MUST clear all child nodes while preserving the node's `code` count; `FidelityDepth::Levels(n)` for `n > 0` MUST recursively retain `n` child path levels; and `FidelityDepth::File` MUST retain the full path hierarchy down to individual files.

> [spec:tokei:req:fidelity.aggregation]
> `FidelityTree::merge` MUST additively merge `scopes`, `kinds`, and `path` subtrees when both trees have the same `FidelityMode`, and MUST leave the target unchanged when their modes differ. `aggregate_report_fidelity` (and `aggregate_language_fidelity`) MUST consider only reports whose `fidelity` is `Some`, MUST return `None` when no report carries a fidelity tree or when any two reports have differing `FidelityMode` values, and otherwise MUST return the merged `FidelityTree`.

## Test Scope Classification

> [spec:tokei:req:fidelity.path-test-scope]
> Before applying AST node scope markers, `classify_report` and `rust_scope_map` MUST set the default scope for every line to `Scope::Test` when the lowercased file path matches language-specific test conventions (`path_is_test`), and to `Scope::Prod` otherwise:
> - `Rust`: path contains `/tests/` or `\tests\`, or filename ends with `_test.rs`.
> - `JavaScript`, `TypeScript`, and `Tsx`: path contains `/__tests__/`, `\__tests__\`, `/tests/`, `\tests\`, `/test/`, or `\test\`, or filename ends with `.test.js`, `.test.jsx`, `.test.ts`, `.test.tsx`, `.spec.js`, `.spec.jsx`, `.spec.ts`, or `.spec.tsx`.
> - `Python`: path contains `/tests/` or `\tests\`, or filename starts with `test_` or ends with `_test.py`.
> - `Styx`: path contains `/tests/`, `\tests\`, `/test/`, or `\test\`, or filename ends with `_test.styx`, `.test.styx`, or `.spec.styx`.
> - All other `LanguageType` variants MUST default to `Scope::Prod`.

> [spec:tokei:req:fidelity.ast-test-scope+1]
> When walking named AST nodes, lines within the inclusive row span of a recognized test node—decrementing the end row by one when `end_position().column == 0` and `end > start`—MUST be marked `Scope::Test`:
> - `Rust`: `function_item` or `mod_item` nodes whose attached `attribute_item` (or `mod_item` body `inner_attribute_item`) nodes contain `#[test]`, `#[bench]`, `cfg(test)`, `tokio::test`, or `rstest`, without matching text inside doc comments or function/module bodies. `rust_scope_map` MUST build a per-line `RustScopeMap` sized to `source_line_count(source).max(1)` lines whose `scope_for_span(start_line, end_line)` (1-based inclusive) returns `Scope::Test` if any line in the span is `Scope::Test` and `Scope::Prod` otherwise; `classify_report` MUST obtain Rust line scopes from `rust_scope_map` (reusing its parsed tree).
> - `JavaScript`, `TypeScript`, and `Tsx`: `call_expression` nodes whose `function` field (or first named child) matches `"test"`, `"it"`, `"describe"`, or `"suite"` exactly, with a `<callee>.` prefix, or with a `.<callee>` suffix.
> - `Python`: `function_definition` nodes whose `name` field starts with `"test_"`, or `class_definition` nodes whose `name` field starts with `"Test"` or whose first source line contains `"TestCase"`.

## Semantic Line Classification

> [spec:tokei:sem:fidelity.semantic-classification]
> When `FidelityMode::Semantic` is active, `classify_semantic_line` locates the deepest AST node spanning `[first_code_byte, first_code_byte + 1)`, ascends to the nearest named node, and walks upward through ancestors until a language classifier produces a `SemanticKind`, falling back to `SemanticKind::Misc` when no ancestor matches:
> - `Rust` (`rust_semantic_kind`): `use_declaration` and `extern_crate_declaration` yield `Imports`; item declarations (`function_item`, `mod_item`, `struct_item`, `enum_item`, `union_item`, `trait_item`, `impl_item`, `type_item`, `const_item`, `static_item`, `macro_definition`) yield `Declarations`; statements, expressions, blocks, and closures (`let_declaration`, `expression_statement`, `assignment_expression`, `call_expression`, `match_expression`, `if_expression`, `while_expression`, `loop_expression`, `for_expression`, `return_expression`, `block`, `closure_expression`) yield `Executable`; `attribute_item` and `inner_attribute_item` yield `Misc`.
> - `JavaScript`, `TypeScript`, and `Tsx` (`js_like_semantic_kind`): `import_statement`, `import_declaration`, and re-export `export_statement` nodes (containing `" from "` or starting with `"export {"` or `"export *"`) yield `Imports`; exported declarations (`export function/class/enum/interface/type/const/let/var`) and declaration nodes (`function_declaration`, `generator_function_declaration`, `class_declaration`, `method_definition`, `interface_declaration`, `type_alias_declaration`, `enum_declaration`, `abstract_class_declaration`) yield `Declarations`; `lexical_declaration` and `variable_declaration` yield `Declarations` at module scope (`program` ancestor encountered before any function node, `statement_block`, or `class_body`) and `Executable` otherwise; statements, `statement_block`, and JSX nodes (`jsx_element`, `jsx_self_closing_element`, `jsx_expression`) yield `Executable`; `decorator` yields `Misc`.
> - `Python` (`python_semantic_kind`): `import_statement`, `import_from_statement`, and `future_import_statement` yield `Imports`; `function_definition` and `class_definition` yield `Declarations`; `assignment` and `augmented_assignment` yield `Declarations` at `module` scope and `Executable` inside `function_definition`, `class_definition`, or `lambda`; statement, control-flow, `call`, and `block` nodes yield `Executable`; `decorator` yields `Misc`; `decorated_definition` delegates to its first named child.

> [spec:tokei:req:fidelity.styx-semantic]
> For `LanguageType::Styx`, `styx_semantic_kind` MUST classify an `entry` node whose parent has kind `"document"` and whose `key` child has a `payload` child of kind `"unit"` (root `@` schema import) as `SemanticKind::Imports`, and MUST classify all other `entry` nodes as well as `object`, `attribute`, and `attributes` nodes as `SemanticKind::Declarations`.

## Legacy Line-Count Invariance

> [spec:tokei:req:fidelity.legacy-invariance]
> Enabling fidelity analysis MUST NOT change the legacy `CodeStats` counts (`blanks`, `comments`, `code`) reported for any file or language. `classify_report` MUST classify only the `CodeLineMetric` lines collected by the line counter, MUST return `None` when `code_lines` is empty or `parse_tree` returns `None`, and MUST build the resulting `FidelityTree` via `FidelityTree::from_counts` omitting zero-count entries so that `FidelityTree::code()` equals the number of classified code lines (or returning `None` if empty).
