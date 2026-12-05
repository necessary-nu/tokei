# Source Code Parser and Embedded Languages

This specification defines Tokei's line-counting parser: file decoding, fast-path prefix splitting, the three-mode lexical state machine, comment/quote/literate classification rules, embedded language contexts, Jupyter notebook parsing, and Styx AST parsing.

## Parser Architecture

> [spec:tokei:def:parser]
> The parser subsystem (`LanguageType::parse`, `parse_with_analysis`, `parse_from_str`, `parse_from_slice`) turns source files or byte slices into `CodeStats` and, when fidelity analysis is active, a `Vec<CodeLineMetric>` recording each counted code line's index and first non-whitespace byte offset. File inputs are read and decoded through `encoding_rs_io::DecodeReaderBytesBuilder` (handling UTF-8 and BOM-detected encodings). `parse_from_slice_with_metrics` routes `LanguageType::Jupyter` to `parse_jupyter`, routes `LanguageType::Styx` to `parse_styx` (falling back to the line-based parser if tree-sitter parsing returns `None`), and handles all other languages with the `SyntaxCounter` line-based state machine backed by per-language `SharedMatchers` cached in a global `DashMap`.

> [spec:tokei:sem:parser.fast-prefix-and-single-line]
> Before entering full multi-line scanning, `parse_from_slice_with_metrics` searches the input with the language's Aho-Corasick `important_syntax` DFA (compiled with `MatchKind::LeftmostLongest` over opening quotes, doc quotes, multiline/nested comment openers, explicit `important_syntax` entries, and HTML context `<tag` prefixes). When a match exists after at least one preceding `\n` (not starting on `\n` itself), the input is split immediately after the last `\n` before the match into a skippable prefix and a remaining suffix, which are processed concurrently with `rayon::join`: the prefix is counted across lines in parallel via `LineIter::par_bridge` (or sequentially via `collect_simple_code_lines` when code-line metrics are requested) while the suffix runs through `parse_lines`.
>
> Inside `parse_lines`, `SyntaxCounter::try_perform_single_line_analysis` short-circuits any line encountered in plain mode: empty/whitespace-only lines increment `blanks`, and lines with no `important_syntax` match increment `comments` if the language is literate or the line starts with a configured line comment, otherwise `code`.

> [spec:tokei:def:parser.state-machine]
> `SyntaxCounter` tracks lexical state across lines using `quote: Option<&'static str>` (the active closing quote delimiter) and `stack: Vec<&'static str>` (the stack of active multiline/nested comment closing delimiters), forming three mutually exclusive modes:
>
> - **Plain mode** (`quote.is_none() && stack.is_empty()`): blank lines count as blanks; quotes can enter string mode, multiline/nested comment openers can enter comment mode, line comments end scanning for the current line, and embedded contexts can dispatch child-language parsing.
> - **String mode** (`quote.is_some()`): comment openers, line comments, and embedded contexts are ignored until the matching closing delimiter leaves string mode.
> - **Comment mode** (`!stack.is_empty()`): quote openers, line comments, and embedded contexts are ignored until all stacked closing comment delimiters are popped.

## Line, Comment, String, and Literate Rules

> [spec:tokei:req:parser.line-comments-and-fortran]
> For non-Fortran languages, each line MUST be trimmed of leading and trailing ASCII whitespace (`SliceExt::trim`, where whitespace is `0x20` and `0x09..=0x0d`) before single-line analysis and comment classification. For `LanguageType::FortranModern` and `LanguageType::FortranLegacy` (`is_fortran()`), leading whitespace MUST NOT be trimmed before matching `line_comments` because fixed-form Fortran comments are recognized only at column 0, while blank-line detection MUST still test `line.trim().is_empty()`. During multi-line byte scanning (`perform_multi_line_analysis`), `parse_line_comment` MUST match configured `line_comments` only in plain mode and MUST stop scanning the remainder of that line immediately.

> [spec:tokei:syn:parser.multiline-and-nested-comments]
> Multiline and nested comment delimiters are paired `(start, end)` strings formed by chaining `multi_line_comments` with `nested_comments`. Outside string mode, matching a `start` delimiter advances past `start.len()` bytes and pushes `end` onto `SyntaxCounter::stack` when `stack` is empty, `allows_nested` is `true`, or `(start, end)` appears in `nested_comments`; when inside an already open non-nestable comment, matching `start` still advances past `start.len()` bytes without pushing. Closing a comment matches the top entry `stack.last()`, pops it, and advances by `end.len()` bytes.
>
> After `perform_multi_line_analysis` finishes a line, `line_is_comment` classifies a non-string line as a comment when any of the following holds: the trimmed line begins with a `line_comments` prefix; the trimmed line both starts with `start` and ends with `end` for a pair in `any_multi_line_comments`; the line began in comments (`started_in_comments`); or the trimmed line begins with the opening delimiter corresponding to `stack.last()`.

> [spec:tokei:syn:parser.quotes-and-escaping]
> Opening quote delimiters are matched only when `SyntaxCounter::stack` is empty, in strict precedence order: `doc_quotes`, then `verbatim_string_literals`, then `string_literals`. Matching an opener stores its closing delimiter in `quote`, records `quote_is_doc_quote` and `quote_is_verbatim`, and advances past `start.len()` bytes.
>
> When leaving or advancing through a quote in `parse_end_of_quote`:
> 1. In string mode, matching the active closing delimiter `quote` clears `quote` and advances by `quote.len()` bytes.
> 2. When `!quote_is_verbatim`, `\\` advances by 2 bytes so an escaped backslash does not escape a following quote.
> 3. When `!quote_is_verbatim`, `\` immediately followed by any opening delimiter in `string_literals` advances by 2 bytes so the escaped quote does not terminate string mode.
> 4. When `quote_is_verbatim` is `true`, backslash sequences are not treated as escapes and only the matching closing delimiter ends string mode.

> [spec:tokei:req:parser.doc-quotes]
> Doc quotes declared in `doc_quotes` MUST be classified according to `Config::treat_doc_strings_as_comments`:
>
> - When `treat_doc_strings_as_comments` is `Some(true)`, a line entering a doc quote (`quote.is_some() && quote_is_doc_quote` at end of line), continuing inside an open doc quote (`started_in_comments` set from an open doc quote), or closing a doc quote that began on a prior line (containing a `doc_quotes` closing delimiter while `started_in_comments` is true) MUST be counted as a comment.
> - When `treat_doc_strings_as_comments` is `None` or `Some(false)`, doc quotes MUST be counted as code lines like ordinary string literals while still suppressing comment detection inside the literal.

> [spec:tokei:def:parser.literate-languages]
> A literate language (`LanguageType::is_literate() == true`) is treated primarily as prose documentation: across the parallel/simple prefix scan, `try_perform_single_line_analysis`, and post-multi-line classification in `parse_lines`, every non-blank line outside embedded child-language blocks is counted as a comment rather than code, while empty or whitespace-only lines remain counted as `blanks`.

## Embedded Language Contexts

> [spec:tokei:req:parser.embed-markdown]
> For `LanguageType::Markdown` and `LanguageType::UnrealDeveloperMarkdown` in plain mode, when a scanned line contains ` ``` ` and matches the memoized opening fence pattern `` ```\S+\s `` (`RegexFamily::Markdown`), `parse_context` MUST extract the identifier after ` ``` `, split it on `,`, and resolve the embedded language using the first segment accepted by `LanguageType::from_str` (returning `None` if no segment resolves). The parser MUST locate the closing fence `` ```\s? `` (or treat EOF as an unbalanced end), recursively parse `lines[start_of_code..end_of_code].trim()` as that language, accumulate the resulting `CodeStats` into `stats.blobs[language]`, add `2` to `stats.comments` if balanced (or `1` if unbalanced) for the fence lines, and advance the line stepper to the end of the closing fence (or EOF).

> [spec:tokei:req:parser.embed-rust-doc-comments]
> For `LanguageType::Rust` in plain mode, when the remaining slice from the current byte begins (after trimming leading ASCII whitespace) with `///` or `//!`, `parse_context` MUST gather all consecutive lines whose trimmed text starts with the same 3-byte doc-comment prefix, strip that 3-byte prefix from each line's left-trimmed text, and recursively parse the trimmed concatenated buffer as `LanguageType::Markdown`. The resulting `CodeStats` (including any nested fenced code blocks discovered in the Markdown) MUST be merged into `stats.blobs[LanguageType::Markdown]`, and the line stepper MUST advance to the first line not starting with that prefix (or EOF).

> [spec:tokei:req:parser.embed-html-blocks]
> For HTML-family languages (`Html`, `RubyHtml`, `Svelte`, `Vue`, `GlimmerJs`, `GlimmerTs`), `RegexCache` MUST memoize opening `<script...>`, `<style...>`, and `<template...>` tags (`RegexFamily::HtmlLike`). In plain mode, `parse_context` MUST match each block up to its closing tag (`</script>`, `</style>`, or `</template>`), resolving the embedded language as follows:
>
> - `<script>`: optional `type="..."` capture resolved via `LanguageType::from_mime`, defaulting to `LanguageType::JavaScript`.
> - `<style>`: optional `lang="..."` capture lowercased and resolved via `LanguageType::from_str`, defaulting to `LanguageType::Css`.
> - `<template>`: optional `lang="..."` capture lowercased and resolved via `LanguageType::from_str`, defaulting to `LanguageType::Html`.
>
> Whitespace-only block bodies MUST return `None` (no embedded blob). Non-empty bodies MUST be trimmed with `SliceExt::trim_first_and_last_line_of_whitespace`, recursively parsed as the resolved language, merged into `stats.blobs[language]`, credited with `1` line of `stats.code` (and a code-line metric if enabled) for the opening tag line, and advance the line stepper to the start of the closing tag.

> [spec:tokei:req:parser.embed-lingua-franca]
> For `LanguageType::LinguaFranca`, before line scanning starts, `find_lf_target_language` MUST scan the input with `(?m)\btarget\s+(\w+)\s*($|;|\{)` to identify the target language, mapping the special alias `CCpp` to `LanguageType::C` and all other target names via `LanguageType::from_name`, defaulting to `LanguageType::LinguaFranca` when absent or unrecognized. In plain mode, `parse_context` MUST match `{=` target blocks closed by `=}` (or EOF), trim their bodies with `SliceExt::trim_first_and_last_line_of_whitespace`, recursively parse them with the resolved target language, accumulate the result into `stats.blobs[target_lang]`, and advance the line stepper to the start of the closing `=}` (or EOF).

## Structured Format Parsers

> [spec:tokei:sem:parser.jupyter+1]
> For `LanguageType::Jupyter`, `parse_jupyter` deserializes the input JSON into `cells` (each with `cell_type` of `"markdown"` or `"code"` and `source: Vec<String>`) and `metadata` (`kernelspec`, `language_info`), returning an empty `CodeStats` if deserialization fails. The code cell language is resolved from `metadata.kernelspec.language` via `LanguageType::from_str`, falling back to `metadata.language_info.file_extension` via `LanguageType::from_file_extension`, and defaulting to `LanguageType::Python`. Cells are parsed in parallel by concatenating each cell's `source` strings with `""` and parsing markdown cells as `LanguageType::Markdown` and code cells as the resolved language; every cell's stats are accumulated into `jupyter_stats.blobs[cell_lang]` without duplicating them into `jupyter_stats`'s top-level counters so `summarise()` yields exact totals.

> [spec:tokei:req:parser.styx-ast]
> For `LanguageType::Styx`, `parse_styx` MUST parse the input with tree-sitter via `syntax_tree::parse_tree(Styx, text)` (falling back to the line-based parser only when tree-sitter returns `None`). Each line is assigned a role (`Normal`, `Literal`, or `Embedded`, with `Embedded` taking precedence over `Literal`):
>
> - `quoted_scalar` and `raw_scalar` AST nodes MUST mark their spanned lines as `Literal`, counting every covered line as `code` so comment-like prefixes (such as `//`) or raw backslashes inside multiline scalars are not misclassified as comments.
> - `heredoc` AST nodes MUST mark their entire line span (including the opening header and closing delimiter lines) as `Literal`. When a `heredoc` contains both a `heredoc_lang` resolving to a `LanguageType` (trying `from_str`, `from_file_extension`, and ASCII-lowercased retries) and a non-empty `heredoc_content` body after skipping the header line's trailing `\r`/`\n`, those body lines MUST be marked `Embedded` (omitted from Styx's own line counts) and recursively parsed with the resolved language into `stats.blobs[embedded_lang]`.
> - Remaining `Normal` lines MUST be classified as `blanks` if trimmed-empty, `comments` if trimmed text starts with `//`, and `code` otherwise.
