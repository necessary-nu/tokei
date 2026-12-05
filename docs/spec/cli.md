# Command-Line Interface, Terminal UI, and Serialization I/O

This specification covers the `tokei` binary's argument parsing, configuration precedence, serialization input/output, streaming mode, terminal tree rendering, language summary table, and number/badge formatting (`src/main.rs`, `src/cli.rs`, `src/cli_utils.rs`, `src/input.rs`, `src/consts.rs`).

## CLI Surface and Execution Model

> [spec:tokei:def:cli]
> The `tokei` command-line interface is modeled by `Cli`, paired with `Streaming`, `Format`, `TerminalDepth`, `NumberFormatStyle`, `Printer`, and fixed console layout constants (`FALLBACK_ROW_LEN = 81` and fixed column widths for language, path, files, lines, code, comments, and blanks). Execution parses CLI arguments via `Cli::from_args`, optionally prints the supported language table (`--languages`) and exits, merges configuration files via `Cli::override_config`, optionally hydrates prior statistics (`--input`), gathers statistics (with optional AST fidelity/complexity analysis and Rust duplication detection), and dispatches to streaming output, serialized machine output (`--output`), or the hierarchical terminal table rendered by `Printer`.

## Argument Validation and Configuration Precedence

> [spec:tokei:req:cli.config-precedence]
> CLI arguments MUST be validated and layered over configuration files (`Config::from_config_files`) according to the following rules:
>
> - For shared boolean flags (`hidden`, `no_ignore`, `no_ignore_parent`, `no_ignore_dot`, `no_ignore_vcs`), setting the CLI flag MUST override the configuration value to `Some(true)`; omitting the CLI flag MUST preserve the configuration file's value.
> - Language filtering (`--types`) MUST split comma-separated names into `LanguageType` values (ignoring unparseable entries) and override `config.types` when supplied; otherwise `config.types` MUST be preserved.
> - Terminal width MUST resolve in order: `--columns`, `config.columns`, detected terminal width, or `FALLBACK_ROW_LEN` (`81`), clamped to at least `FALLBACK_ROW_LEN`. Sort order MUST resolve as `--sort`/`--rsort` over `config.sort`.
> - Positional input paths MUST default to `["."]` when omitted, and each path MUST be verified via `std::fs::metadata` prior to traversal, writing an error to stderr and exiting with status 1 if any path is missing.
> - `--duplicate-threshold` MUST lie within `0.0..=1.0` (exiting with status 1 otherwise), and `clap` MUST reject conflicting flag combinations (`--files` vs `--depth`, `--sort` vs `--rsort`, `--output` vs `--columns`/`--num-format`, `--streaming` vs `--fidelity`/`--complexity`/`--duplicates`, and `--languages` vs positional paths).

## Serialization Formats and Input Merging

> [spec:tokei:req:cli.serialization+1]
> `Format` and `add_input` MUST provide structured serialization output and previous-run input deserialization as follows:
>
> - `Format` MUST always support `json` (`Format::Json`), and MUST conditionally support hex-encoded `cbor` (feature `"cbor"`) and `yaml` (feature `"yaml"`). `Format::from_str` MUST return an informative Cargo feature error when a known format is not compiled in, and an unsupported-format error for unrecognized names.
> - `Format::print` MUST construct a `MachineOutput` via `MachineOutput::from_languages` and serialize it according to the chosen `Format` variant.
> - `Format::parse` MUST return `None` for empty input, attempt JSON deserialization into `MachineOutput` first, and then try each compiled optional format in macro order (`cbor`, `yaml`), returning the extracted `LanguageMap` on the first match.
> - `add_input` MUST attempt to open its argument as a file path (returning `false` if the opened file cannot be read as UTF-8); if opening fails, it MUST read from standard input when the argument is `"stdin"`, or parse the argument string directly otherwise. On a successful parse, it MUST merge the `LanguageMap` into `Languages` via `+=`; on failure, the CLI MUST print parse diagnostics (including any uncompiled format names) to stderr and exit with status 1.

## Streaming Output Mode

> [spec:tokei:sem:cli.streaming]
> When `--streaming` is supplied (`simple` or `json`, parsed case-insensitively), `Cli::override_config` installs a `config.for_each_fn` callback that emits each file report as traversal discovers it:
>
> - In `Streaming::Simple` mode, `main` prints a `#`-prefixed column header row and a `#`-filled rule row aligned to the fixed widths in `src/consts.rs` (`LANGUAGE_COLUMN_WIDTH = 10`, `PATH_COLUMN_WIDTH = 80`, `LINES_COLUMN_WIDTH = 12`, `CODE_COLUMN_WIDTH = 12`, `COMMENTS_COLUMN_WIDTH = 12`, `BLANKS_COLUMN_WIDTH = 12`), and the callback prints one aligned line per file with language name, lossy path, total lines, code, comments, and blanks.
> - In `Streaming::Json` mode, the callback emits one JSON object line per file containing `"language"` (the language display name) and `"stats"` (the serialized `Report`).
> - Once traversal finishes with `config.for_each_fn.is_some()`, `main` exits immediately with status 0 without running duplication analysis or printing the summary table.

## Terminal Depth Resolution and Hierarchical Tree View

> [spec:tokei:req:cli.tree-view+1]
> `TerminalDepth`, `build_render_roots`, and `Printer::print_tree` MUST resolve display depth and render the hierarchical path tree as follows:
>
> - `TerminalDepth::from_str` MUST parse `"auto"` (`Auto`, default), `"file"` (`File`), or a non-negative integer (`Levels(n)`) case-insensitively. Effective CLI depth MUST resolve in precedence order: `--files` (`File`), `--depth`, deprecated `--fidelity-depth` (converted via `From<FidelityDepth>`), then `Auto`.
> - `TerminalDepth::resolve(files)` MUST map `Auto` to `Levels(3)` when `files <= 50`, `Levels(2)` when `51 <= files <= 500`, and `Levels(1)` when `files > 500`, while preserving explicit `Levels(n)` and `File`.
> - `build_render_roots` MUST normalize input and report paths against the current working directory (removing `.` and popping `..`), assign each report to the most specific matching input root (exact equality for file roots; longest normalized component-count prefix for directory roots), and roll up `TreeMetrics` (files, lines, code, comments, blanks, per-language stats, `CategoryBreakdown`, and complexity totals) into every ancestor directory and root.
> - Before rendering the table, `main` MUST invoke `Printer::print_inaccuracy_warning` (`Note: results can be inaccurate for languages marked with '(!)'`) whenever any language is marked `inaccurate`, and `Printer::print_tree` MUST emit any duplication warnings before the table, render each tree level indented by two spaces, halt recursion upon reaching `Levels(0)`, render directory metrics in bold and file `Files` cells empty, emit an indented dimmed complexity line (`<fns> fns · avg cc <avg> · max cc <max>`) beneath non-compact directories with `functions > 0`, and conclude with a `Total` row aggregating all roots.

## Language Summary Table and Sibling Sorting

> [spec:tokei:req:cli.summary-table+1]
> The terminal table rendered by `Printer` MUST present language summaries and ordered tree siblings according to the following rules:
>
> - Both the language summary section and the tree section MUST use six columns (`Language` / path, `Files`, `Lines`, `Code`, `Tests`, `Docs`) with right-aligned numeric columns (columns 1 through 5) and heavy `━` horizontal rules framing the table, headers, section boundary, and `Total` row.
> - `Printer::push_language_rows` MUST omit empty languages, partition non-empty languages so simple languages (those without embedded `children`, or all languages when `--compact` is enabled) appear before languages with embedded `children`, append `(!)` to languages marked `inaccurate`, and populate `Lines`, `Code`, `Tests`, and `Docs` from the language's own report stats (`language.lines()`, `report.stats.code`, `report.stats.comments`) when child sub-rows are displayed and from summarised stats (`language.summarise().lines()`, `report.stats.summarise()`) otherwise.
> - For non-compact languages with non-empty `children`, `Printer::push_language_children` MUST emit `├─ <child_type>` sub-rows categorized via `categorize_report` for each child report, followed by a `(Total)` rollup row summing the parent row and its child sub-rows without double-counting.
> - `Printer::compare_nodes` MUST always sort `Directory` siblings ahead of `File` siblings, then compare by the active `Sort` metric (`Files`, `Lines`, `Code`, `Comments`, or `Blanks`) in descending order (or ascending order when `--rsort` / `sort_reverse` is set), and break remaining ties lexicographically by node label.

## Number Formatting and Language Badges

> [spec:tokei:def:cli.formatting]
> Terminal number formatting is controlled by `NumberFormatStyle` (`Plain` default with no separator, `Commas` with `,`, `Dots` with `.`, and `Underscores` with `_`), building a `num_format::CustomFormat` with `Grouping::Standard`; `Printer::fmt` renders zero values as a dimmed `-` and positive values with the active grouping format. Language badges (`lang_badge`) are truecolor terminal labels styled with GitHub Linguist foreground and background RGB pairs (falling back to dark gray `#585858` with white text for unlisted languages). When `--compact` is not set, each file leaf displays its primary language badge and each multi-language directory (other than a single top-level root) displays all of its language badges ordered by descending code line count; `--compact` suppresses all inline badges.
