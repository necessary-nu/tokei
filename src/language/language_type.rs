use std::{
    borrow::Cow,
    fmt,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    str::FromStr,
};

use crate::{
    analysis::AnalysisOptions,
    config::Config,
    entities::analyze_entities,
    fidelity::{classify_report, CodeLineMetric, FidelityMode},
    language::syntax::{FileContext, LanguageContext, SyntaxCounter},
    rust_checks::analyze_rust_complexity,
    stats::{CodeStats, Report},
    utils::{
        ext::{AsciiExt, SliceExt},
        fs as fsutils,
    },
};

use encoding_rs_io::DecodeReaderBytesBuilder;
use grep_searcher::{LineIter, LineStep};
use once_cell::sync::Lazy;
use rayon::prelude::*;
use serde::Serialize;

use self::LanguageType::*;

// [spec:tokei:def:build.codegen]
// [spec:tokei:def:registry]
// [spec:tokei:req:registry.path-detection]
// [spec:tokei:req:registry.lookup-apis]
include!(concat!(env!("OUT_DIR"), "/language_type.rs"));

// [spec:tokei:def:registry]
impl Serialize for LanguageType {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.name())
    }
}

impl LanguageType {
    /// Parses a given [`Path`] using the [`LanguageType`]. Returning [`Report`]
    /// on success and giving back ownership of [`PathBuf`] on error.
    // [spec:tokei:def:parser]
    pub fn parse(self, path: PathBuf, config: &Config) -> Result<Report, (io::Error, PathBuf)> {
        let text = Self::read_path(&path)?;
        let mut stats = Report::new(path);

        stats += self.parse_from_slice(text, config);

        Ok(stats)
    }

    /// Parses a given [`Path`] and attaches fidelity information when
    /// supported for the language.
    pub fn parse_with_fidelity(
        self,
        path: PathBuf,
        config: &Config,
        mode: FidelityMode,
    ) -> Result<Report, (io::Error, PathBuf)> {
        self.parse_with_analysis(
            path,
            config,
            AnalysisOptions {
                fidelity: Some(mode),
                complexity: false,
                entities: false,
            },
        )
    }

    /// Parses a given [`Path`] and attaches the requested extended analyses.
    // [spec:tokei:def:parser]
    // [spec:tokei:def:walk.sort-and-analysis-options]
    pub fn parse_with_analysis(
        self,
        path: PathBuf,
        config: &Config,
        analysis: AnalysisOptions,
    ) -> Result<Report, (io::Error, PathBuf)> {
        let text = Self::read_path(&path)?;
        let (stats, line_metrics) =
            self.parse_from_slice_with_metrics(&text, config, analysis.fidelity.is_some());
        let fidelity = analysis.fidelity.and_then(|mode| {
            line_metrics
                .as_ref()
                .and_then(|metrics| classify_report(self, &path, &text, mode, metrics))
        });
        let complexity = (analysis.complexity && self == Rust)
            .then(|| analyze_rust_complexity(&path, &text))
            .flatten();
        let entities = analysis
            .entities
            .then(|| analyze_entities(self, &path, &text))
            .flatten();

        let mut report = Report::new(path);
        report.stats = stats;
        report.fidelity = fidelity;
        report.complexity = complexity;
        report.entities = entities;

        Ok(report)
    }

    /// Parses the text provided as the given [`LanguageType`].
    // [spec:tokei:def:parser]
    pub fn parse_from_str<A: AsRef<str>>(self, text: A, config: &Config) -> CodeStats {
        self.parse_from_slice(text.as_ref().as_bytes(), config)
    }

    /// Parses the bytes provided as the given [`LanguageType`].
    // [spec:tokei:def:parser]
    pub fn parse_from_slice<A: AsRef<[u8]>>(self, text: A, config: &Config) -> CodeStats {
        self.parse_from_slice_with_metrics(text, config, false).0
    }

    // [spec:tokei:def:parser]
    // [spec:tokei:sem:parser.fast-prefix-and-single-line]
    fn parse_from_slice_with_metrics<A: AsRef<[u8]>>(
        self,
        text: A,
        config: &Config,
        collect_code_lines: bool,
    ) -> (CodeStats, Option<Vec<CodeLineMetric>>) {
        let text = text.as_ref();

        if self == Jupyter {
            return (
                self.parse_jupyter(text.as_ref(), config)
                    .unwrap_or_default(),
                None,
            );
        }

        if self == Styx {
            if let Some(result) = self.parse_styx(text, config, collect_code_lines) {
                return result;
            }
        }

        let syntax = {
            let mut syntax_mut = SyntaxCounter::new(self);
            if self == LinguaFranca {
                syntax_mut.lf_embedded_language = self.find_lf_target_language(text);
            }
            syntax_mut
        };

        if let Some(end) = syntax.shared.important_syntax.find(text).and_then(|m| {
            // Get the position of the last line before the important
            // syntax.
            text[..=m.start()]
                .iter()
                .rev()
                .position(|&c| c == b'\n')
                .filter(|&p| p != 0)
                .map(|p| m.start() - p)
        }) {
            let (skippable_text, rest) = text.split_at(end + 1);
            let is_fortran = syntax.shared.is_fortran;
            let is_literate = syntax.shared.is_literate;
            let comments = syntax.shared.line_comments;
            trace!(
                "Using Simple Parse on {:?}",
                String::from_utf8_lossy(skippable_text)
            );
            let prefix_metrics = if collect_code_lines {
                let (counts, code_lines, line_count) = Self::collect_simple_code_lines(
                    skippable_text,
                    is_fortran,
                    is_literate,
                    comments,
                    0,
                    0,
                );
                Some((counts, code_lines, line_count))
            } else {
                None
            };

            let base_line_number = prefix_metrics.as_ref().map_or(0, |(_, _, lines)| *lines);
            let parse_lines = move || {
                self.parse_lines(
                    config,
                    rest,
                    CodeStats::new(),
                    syntax,
                    collect_code_lines,
                    base_line_number,
                    end + 1,
                )
            };
            let simple_parse = move || {
                if let Some((counts, code_lines, _)) = prefix_metrics {
                    (counts, Some(code_lines))
                } else {
                    let counts = LineIter::new(b'\n', skippable_text)
                        .par_bridge()
                        .map(|line| {
                            // FORTRAN has a rule where it only counts as a comment if it's the
                            // first character in the column, so removing starting whitespace
                            // could cause a miscount.
                            // [spec:tokei:req:parser.line-comments-and-fortran]
                            let line = if is_fortran { line } else { line.trim() };
                            if line.trim().is_empty() {
                                (1, 0, 0)
                            // [spec:tokei:def:parser.literate-languages]
                            } else if is_literate
                                || comments.iter().any(|c| line.starts_with(c.as_bytes()))
                            {
                                (0, 0, 1)
                            } else {
                                (0, 1, 0)
                            }
                        })
                        .reduce(|| (0, 0, 0), |a, b| (a.0 + b.0, a.1 + b.1, a.2 + b.2));
                    (counts, None)
                }
            };

            let ((mut stats, line_metrics), ((blanks, code, comments), prefix_lines)) =
                rayon::join(parse_lines, simple_parse);

            stats.blanks += blanks;
            stats.code += code;
            stats.comments += comments;
            let line_metrics = match (prefix_lines, line_metrics) {
                (Some(mut prefix_lines), Some(mut line_metrics)) => {
                    prefix_lines.append(&mut line_metrics);
                    Some(prefix_lines)
                }
                (Some(prefix_lines), None) => Some(prefix_lines),
                (None, line_metrics) => line_metrics,
            };
            (stats, line_metrics)
        } else {
            self.parse_lines(
                config,
                text,
                CodeStats::new(),
                syntax,
                collect_code_lines,
                0,
                0,
            )
        }
    }

    #[inline]
    fn parse_lines(
        self,
        config: &Config,
        lines: &[u8],
        mut stats: CodeStats,
        mut syntax: SyntaxCounter,
        collect_code_lines: bool,
        mut line_number: usize,
        byte_offset_base: usize,
    ) -> (CodeStats, Option<Vec<CodeLineMetric>>) {
        let mut stepper = LineStep::new(b'\n', 0, lines.len());
        let mut code_lines = collect_code_lines.then(Vec::new);

        while let Some((start, end)) = stepper.next(lines) {
            let raw_line = &lines[start..end];
            // FORTRAN has a rule where it only counts as a comment if it's the
            // first character in the column, so removing starting whitespace
            // could cause a miscount.
            // [spec:tokei:req:parser.line-comments-and-fortran]
            let line = if syntax.shared.is_fortran {
                raw_line
            } else {
                raw_line.trim()
            };
            trace!("{}", String::from_utf8_lossy(line));

            // [spec:tokei:sem:parser.fast-prefix-and-single-line]
            if syntax.try_perform_single_line_analysis(line, &mut stats) {
                if !line.trim().is_empty()
                    && !syntax.shared.important_syntax.is_match(line)
                    && !(syntax.shared.is_literate
                        || syntax
                            .shared
                            .line_comments
                            .iter()
                            .any(|comment| line.starts_with(comment.as_bytes())))
                {
                    Self::push_code_line(
                        &mut code_lines,
                        line_number,
                        Self::first_code_byte(byte_offset_base + start, raw_line),
                    );
                }
                line_number += 1;
                continue;
            }

            // [spec:tokei:req:parser.doc-quotes]
            let started_in_comments = !syntax.stack.is_empty()
                || (config.treat_doc_strings_as_comments == Some(true)
                    && syntax.quote.is_some()
                    && syntax.quote_is_doc_quote);
            let ended_with_comments =
                match syntax.perform_multi_line_analysis(lines, start, end, config) {
                    crate::language::syntax::AnalysisReport::Normal(end) => end,
                    crate::language::syntax::AnalysisReport::ChildLanguage(FileContext {
                        language,
                        end,
                        stats: blob,
                    }) => {
                        match language {
                            // [spec:tokei:req:parser.embed-markdown]
                            LanguageContext::Markdown { balanced, language } => {
                                // Add the lines for the code fences.
                                stats.comments += if balanced { 2 } else { 1 };
                                // Add the code inside the fence to the stats.
                                *stats.blobs.entry(language).or_default() += blob;
                            }
                            // [spec:tokei:req:parser.embed-rust-doc-comments]
                            LanguageContext::Rust => {
                                // Add all the markdown blobs.
                                *stats.blobs.entry(LanguageType::Markdown).or_default() += blob;
                            }
                            // [spec:tokei:req:parser.embed-lingua-franca]
                            LanguageContext::LinguaFranca => {
                                let child_lang = syntax.get_lf_target_language();
                                *stats.blobs.entry(child_lang).or_default() += blob;
                            }
                            // [spec:tokei:req:parser.embed-html-blocks]
                            LanguageContext::Html { language } => {
                                stats.code += 1;
                                Self::push_code_line(
                                    &mut code_lines,
                                    line_number,
                                    Self::first_code_byte(byte_offset_base + start, raw_line),
                                );
                                // Add all the markdown blobs.
                                *stats.blobs.entry(language).or_default() += blob;
                            }
                        }

                        // Advance to after the language code and the delimiter..
                        line_number += LineIter::new(b'\n', &lines[start..end]).count();
                        stepper = LineStep::new(b'\n', end, lines.len());
                        continue;
                    }
                };
            trace!("{}", String::from_utf8_lossy(line));

            // [spec:tokei:def:parser.literate-languages]
            if syntax.shared.is_literate
                || syntax.line_is_comment(line, config, ended_with_comments, started_in_comments)
            {
                stats.comments += 1;
                trace!("Comment No.{}", stats.comments);
                trace!("Was the Comment stack empty?: {}", !started_in_comments);
            } else {
                stats.code += 1;
                Self::push_code_line(
                    &mut code_lines,
                    line_number,
                    Self::first_code_byte(byte_offset_base + start, raw_line),
                );
                trace!("Code No.{}", stats.code);
            }

            line_number += 1;
        }

        (stats, code_lines)
    }

    // [spec:tokei:def:parser]
    fn read_path(path: &PathBuf) -> Result<Vec<u8>, (io::Error, PathBuf)> {
        let f = match File::open(path) {
            Ok(f) => f,
            Err(e) => return Err((e, path.clone())),
        };
        let mut s = Vec::new();
        let mut reader = DecodeReaderBytesBuilder::new().build(f);

        if let Err(e) = reader.read_to_end(&mut s) {
            return Err((e, path.clone()));
        }

        Ok(s)
    }

    fn first_code_byte(start: usize, raw_line: &[u8]) -> Option<usize> {
        raw_line
            .iter()
            .position(|byte| !byte.is_whitespace())
            .map(|offset| start + offset)
    }

    // [spec:tokei:sem:parser.fast-prefix-and-single-line]
    // [spec:tokei:def:parser.literate-languages]
    fn collect_simple_code_lines(
        lines: &[u8],
        is_fortran: bool,
        is_literate: bool,
        comments: &[&'static str],
        starting_line_number: usize,
        byte_offset_base: usize,
    ) -> ((usize, usize, usize), Vec<CodeLineMetric>, usize) {
        let mut blanks = 0;
        let mut code = 0;
        let mut comment_count = 0;
        let mut line_number = starting_line_number;
        let mut byte_offset = byte_offset_base;
        let mut code_lines = Vec::new();

        for raw_line in LineIter::new(b'\n', lines) {
            let line = if is_fortran {
                raw_line
            } else {
                raw_line.trim()
            };

            if line.trim().is_empty() {
                blanks += 1;
            } else if is_literate
                || comments
                    .iter()
                    .any(|comment| line.starts_with(comment.as_bytes()))
            {
                comment_count += 1;
            } else {
                code += 1;
                if let Some(first_code_byte) = Self::first_code_byte(byte_offset, raw_line) {
                    code_lines.push(CodeLineMetric {
                        line_index: line_number,
                        first_code_byte,
                    });
                }
            }

            byte_offset += raw_line.len();
            line_number += 1;
        }

        (
            (blanks, code, comment_count),
            code_lines,
            line_number - starting_line_number,
        )
    }

    fn push_code_line(
        code_lines: &mut Option<Vec<CodeLineMetric>>,
        line_index: usize,
        first_code_byte: Option<usize>,
    ) {
        if let (Some(code_lines), Some(first_code_byte)) = (code_lines.as_mut(), first_code_byte) {
            code_lines.push(CodeLineMetric {
                line_index,
                first_code_byte,
            });
        }
    }

    // [spec:tokei:sem:parser.jupyter]
    fn parse_jupyter(&self, json: &[u8], config: &Config) -> Option<CodeStats> {
        #[derive(Deserialize)]
        struct Jupyter {
            cells: Vec<JupyterCell>,
            metadata: JupyterMetadata,
        }

        #[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
        #[serde(rename_all = "lowercase")]
        enum CellType {
            Markdown,
            Code,
        }

        #[derive(Deserialize)]
        struct JupyterCell {
            cell_type: CellType,
            source: Vec<String>,
        }

        #[derive(Deserialize)]
        struct JupyterMetadata {
            kernelspec: serde_json::Value,
            language_info: serde_json::Value,
        }

        let jupyter: Jupyter = serde_json::from_slice(json).ok()?;

        let mut jupyter_stats = CodeStats::new();

        let language = jupyter
            .metadata
            .kernelspec
            .get("language")
            .and_then(serde_json::Value::as_str)
            .and_then(|v| LanguageType::from_str(v).ok())
            .or_else(|| {
                jupyter
                    .metadata
                    .language_info
                    .get("file_extension")
                    .and_then(serde_json::Value::as_str)
                    .and_then(LanguageType::from_file_extension)
            })
            .unwrap_or(LanguageType::Python);

        let iter = jupyter
            .cells
            .par_iter()
            .map(|cell| match cell.cell_type {
                CellType::Markdown => (
                    LanguageType::Markdown,
                    LanguageType::Markdown.parse_from_str(cell.source.join(""), config),
                ),
                CellType::Code => (
                    language,
                    language.parse_from_str(cell.source.join(""), config),
                ),
            })
            .collect::<Vec<_>>();

        for (language, stats) in iter {
            *jupyter_stats.blobs.entry(language).or_default() += &stats;
            jupyter_stats += &stats;
        }

        Some(jupyter_stats)
    }

    // [spec:tokei:req:parser.styx-ast]
    fn parse_styx(
        &self,
        text: &[u8],
        config: &Config,
        collect_code_lines: bool,
    ) -> Option<(CodeStats, Option<Vec<CodeLineMetric>>)> {
        let tree = crate::syntax_tree::parse_tree(Styx, text)?;
        let mut lines = Vec::new();
        let mut stepper = LineStep::new(b'\n', 0, text.len());
        while let Some(range) = stepper.next(text) {
            lines.push(range);
        }
        if lines.is_empty() {
            return Some((CodeStats::new(), collect_code_lines.then(Vec::new)));
        }

        #[derive(Clone, Copy, Eq, PartialEq)]
        enum StyxLineRole {
            Normal,
            Literal,
            Embedded,
        }

        fn mark_role_range(
            roles: &mut [StyxLineRole],
            start: usize,
            end: usize,
            role: StyxLineRole,
        ) {
            if roles.is_empty() || start > end {
                return;
            }
            let max_idx = roles.len() - 1;
            if start > max_idx {
                return;
            }
            let end = end.min(max_idx);
            for slot in &mut roles[start..=end] {
                if *slot != StyxLineRole::Embedded {
                    *slot = role;
                }
            }
        }

        fn node_line_range(node: ntreesitter_runtime::Node<'_>) -> Option<(usize, usize)> {
            if node.start_byte() >= node.end_byte() {
                return None;
            }
            let start = node.start_position().row;
            let mut end = node.end_position().row;
            if node.end_position().column == 0 && end > start {
                end -= 1;
            }
            Some((start, end))
        }

        fn mark_role(
            roles: &mut [StyxLineRole],
            node: ntreesitter_runtime::Node<'_>,
            role: StyxLineRole,
        ) {
            if let Some((start, end)) = node_line_range(node) {
                mark_role_range(roles, start, end, role);
            }
        }

        fn resolve_styx_heredoc_lang(lang: &str) -> Option<LanguageType> {
            let lang = lang.trim();
            if lang.is_empty() {
                return None;
            }
            LanguageType::from_str(lang)
                .ok()
                .or_else(|| LanguageType::from_file_extension(lang))
                .or_else(|| {
                    let lower = lang.to_ascii_lowercase();
                    LanguageType::from_str(&lower)
                        .ok()
                        .or_else(|| LanguageType::from_file_extension(&lower))
                })
        }

        fn collect_styx_nodes(
            node: ntreesitter_runtime::Node<'_>,
            text: &[u8],
            roles: &mut [StyxLineRole],
            embedded_blocks: &mut Vec<(LanguageType, usize, usize)>,
        ) {
            match node.kind() {
                "heredoc" => {
                    let mut lang = None;
                    let mut content = None;
                    let mut cursor = node.walk();
                    for child in node.named_children(&mut cursor) {
                        match child.kind() {
                            "heredoc_lang" => {
                                lang = child
                                    .utf8_text(text)
                                    .ok()
                                    .and_then(resolve_styx_heredoc_lang);
                            }
                            "heredoc_content" => {
                                content = Some(child);
                            }
                            _ => {}
                        }
                    }

                    mark_role(roles, node, StyxLineRole::Literal);
                    if let (Some(embedded_lang), Some(content_node)) = (lang, content) {
                        if let Some((mut start_row, end_row)) = node_line_range(content_node) {
                            let mut content_start = content_node.start_byte();
                            let content_end = content_node.end_byte();
                            // tree-sitter-styx's heredoc_content starts at the newline
                            // terminating the `<<DELIM[,lang]` header line.
                            if start_row == node.start_position().row {
                                if text.get(content_start) == Some(&b'\r') {
                                    content_start += 1;
                                }
                                if text.get(content_start) == Some(&b'\n') {
                                    content_start += 1;
                                    start_row += 1;
                                }
                            }
                            if content_start < content_end && start_row <= end_row {
                                mark_role_range(roles, start_row, end_row, StyxLineRole::Embedded);
                                embedded_blocks.push((embedded_lang, content_start, content_end));
                            }
                        }
                    }
                    return;
                }
                "quoted_scalar" | "raw_scalar" => {
                    mark_role(roles, node, StyxLineRole::Literal);
                    return;
                }
                _ => {}
            }

            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect_styx_nodes(child, text, roles, embedded_blocks);
            }
        }

        let mut roles = vec![StyxLineRole::Normal; lines.len()];
        let mut embedded_blocks = Vec::new();
        collect_styx_nodes(tree.root_node(), text, &mut roles, &mut embedded_blocks);

        let mut stats = CodeStats::new();
        for (embedded_lang, start_byte, end_byte) in embedded_blocks {
            let blob = embedded_lang.parse_from_slice(&text[start_byte..end_byte], config);
            *stats.blobs.entry(embedded_lang).or_default() += blob;
        }

        let mut code_lines = collect_code_lines.then(Vec::new);
        for (line_number, ((start, end), role)) in lines.into_iter().zip(roles).enumerate() {
            let raw_line = &text[start..end];
            match role {
                StyxLineRole::Embedded => {}
                StyxLineRole::Literal => {
                    stats.code += 1;
                    Self::push_code_line(
                        &mut code_lines,
                        line_number,
                        Self::first_code_byte(start, raw_line),
                    );
                }
                StyxLineRole::Normal => {
                    let trimmed = raw_line.trim();
                    if trimmed.is_empty() {
                        stats.blanks += 1;
                    } else if trimmed.starts_with(b"//") {
                        stats.comments += 1;
                    } else {
                        stats.code += 1;
                        Self::push_code_line(
                            &mut code_lines,
                            line_number,
                            Self::first_code_byte(start, raw_line),
                        );
                    }
                }
            }
        }

        Some((stats, code_lines))
    }

    /// The embedded language in LF is declared in a construct that looks like this: `target C;`, `target Python`.
    /// This is the first thing in the file (although there may be comments before).
    // [spec:tokei:req:parser.embed-lingua-franca]
    fn find_lf_target_language(&self, bytes: &[u8]) -> Option<LanguageType> {
        use regex::bytes::Regex;
        static LF_TARGET_REGEX: Lazy<Regex> =
            Lazy::new(|| Regex::new(r#"(?m)\btarget\s+(\w+)\s*($|;|\{)"#).unwrap());
        LF_TARGET_REGEX.captures(bytes).and_then(|captures| {
            let name = captures.get(1).unwrap().as_bytes();
            if name == b"CCpp" {
                // this is a special alias for the C target in LF
                Some(C)
            } else {
                let name_str = &String::from_utf8_lossy(name);
                let by_name = LanguageType::from_name(name_str);
                if by_name.is_none() {
                    trace!("LF target not recognized: {}", name_str);
                }
                by_name
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::{fs, path::Path};

    // [spec:tokei:def:registry/test]
    // [spec:tokei:syn:parser.multiline-and-nested-comments/test]
    #[test]
    fn rust_allows_nested() {
        assert!(LanguageType::Rust.allows_nested());
    }

    fn assert_stats(stats: &CodeStats, blanks: usize, code: usize, comments: usize) {
        assert_eq!(stats.blanks, blanks, "expected {} blank lines", blanks);
        assert_eq!(stats.code, code, "expected {} code lines", code);
        assert_eq!(
            stats.comments, comments,
            "expected {} comment lines",
            comments
        );
    }

    // [spec:tokei:sem:parser.jupyter/test]
    #[test]
    fn jupyter_notebook_has_correct_totals() {
        let sample_notebook =
            fs::read_to_string(Path::new("tests").join("data").join("jupyter.ipynb")).unwrap();

        let stats = LanguageType::Jupyter
            .parse_jupyter(sample_notebook.as_bytes(), &Config::default())
            .unwrap();

        assert_stats(&stats, 115, 528, 333);
    }

    // [spec:tokei:req:parser.embed-lingua-franca/test]
    #[test]
    fn lf_embedded_language_is_counted() {
        let file_text =
            fs::read_to_string(Path::new("tests").join("data").join("linguafranca.lf")).unwrap();

        let stats = LinguaFranca.parse_from_str(file_text, &Config::default());

        assert_stats(&stats, 9, 11, 8);

        assert_eq!(stats.blobs.len(), 1, "num embedded languages");
        let rust_stats = stats.blobs.get(&Rust).expect("should have a Rust entry");
        assert_stats(rust_stats, 2, 5, 1);
    }

    // [spec:tokei:req:parser.styx-ast/test]
    #[test]
    fn styx_embedded_heredoc_language_is_counted() {
        let file_text =
            fs::read_to_string(Path::new("tests").join("data").join("styx.styx")).unwrap();

        let stats = Styx.parse_from_str(file_text, &Config::default());

        assert_stats(&stats, 6, 22, 7);

        assert_eq!(stats.blobs.len(), 1, "num embedded languages");
        let rust_stats = stats.blobs.get(&Rust).expect("should have a Rust entry");
        assert_stats(rust_stats, 1, 3, 1);
    }

    // [spec:tokei:req:parser.styx-ast/test]
    #[test]
    fn styx_raw_strings_and_doc_comments() {
        let source = "\
/// trailing doc comment test
path r\"C:\\dir\\\"
quoted \"line 1
// still quoted
line 3\"

/// dangling doc comment at EOF";

        let stats = Styx.parse_from_str(source, &Config::default());
        assert_stats(&stats, 1, 4, 2);

        let empty = Styx.parse_from_str("", &Config::default());
        assert_stats(&empty, 0, 0, 0);
    }
}
