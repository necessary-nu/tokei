# File Classification and Structured Machine Output

This specification covers file categorization into production code, test, and documentation buckets (`src/classify.rs`) and the structured machine-readable output schema (`src/output.rs`).

## Machine Output Model

> [spec:tokei:def:output]
> `MachineOutput` is the top-level structured schema produced for a tokei analysis run. It embeds a flattened `LanguageMap` (`BTreeMap<LanguageType, Language>`) keyed by language name alongside a `Total` rollup (`Language` computed via `Languages::total`), a `Categories` section (`CategoriesOutput`), and optional `Fidelity` (`FidelityOutput`), `Complexity` (`ComplexityOutput`), `Entities` (`EntitiesOutput`), and `Duplication` (`DuplicationOutput`) analysis sections.

## File Category Model

> [spec:tokei:def:output.categories]
> `FileCategory` classifies each source file into one of three coarse buckets: `Code` (production source), `Test` (test source), or `Doc` (documentation). `CategoryBreakdown` aggregates line counts across those three buckets (`code`, `tests`, `docs`) and supports additive combination through `CategoryBreakdown::merge`.

## Path and Documentation-Language Classification

> [spec:tokei:req:output.classify-precedence]
> `classify(path, lang)` MUST resolve a file's `FileCategory` in strict precedence order: `Test`, then `Doc`, then `Code`.
>
> - A file MUST be classified as `FileCategory::Test` if any normal path component (matched ASCII case-insensitively) equals `tests`, `test`, `__tests__`, `spec`, or `specs`, OR if its file stem (matched ASCII case-insensitively) ends with `_test`, `_tests`, `.test`, or `.spec`, or starts with `test_`.
> - Otherwise, a file MUST be classified as `FileCategory::Doc` if `is_doc_language(lang)` is true (`Markdown`, `Mdx`, `Djot`, `Text`, `AsciiDoc`, `ReStructuredText`, `Tex`, or `Org`) OR if any normal path component (matched ASCII case-insensitively) equals `docs`, `doc`, or `documentation`.
> - Otherwise, the file MUST be classified as `FileCategory::Code`.

## Report Categorization and Rust Inline Tests

> [spec:tokei:sem:output.inline-test-ratio+1]
> When `categorize_report(path, lang, code, comments)` attributes a report's lines into a `CategoryBreakdown`:
>
> - For a `FileCategory::Test` file, `code + comments` is added to `tests`.
> - For a `FileCategory::Doc` file, `code + comments` is added to `docs`.
> - For a `FileCategory::Code` file, `code` is attributed to `code` and `comments` to `docs`, unless `lang` is `LanguageType::Rust` and `inline_test_ratio` computes a positive ratio.
> - For `LanguageType::Rust` files classified as `FileCategory::Code`, `inline_test_ratio` parses the file with tree-sitter and marks every line spanned by an AST `mod_item` carrying `#[cfg(test)]` / `#![cfg(test)]` or a `function_item` carrying a test attribute (`#[test]`, `#[tokio::test]`, `#[async_std::test]`, `#[rstest]`), ignoring occurrences inside comments or strings; the ratio is `marked_test_lines / total_lines` (yielding `0.0` for unreadable, empty, or unparseable files and files without inline test items). When the ratio is positive, `test_code = round(code * ratio)` and `test_comments = round(comments * ratio)` are shifted into `tests` (`tests = test_code + test_comments`), leaving `code - test_code` in `code` and `comments - test_comments` in `docs`.

## Analysis and Category Sections

> [spec:tokei:req:output.analysis-sections]
> `MachineOutput::from_languages(languages, fidelity_depth, duplication)` MUST assemble the category and optional analysis sections as follows:
>
> - `Categories` (`CategoriesOutput`) MUST always be populated by summarizing every `report.stats` in each language, passing `(report.name, language_type, summary.code, summary.comments)` to `categorize_report`, merging per-language `CategoryBreakdown` entries into flattened language keys, and accumulating their sum in `Total`.
> - Optional sections (`Fidelity`, `Complexity`, `Entities`, `Duplication`) MUST be omitted during serialization whenever their value is `None`.
> - `Fidelity` (`FidelityOutput`) MUST be `Some` only when `fidelity_depth` is `Some(depth)` and at least one language yields a `FidelityTree` from `aggregate_language_fidelity`; each per-language tree and the merged `Total` tree MUST be truncated via `truncate_paths(depth)`.
> - `Complexity` (`ComplexityOutput`) MUST be `Some` only when at least one language yields a `RustComplexityReport` from `aggregate_language_complexity`, storing flattened per-language entries without a `Total` field.
> - `Entities` (`EntitiesOutput`) MUST be `Some` only when at least one language yields an `EntityReport` from `aggregate_language_entities`, storing flattened per-language entries and merging them into `Total`.
> - `Duplication` (`DuplicationOutput`) MUST be `Some` when a `DuplicationReport` is provided, nested under the `"Rust"` key.
