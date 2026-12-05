# Rust Extended Checks (Complexity & Duplication)

This specification defines Tokei's Rust-only extended analyses (`src/rust_checks/mod.rs`, `src/rust_checks/complexity.rs`, `src/rust_checks/duplication.rs`): per-function cyclomatic complexity and cross-file exact/near code duplication detection.

## Module Overview

> [spec:tokei:def:rust-checks]
> The `rust_checks` subsystem (`src/rust_checks/mod.rs`) provides Rust-only extended static analyses re-exported from two submodules: per-function cyclomatic complexity (`complexity`) and cross-file AST-normalized exact and near code duplication (`duplication`).

## Rust Cyclomatic Complexity

> [spec:tokei:def:rust-checks.complexity-model]
> Rust complexity reporting models individual functions with `FunctionComplexity` (`name`, `path`, `scope: Scope`, 1-based `start_line` and `end_line`, `cyclomatic: u64`), per-scope rollups with `ComplexitySummary` (`functions: usize`, `total_cyclomatic: u64`, `average_cyclomatic: f64`, `max_cyclomatic: u64`), and file or aggregate results with `RustComplexityReport` (`summary: BTreeMap<Scope, ComplexitySummary>` and `functions: Vec<FunctionComplexity>`, where `is_empty()` checks `functions.is_empty()`).

> [spec:tokei:req:rust-checks.complexity-scoring]
> `analyze_rust_complexity(path, source)` MUST obtain a `RustScopeMap` via `rust_scope_map(path, source)` and a syntax tree via `parse_tree(LanguageType::Rust, source)`, returning `None` if either fails or if no named `function_item` nodes are found. For each encountered `function_item` with a UTF-8 `name` field (returning immediately without recursing into nested `function_item` declarations), cyclomatic complexity MUST start at `1` and add `1` for every descendant AST node whose kind is `if_expression`, `for_expression`, `while_expression`, `loop_expression`, `match_arm`, `&&`, or `||`. Each function's `start_line` and `end_line` MUST be 1-based (`row + 1`), and its `scope` MUST be resolved with `RustScopeMap::scope_for_span(start_line, end_line)`.

> [spec:tokei:req:rust-checks.complexity-aggregation]
> For each `Scope` bucket, `ComplexitySummary::record` and `ComplexitySummary::merge` MUST maintain `functions` (count), `total_cyclomatic` (sum), `max_cyclomatic` (maximum), and `average_cyclomatic` (`total_cyclomatic as f64 / functions as f64`), ignoring merged summaries whose `functions == 0`. `RustComplexityReport` MUST sort `functions` by `cyclomatic` descending, then `path`, `start_line`, and `name` ascending. `aggregate_report_complexity` (and `aggregate_language_complexity`) MUST merge all `Some(complexity)` entries across the input reports and return `None` when none exist.

## Rust Code Duplication

> [spec:tokei:def:rust-checks.duplication-model]
> Rust duplication analysis is configured by `DuplicationConfig` (`similarity_threshold` defaulting to `0.8`, `min_nodes` defaulting to `10`, `min_lines` defaulting to `0`) and reported through `DuplicateScope` (`Prod`, `Test`, `Mixed`), `DuplicateKind` (`Exact`, `Near`), `DuplicateMember` (`name`, `path`, `scope: Scope`, 1-based `start_line` and `end_line`), `DuplicateGroup` (`kind`, `scope`, `duplicated_lines`, optional `similarity: Option<f64>`, `members`), `DuplicationSummary` (`groups`, `exact_groups`, `near_groups`, `duplicated_lines`, `affected_files`), and `DuplicationReport` (`summary: BTreeMap<DuplicateScope, DuplicationSummary>`, `groups`, `warnings`, where `is_empty()` checks `groups.is_empty()`).

> [spec:tokei:req:rust-checks.duplication-grouping]
> `analyze_rust_duplication(language, config)` MUST extract AST code units from each readable Rust file in `language.reports` via `dupes_rust::parser::parse_source(path, &source, config.min_nodes, config.min_lines)`, compute exact clone groups via `dupes_core::grouper::group_exact_duplicates`, and compute near-duplicate groups via `dupes_core::grouper::find_near_duplicates` with `config.similarity_threshold` excluding the fingerprints of already-matched exact groups. Each `DuplicateGroup` MUST compute `duplicated_lines` as the sum of `end_line.saturating_sub(start_line) + 1` over its members, set `similarity` to `Some(group.similarity)` only when `kind == DuplicateKind::Near` (`None` for `Exact`), sort `members` by `(path, start_line, name)` ascending, and sort `groups` by `kind` ascending (`Exact` before `Near`), `duplicated_lines` descending, `similarity` descending, and `members.len()` ascending.

> [spec:tokei:sem:rust-checks.duplication-scoping]
> For each readable file in `language.reports`, `analyze_rust_duplication` builds a `RustScopeMap` and resolves every `DuplicateMember`'s `scope` via `scope_for_span(line_start, line_end)` (defaulting to `Scope::Prod` when no scope map is recorded). A `DuplicateGroup` receives `DuplicateScope::Prod` when all members are `Scope::Prod`, `DuplicateScope::Test` when all members are `Scope::Test`, and `DuplicateScope::Mixed` otherwise; `DuplicationSummary` tracks group counts, exact/near counts, total `duplicated_lines`, and distinct `affected_files` per `DuplicateScope`. When reading a file fails or `parse_source` returns an error, a non-fatal message is appended to `DuplicationReport::warnings` and analysis continues with the remaining files.
