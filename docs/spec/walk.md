# Filesystem Traversal, Configuration, and Analysis Dispatch

This specification covers parallel directory walking, ignore-file handling, configuration file loading and precedence, language filtering and per-file callbacks, sort keys, and extended analysis dispatch.

## Traversal and Configuration Overview

> [spec:tokei:def:walk]
> The traversal and scan-configuration subsystem (`utils::fs::get_all_files`, `get_all_files_with_analysis`, `Config`, `Sort`, and `AnalysisOptions`) walks one or more root paths in parallel, applies ignore rules and language filters, parses discovered files concurrently, and aggregates per-file `Report`s into a `BTreeMap<LanguageType, Language>`.

## Directory Walking and Ignore Semantics

> [spec:tokei:req:walk.traversal-and-ignore]
> `get_all_files_inner` MUST construct a parallel `ignore::WalkBuilder` over all provided `paths`, applying any non-empty `ignored_directories` slice as negated gitignore-style overrides (`!<pattern>`). Only directory entries whose `file_type()` reports a regular file (`is_file()`) MUST be forwarded for language detection and parsing; walk errors MUST be logged and skipped (`WalkState::Continue`) rather than aborting traversal.
>
> Ignore and visibility options in `Config` MUST compose as follows (defaulting to honoring ignore files and skipping hidden entries):
> - `hidden`: hidden files and directories MUST be skipped unless `config.hidden == Some(true)`.
> - `no_ignore`: when `Some(true)`, MUST disable all ignore files (dot ignores, VCS ignores, and parent-directory ignores).
> - `no_ignore_dot`: when `Some(true)` (or `no_ignore == Some(true)`), MUST disable `.ignore` files and MUST omit registering `.tokeignore` as a custom ignore filename.
> - `no_ignore_vcs`: when `Some(true)` (or `no_ignore == Some(true)`), MUST disable `.gitignore`, global git ignore, and `.git/info/exclude`.
> - `no_ignore_parent`: when `Some(true)` (or `no_ignore == Some(true)`), MUST disable reading ignore files from parent directories.

## Configuration File Precedence

> [spec:tokei:req:walk.config-precedence]
> `Config::from_config_files` MUST load TOML configuration from up to three directories: the platform configuration directory (`etcetera::choose_base_strategy().config_dir()`), the home directory (`etcetera::home_dir()`), and the current working directory (`env::current_dir()`). Within each directory, `Config::get_config` MUST prefer `tokei.toml` over `.tokeirc` (attempting `.tokeirc` only when `tokei.toml` cannot be read, and defaulting to `Config::default()` if neither file is readable or TOML deserialization fails). Across the three directories, every `Option` field in `Config` MUST merge independently with precedence `current_dir` > `home_dir` > `conf_dir`.

## Filtering, Callbacks, Sorting, and Analysis Options

> [spec:tokei:req:walk.filter-and-callback]
> File entries emitted by the parallel walker into the channel MUST undergo parallel language detection via `LanguageType::from_path(entry.path(), config)`, silently skipping files with no detected language. When `config.types` is `Some(types)`, only files whose detected `LanguageType` appears in `types` MUST be parsed and added to the language map. For every successfully parsed file, if `config.for_each_fn` is `Some(f)`, the scanner MUST invoke `f(language, stats.clone())` before inserting the report via `Language::add_report(stats)`.

> [spec:tokei:def:walk.sort-and-analysis-options]
> `Sort` enumerates the five supported ordering keys (`Blanks`, `Comments`, `Code`, `Files`, `Lines`) and parses case-insensitively (`FromStr` and Serde `Deserialize`) from `"blanks"`, `"comments"`, `"code"`, `"files"`, and `"lines"`, returning an error for any other value.
>
> `AnalysisOptions` specifies opt-in extended analyses (`fidelity: Option<FidelityMode>`, `complexity: bool`, `entities: bool`), with `AnalysisOptions::is_enabled()` returning `true` when any option is active. When `AnalysisOptions` is supplied via `get_all_files_with_analysis`, each file is parsed with `LanguageType::parse_with_analysis` (computing fidelity when `fidelity.is_some()`, Rust cyclomatic complexity only when `complexity && self == LanguageType::Rust`, and typed entity counts when `entities` is `true`) instead of `LanguageType::parse`.
