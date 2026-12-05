# Language Registry and Statistics Model

This specification defines Tokei's core data model (`LanguageType`, `CodeStats`, `Report`, `Language`, and `Languages`), language detection and lookup APIs, report sorting, and error/inaccuracy propagation.

## Registry Overview

> [spec:tokei:def:registry]
> The language registry is centered on the generated `#[non_exhaustive]` enum `LanguageType`, whose variants represent every supported language declared in `languages.json` together with static metadata accessors (`name`, `list`, `is_literate`, `line_comments`, `multi_line_comments`, `allows_nested`, `nested_comments`, `quotes`, `verbatim_quotes`, `doc_quotes`, `shebangs`, `important_syntax`). `LanguageType` serializes as its display `name()` string and deserializes with Serde aliases accepting each language's display name (or variant identifier when no separate `name` is configured).

## Statistics and Aggregation Types

> [spec:tokei:def:registry.code-stats]
> `CodeStats` holds line counts for a single code blob (`blanks`, `code`, `comments`) and a `blobs: BTreeMap<LanguageType, CodeStats>` map recording statistics of child languages embedded within that blob. `CodeStats::lines()` returns `blanks + code + comments`. `AddAssign` for `CodeStats` adds `blanks`, `code`, and `comments` directly and recursively accumulates each entry of `rhs.blobs` into `self.blobs` by `LanguageType` key. `CodeStats::summarise()` returns a new `CodeStats` with `blobs` emptied after recursively summarising every child blob and adding each child's `blanks`, `comments`, and `code` into the parent's counters.

> [spec:tokei:def:registry.language-and-report]
> `Report` pairs a file path (`name: PathBuf`) with its `CodeStats` and optional extended analysis payloads (`fidelity`, `complexity`, `entities`), each omitted during serialization when `None`. `Language` aggregates statistics for a single `LanguageType` via top-level counters (`blanks`, `code`, `comments`), per-file `reports: Vec<Report>`, embedded child-language reports (`children: BTreeMap<LanguageType, Vec<Report>>`), and an `inaccurate: bool` flag.
>
> `Language::add_report` pushes a `Report` into `reports` and, for every `(lang, stats)` entry in `report.stats.blobs`, appends a child `Report` carrying the same `name` and cloned `stats` to `children[lang]`, without modifying the top-level `blanks`, `code`, or `comments` totals. `Language::total` recomputes `blanks`, `code`, and `comments` exclusively by summing `report.stats` across `self.reports`. `Language::summarise` returns a clone of `self` with every report in `self.children.values()` recursively summarised via `CodeStats::summarise()` and added into the cloned top-level `comments`, `code`, and `blanks` totals. `Language::is_empty` returns `true` if and only if `code == 0`, `comments == 0`, `blanks == 0`, and `children.is_empty()`.

> [spec:tokei:req:registry.languages-map-and-total+1]
> `Languages` wraps `BTreeMap<LanguageType, Language>` (implementing `Deref`, `DerefMut`, `IntoIterator`, and transparent map serialization). `Languages::get_statistics`, `get_statistics_with_fidelity`, and `get_statistics_with_analysis` MUST populate the inner map via filesystem traversal and then invoke `Language::total()` in parallel across every entry.
>
> `Languages::total()` MUST construct a combined `Language` by calling `l.summarise()` on every entry `(ty, l)`, summing `comments`, `blanks`, and `code`, combining `inaccurate` with bitwise OR, and inserting `(ty, language.reports.clone())` into `total.children`. `Deserialize` for `Languages` MUST deserialize a `BTreeMap<LanguageType, Language>` (last-key-wins on duplicate keys) into `Languages`, and `AddAssign<BTreeMap<LanguageType, Language>>` for `Languages` MUST insert absent `LanguageType` keys and merge existing keys via `Language::add_assign` (which merges `children` reports per `LanguageType` key rather than overwriting).

## Language Detection and Lookup

> [spec:tokei:req:registry.path-detection]
> `LanguageType::from_path` MUST resolve a file's language in strict three-stage priority order:
>
> 1. **Exact filename match**: lowercase the path's final filename component (`get_filename`) and compare against configured `filenames`; a match MUST return immediately, overriding any file extension.
> 2. **Extension match**: if the path has an extension (`get_extension`, lowercased), look it up via `LanguageType::from_file_extension` and return that result directly (returning `None` for unknown extensions without falling through to shebang inspection).
> 3. **Shebang fallback**: only when the path has no extension, call `LanguageType::from_shebang`, which MUST read at most 128 bytes from the file, take the first `\n`-delimited UTF-8 line, and match its first whitespace-delimited token against configured `shebangs`; if the first token is `#!/usr/bin/env`, it MUST match the second whitespace-delimited token by prefix (`starts_with`) against configured `env` entries.

> [spec:tokei:req:registry.lookup-apis]
> `LanguageType` lookup methods MUST apply their respective matching rules without cross-matching unrelated fields:
>
> - `from_name` MUST perform an exact, case-sensitive match against either a language's configured display `name` or its enum variant identifier.
> - `from_file_extension` MUST perform an exact match against configured `extensions`.
> - `from_mime` MUST perform an exact match against configured `mime` strings.
> - `FromStr::from_str` MUST lowercase the input and match it against each language's lowercased display `name` (or lowercased variant identifier when no custom `name` is configured), returning `Err` when no language matches.

## Report Ordering and Error Tracking

> [spec:tokei:sem:registry.sort-reports]
> `Language::sort_by` sorts `Language::reports` in place according to the supplied `Sort` key: `Sort::Blanks`, `Sort::Comments`, `Sort::Code`, and `Sort::Lines` order reports in descending order of the corresponding `Report::stats` value (`blanks`, `comments`, `code`, or `lines()`), while `Sort::Files` orders reports in ascending lexicographical order of `Report::name`.

> [spec:tokei:req:registry.inaccurate-tracking]
> When reading or parsing a discovered file fails with `Err((io_error, path))`, the scanner MUST call `Language::mark_inaccurate()` on that language's entry (setting `inaccurate = true`) and continue processing remaining files. Both `Language::add_assign` and `Languages::total` MUST propagate inaccuracy monotonically using bitwise OR (`|=`) so any failed file marks merged language totals and the overall summary as inaccurate.
