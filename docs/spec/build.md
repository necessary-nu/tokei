# Build-Time Code Generation

This specification covers the Cargo build script (`build.rs`) that generates the static language registry (`language_type.rs`) and the fixture-driven accuracy test suite (`tests.rs`) into `$OUT_DIR`.

## Language Table and Accuracy Test Codegen

> [spec:tokei:def:build.codegen]
> The build-time code generation pipeline in `build.rs` reads `OUT_DIR` and produces two generated Rust modules included at compile time:
>
> 1. `$OUT_DIR/language_type.rs`, rendered by Tera from `src/language/language_type.tera.rs` using `languages.json` parsed as JSON5 as the template context. This module defines the `LanguageType` enum, its static syntax/metadata accessors, and its path/extension/name/MIME/shebang lookup methods.
> 2. `$OUT_DIR/tests.rs`, synthesized by walking fixture files under `./tests/data` and `./tests/embedding` and included by `tests/accuracy.rs`.

> [spec:tokei:req:build.codegen.delimiter-sorting-and-tests+1]
> Before rendering `src/language/language_type.tera.rs`, `generate_languages` MUST sort each language object's `quotes`, `verbatim_quotes`, and `multi_line_comments` delimiter-pair arrays in descending order of the maximum byte length of the strings in each pair (`compare_json_str_len`), ensuring longer opening delimiters (such as triple quotes or prefixed verbatim quotes) are tested before shorter prefixes during scanning.
>
> When generating `$OUT_DIR/tests.rs`, `generate_tests_batch` MUST emit top-level `#[test]` functions for files under `./tests/data` and `#[cfg(test)] mod embedding` tests for files under `./tests/embedding`, naming each test from the fixture's lowercased file stem, MUST skip any fixture whose lowercased file stem is `"jupyter"`, and MUST embed a `const _: &str = include_str!(...)` referencing the canonicalized fixture path so Cargo invalidates the build when a fixture changes. Each generated test MUST run `Languages::get_statistics` with `Config::default()`, assert that exactly one language is detected, and verify that both the summarised `Language` and its single summarised `Report::stats` match the fixture's `N lines`, `N code`, `N comments`, and `N blanks` annotations.
