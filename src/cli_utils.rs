use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    fmt,
    io::{self, Write},
    path::{Component, Path, PathBuf},
    process,
    str::FromStr,
};

use clap::crate_version;
use colored::Colorize;
use num_format::ToFormattedString;
use tabled::{
    builder::Builder,
    settings::{
        object::Columns,
        style::{HorizontalLine, Style},
        Alignment, Modify,
    },
};

use crate::input::Format;
use tokei::classify::{categorize_report, is_doc_language, CategoryBreakdown};
use tokei::{
    DuplicateKind, DuplicationReport, FidelityDepth, Language, LanguageType, Languages, Report,
    Sort,
};

const IDENT_INACCURATE: &str = "(!)";

pub fn crate_version() -> String {
    if Format::supported().is_empty() {
        format!(
            "{} compiled without serialization formats.",
            crate_version!()
        )
    } else {
        format!(
            "{} compiled with serialization support: {}",
            crate_version!(),
            Format::supported().join(", ")
        )
    }
}

pub fn setup_logger(verbose_option: u64) {
    use log::LevelFilter;

    let mut builder = env_logger::Builder::new();

    let filter_level = match verbose_option {
        1 => LevelFilter::Warn,
        2 => LevelFilter::Debug,
        3 => LevelFilter::Trace,
        _ => LevelFilter::Error,
    };

    builder.filter(None, filter_level);
    builder.init();
}

pub fn parse_or_exit<T>(s: impl AsRef<str>) -> T
where
    T: FromStr,
    T::Err: fmt::Display,
{
    T::from_str(s.as_ref()).unwrap_or_else(|e| {
        eprintln!("Error:\n{}", e);
        process::exit(1);
    })
}

// [spec:tokei:def:cli]
// [spec:tokei:def:cli.formatting]
#[non_exhaustive]
#[derive(Debug, Copy, Clone)]
pub enum NumberFormatStyle {
    // 1234 (Default)
    Plain,
    // 1,234
    Commas,
    // 1.234
    Dots,
    // 1_234
    Underscores,
}

impl Default for NumberFormatStyle {
    fn default() -> Self {
        Self::Plain
    }
}

impl FromStr for NumberFormatStyle {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "plain" => Ok(Self::Plain),
            "commas" => Ok(Self::Commas),
            "dots" => Ok(Self::Dots),
            "underscores" => Ok(Self::Underscores),
            _ => Err(format!(
                "Expected 'plain', 'commas', 'underscores', or 'dots' for num-format, but got '{}'",
                s
            )),
        }
    }
}

impl NumberFormatStyle {
    fn separator(self) -> &'static str {
        match self {
            Self::Plain => "",
            Self::Commas => ",",
            Self::Dots => ".",
            Self::Underscores => "_",
        }
    }

    // [spec:tokei:def:cli.formatting]
    pub fn get_format(self) -> Result<num_format::CustomFormat, num_format::Error> {
        num_format::CustomFormat::builder()
            .grouping(num_format::Grouping::Standard)
            .separator(self.separator())
            .build()
    }
}

/// The terminal tree depth to render.
// [spec:tokei:def:cli]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TerminalDepth {
    /// Choose a sensible depth based on the number of discovered files.
    Auto,
    /// Limit the rendered tree to a number of path components below the root.
    Levels(usize),
    /// Render all the way to file leaves.
    File,
}

impl Default for TerminalDepth {
    fn default() -> Self {
        Self::Auto
    }
}

// [spec:tokei:req:cli.tree-view]
impl FromStr for TerminalDepth {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.eq_ignore_ascii_case("auto") {
            Ok(Self::Auto)
        } else if s.eq_ignore_ascii_case("file") {
            Ok(Self::File)
        } else {
            s.parse::<usize>()
                .map(Self::Levels)
                .map_err(|_| format!("Unsupported depth: {}", s))
        }
    }
}

// [spec:tokei:req:cli.tree-view]
impl From<FidelityDepth> for TerminalDepth {
    fn from(value: FidelityDepth) -> Self {
        match value {
            FidelityDepth::Levels(levels) => Self::Levels(levels),
            FidelityDepth::File => Self::File,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ResolvedDepth {
    Levels(usize),
    File,
}

impl TerminalDepth {
    // [spec:tokei:req:cli.tree-view]
    fn resolve(self, files: usize) -> ResolvedDepth {
        match self {
            Self::Auto => {
                if files <= 50 {
                    ResolvedDepth::Levels(3)
                } else if files <= 500 {
                    ResolvedDepth::Levels(2)
                } else {
                    ResolvedDepth::Levels(1)
                }
            }
            Self::Levels(levels) => ResolvedDepth::Levels(levels),
            Self::File => ResolvedDepth::File,
        }
    }
}

// ---------------------------------------------------------------------------
// Printer
// ---------------------------------------------------------------------------

// [spec:tokei:def:cli]
pub struct Printer<W> {
    writer: W,
    depth: TerminalDepth,
    compact: bool,
    sort: Option<Sort>,
    sort_reverse: bool,
    number_format: num_format::CustomFormat,
}

impl<W> Printer<W> {
    pub fn new(
        _columns: usize,
        depth: TerminalDepth,
        compact: bool,
        sort: Option<Sort>,
        sort_reverse: bool,
        writer: W,
        number_format: num_format::CustomFormat,
    ) -> Self {
        Self {
            writer,
            depth,
            compact,
            sort,
            sort_reverse,
            number_format,
        }
    }
}

impl<W: Write> Printer<W> {
    // [spec:tokei:req:cli.tree-view]
    pub fn print_inaccuracy_warning(&mut self) -> io::Result<()> {
        writeln!(
            self.writer,
            "Note: results can be inaccurate for languages marked with '{}'",
            IDENT_INACCURATE,
        )
    }

    // [spec:tokei:req:cli.tree-view]
    pub fn print_tree(
        &mut self,
        inputs: &[&str],
        languages: &Languages,
        duplication: Option<&DuplicationReport>,
    ) -> io::Result<()> {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let roots = build_render_roots(inputs, languages, duplication, &cwd);
        let total = roots
            .iter()
            .fold(TreeMetrics::default(), |mut total, root| {
                total.merge(&root.metrics);
                total
            });
        let depth = self.depth.resolve(total.files);
        let single_root = roots.len() == 1;

        if let Some(duplication) = duplication {
            for warning in &duplication.warnings {
                writeln!(self.writer, "warning: {}", warning)?;
            }
        }

        // -- Collect all rows into a builder ---------------------------------
        let mut builder = Builder::default();
        let mut row_count: usize = 0;

        // Language summary (first section)
        builder.push_record(header_row(" Language"));
        row_count += 1;

        self.push_language_rows(&mut builder, &mut row_count, languages);

        // Tree detail (second section)
        let tree_header_row = row_count;
        builder.push_record(header_row(""));
        row_count += 1;

        for root in roots.iter() {
            self.push_tree_rows(
                &mut builder,
                &mut row_count,
                root,
                "",
                single_root,
                Some(depth),
            );
        }

        // Total row
        let total_row = row_count;
        builder.push_record([
            format!(" {}", "Total".bold().blue()),
            self.fmt(total.files).blue().to_string(),
            self.fmt(total.lines).blue().to_string(),
            self.fmt(total.categories.code).blue().to_string(),
            self.fmt(total.categories.tests).blue().to_string(),
            self.fmt(total.categories.docs).blue().to_string(),
        ]);

        // -- Build and render the table --------------------------------------
        // [spec:tokei:req:cli.summary-table]
        let mut table = builder.build();
        table
            .with(Style::empty().top('━').bottom('━').horizontals([
                (1, HorizontalLine::new('━')),
                (tree_header_row, HorizontalLine::new('━')),
                (tree_header_row + 1, HorizontalLine::new('━')),
                (total_row, HorizontalLine::new('━')),
            ]))
            .with(Modify::new(Columns::new(1..)).with(Alignment::right()));

        write!(self.writer, "{table}")?;
        writeln!(self.writer)?;

        Ok(())
    }

    // [spec:tokei:req:cli.tree-view]
    fn push_tree_rows(
        &self,
        builder: &mut Builder,
        row_count: &mut usize,
        node: &RenderNode,
        prefix: &str,
        single_root: bool,
        depth: Option<ResolvedDepth>,
    ) {
        let colored_label = match node.kind {
            NodeKind::Directory => format!("{}", node.label.bold().magenta()),
            NodeKind::File => node.label.clone(),
        };

        // Badges: files get their language; directories get all languages in prevalence order.
        // [spec:tokei:def:cli.formatting]
        let badges = if self.compact {
            String::new()
        } else {
            match node.kind {
                NodeKind::File => node
                    .metrics
                    .languages
                    .keys()
                    .next()
                    .map(|l| format!(" {}", lang_badge(*l)))
                    .unwrap_or_default(),
                NodeKind::Directory => {
                    let is_root = prefix.is_empty() && single_root;
                    if is_root || node.metrics.languages.len() <= 1 {
                        String::new()
                    } else {
                        let mut entries: Vec<_> = node.metrics.languages.iter().collect();
                        entries.sort_by(|a, b| b.1.code.cmp(&a.1.code));
                        let tags: Vec<String> =
                            entries.iter().map(|(l, _)| lang_badge(**l)).collect();
                        format!(" {}", tags.join(" "))
                    }
                }
            }
        };

        let path_cell = format!(" {prefix}{colored_label}{badges}");

        let (files_cell, lines_cell, code_cell, tests_cell, docs_cell) =
            if node.kind == NodeKind::Directory {
                (
                    self.fmt(node.metrics.files).bold().to_string(),
                    self.fmt(node.metrics.lines).bold().to_string(),
                    self.fmt(node.metrics.categories.code).bold().to_string(),
                    self.fmt(node.metrics.categories.tests).bold().to_string(),
                    self.fmt(node.metrics.categories.docs).bold().to_string(),
                )
            } else {
                (
                    String::new(),
                    self.fmt(node.metrics.lines),
                    self.fmt(node.metrics.categories.code),
                    self.fmt(node.metrics.categories.tests),
                    self.fmt(node.metrics.categories.docs),
                )
            };

        builder.push_record([
            path_cell, files_cell, lines_cell, code_cell, tests_cell, docs_cell,
        ]);
        *row_count += 1;

        // Complexity — shown when --complexity enabled (data present).
        if node.kind == NodeKind::Directory && !self.compact {
            if node.metrics.complexity.functions > 0 {
                let child_prefix = format!("{prefix}  ");
                let c = &node.metrics.complexity;
                let summary = format!(
                    "{} fns · avg cc {:.1} · max cc {}",
                    self.fmt(c.functions),
                    c.average(),
                    c.max_cyclomatic,
                );
                builder.push_record([
                    format!(" {child_prefix}{}", summary.dimmed()),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ]);
                *row_count += 1;
            }
        }

        // Recurse into children
        let next_depth = match depth {
            Some(ResolvedDepth::Levels(0)) => return,
            Some(ResolvedDepth::Levels(levels)) => Some(ResolvedDepth::Levels(levels - 1)),
            Some(ResolvedDepth::File) => Some(ResolvedDepth::File),
            None => return,
        };

        if node.children.is_empty() {
            return;
        }

        let child_prefix = format!("{prefix}  ");

        let children = self.sorted_children(&node.children);
        for child in children {
            self.push_tree_rows(builder, row_count, child, &child_prefix, false, next_depth);
        }
    }

    // [spec:tokei:req:cli.summary-table]
    fn push_language_rows(
        &self,
        builder: &mut Builder,
        row_count: &mut usize,
        languages: &Languages,
    ) {
        let (simple, with_children): (Vec<_>, Vec<_>) = languages
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .partition(|(_, l)| self.compact || l.children.is_empty());

        for groups in &[&simple, &with_children] {
            for &(name, language) in *groups {
                let has_children = !(self.compact || language.children.is_empty());

                let label = if language.inaccurate {
                    format!(" {} {}", name.name().bold().magenta(), IDENT_INACCURATE)
                } else {
                    format!(" {}", name.name().bold().magenta())
                };

                let mut cat = CategoryBreakdown::default();
                for report in &language.reports {
                    let summary = report.stats.summarise();
                    cat.merge(&categorize_report(
                        &report.name,
                        *name,
                        summary.code,
                        summary.comments,
                    ));
                }

                builder.push_record([
                    label,
                    self.fmt(language.reports.len()),
                    self.fmt(language.lines()),
                    self.fmt(cat.code),
                    self.fmt(cat.tests),
                    self.fmt(cat.docs),
                ]);
                *row_count += 1;

                if has_children {
                    self.push_language_children(builder, row_count, language, &cat);
                }
            }
        }
    }

    // [spec:tokei:req:cli.summary-table]
    fn push_language_children(
        &self,
        builder: &mut Builder,
        row_count: &mut usize,
        parent: &Language,
        parent_cat: &CategoryBreakdown,
    ) {
        let mut total_cat = parent_cat.clone();

        for (child_type, reports) in &parent.children {
            if reports.is_empty() {
                continue;
            }

            let mut code = 0;
            let mut comments = 0;
            let mut blanks = 0;
            for stats in reports.iter().map(|r| r.stats.summarise()) {
                code += stats.code;
                comments += stats.comments;
                blanks += stats.blanks;
            }

            let mut cat = CategoryBreakdown::default();
            if is_doc_language(*child_type) {
                cat.docs += code + comments;
            } else {
                cat.code += code;
                cat.docs += comments;
            }
            total_cat.merge(&cat);

            builder.push_record([
                format!(" ├─ {child_type}"),
                self.fmt(reports.len()),
                self.fmt(code + comments + blanks),
                self.fmt(cat.code),
                self.fmt(cat.tests),
                self.fmt(cat.docs),
            ]);
            *row_count += 1;
        }

        let summary = parent.summarise();
        builder.push_record([
            " (Total)".to_string(),
            String::new(),
            self.fmt(summary.lines()),
            self.fmt(total_cat.code),
            self.fmt(total_cat.tests),
            self.fmt(total_cat.docs),
        ]);
        *row_count += 1;
    }

    fn sorted_children<'a>(
        &self,
        children: &'a BTreeMap<String, RenderNode>,
    ) -> Vec<&'a RenderNode> {
        let mut nodes = children.values().collect::<Vec<_>>();
        nodes.sort_by(|left, right| self.compare_nodes(left, right));
        nodes
    }

    // [spec:tokei:req:cli.summary-table]
    fn compare_nodes(&self, left: &RenderNode, right: &RenderNode) -> Ordering {
        let kind_cmp = match (left.kind, right.kind) {
            (NodeKind::Directory, NodeKind::File) => Ordering::Less,
            (NodeKind::File, NodeKind::Directory) => Ordering::Greater,
            _ => Ordering::Equal,
        };
        if kind_cmp != Ordering::Equal {
            return kind_cmp;
        }

        if let Some(sort) = self.sort {
            let metric_cmp = match sort {
                Sort::Blanks => right.metrics.blanks.cmp(&left.metrics.blanks),
                Sort::Comments => right.metrics.comments.cmp(&left.metrics.comments),
                Sort::Code => right.metrics.code.cmp(&left.metrics.code),
                Sort::Files => right.metrics.files.cmp(&left.metrics.files),
                Sort::Lines => right.metrics.lines.cmp(&left.metrics.lines),
            };
            let metric_cmp = if self.sort_reverse {
                metric_cmp.reverse()
            } else {
                metric_cmp
            };
            if metric_cmp != Ordering::Equal {
                return metric_cmp;
            }
        }

        left.label.cmp(&right.label)
    }

    // [spec:tokei:def:cli.formatting]
    fn fmt(&self, value: usize) -> String {
        if value == 0 {
            "-".dimmed().to_string()
        } else {
            value.to_formatted_string(&self.number_format)
        }
    }
}

/// Returns a GitHub-style colored badge for a language type.
// [spec:tokei:def:cli.formatting]
fn lang_badge(lang: LanguageType) -> String {
    let name = lang.name();
    // GitHub linguist colors (bg_r, bg_g, bg_b, fg_r, fg_g, fg_b).
    let (br, bg, bb, fr, fg, fb) = match name {
        "Rust" => (0xDE, 0xA5, 0x84, 0, 0, 0),
        "Python" => (0x35, 0x72, 0xA5, 255, 255, 255),
        "JavaScript" => (0xF1, 0xE0, 0x5A, 0, 0, 0),
        "TypeScript" | "TSX" => (0x31, 0x78, 0xC6, 255, 255, 255),
        "HTML" => (0xE3, 0x4C, 0x26, 255, 255, 255),
        "CSS" => (0x56, 0x3D, 0x7C, 255, 255, 255),
        "Markdown" => (0x08, 0x3F, 0xA1, 255, 255, 255),
        "JSON" | "JSON5" => (0x29, 0x29, 0x29, 255, 255, 255),
        "TOML" => (0x9C, 0x42, 0x21, 255, 255, 255),
        "YAML" => (0xCB, 0x17, 0x1E, 255, 255, 255),
        "Shell" | "Bash" | "Zsh" | "Fish" => (0x89, 0xE0, 0x51, 0, 0, 0),
        "Ruby" => (0x70, 0x15, 0x16, 255, 255, 255),
        "Go" => (0x00, 0xAD, 0xD8, 0, 0, 0),
        "Java" => (0xB0, 0x72, 0x19, 255, 255, 255),
        "Kotlin" => (0xA9, 0x7B, 0xFF, 0, 0, 0),
        "Swift" => (0xF0, 0x52, 0x38, 255, 255, 255),
        "C" => (0x55, 0x55, 0x55, 255, 255, 255),
        "C++" => (0xF3, 0x4B, 0x7D, 255, 255, 255),
        "C#" => (0x17, 0x8E, 0x00, 255, 255, 255),
        "Dart" => (0x00, 0xB4, 0xAB, 255, 255, 255),
        "Lua" => (0x00, 0x00, 0x80, 255, 255, 255),
        "PHP" => (0x47, 0x78, 0x93, 255, 255, 255),
        "Perl" => (0x02, 0x98, 0xC3, 255, 255, 255),
        "R" => (0x19, 0x8C, 0xE7, 255, 255, 255),
        "Scala" => (0xC2, 0x2D, 0x40, 255, 255, 255),
        "Haskell" => (0x5E, 0x51, 0x86, 255, 255, 255),
        "Elixir" => (0x6E, 0x40, 0x93, 255, 255, 255),
        "Erlang" => (0xB8, 0x36, 0x98, 255, 255, 255),
        "Zig" => (0xEC, 0x91, 0x5C, 0, 0, 0),
        "Nix" => (0x7E, 0xB8, 0xDA, 0, 0, 0),
        "SQL" => (0xE3, 0x8C, 0x00, 0, 0, 0),
        "Dockerfile" => (0x38, 0x4D, 0x54, 255, 255, 255),
        "Makefile" | "CMake" => (0x42, 0x7B, 0x19, 255, 255, 255),
        _ => (0x58, 0x58, 0x58, 255, 255, 255),
    };
    format!("{}", name.truecolor(fr, fg, fb).on_truecolor(br, bg, bb))
}

// [spec:tokei:req:cli.summary-table]
fn header_row(label: &str) -> [String; 6] {
    [
        format!("{}", label.bold().blue()),
        "Files".bold().blue().to_string(),
        "Lines".bold().blue().to_string(),
        "Code".bold().blue().to_string(),
        "Tests".bold().blue().to_string(),
        "Docs".bold().blue().to_string(),
    ]
}

// ---------------------------------------------------------------------------
// Tree data structures
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NodeKind {
    Directory,
    File,
}

#[derive(Clone, Debug, Default)]
struct LanguageStats {
    files: usize,
    lines: usize,
    code: usize,
    comments: usize,
    blanks: usize,
}

impl LanguageStats {
    fn merge(&mut self, other: &Self) {
        self.files += other.files;
        self.lines += other.lines;
        self.code += other.code;
        self.comments += other.comments;
        self.blanks += other.blanks;
    }
}

#[derive(Clone, Debug, Default)]
struct EmbeddedStats {
    code: usize,
    comments: usize,
}

#[derive(Clone, Debug, Default)]
struct ComplexityTotals {
    functions: usize,
    total_cyclomatic: u64,
    max_cyclomatic: u64,
}

impl ComplexityTotals {
    fn average(&self) -> f64 {
        if self.functions == 0 {
            0.0
        } else {
            self.total_cyclomatic as f64 / self.functions as f64
        }
    }

    fn merge(&mut self, other: &Self) {
        self.functions += other.functions;
        self.total_cyclomatic += other.total_cyclomatic;
        self.max_cyclomatic = self.max_cyclomatic.max(other.max_cyclomatic);
    }
}

#[derive(Clone, Debug, Default)]
struct DuplicationTotals {
    exact_group_ids: BTreeSet<usize>,
    near_group_ids: BTreeSet<usize>,
    exact_lines: usize,
    near_lines: usize,
}

impl DuplicationTotals {
    fn merge(&mut self, other: &Self) {
        self.exact_group_ids
            .extend(other.exact_group_ids.iter().copied());
        self.near_group_ids
            .extend(other.near_group_ids.iter().copied());
        self.exact_lines += other.exact_lines;
        self.near_lines += other.near_lines;
    }
}

#[derive(Clone, Debug, Default)]
struct TreeMetrics {
    files: usize,
    lines: usize,
    code: usize,
    comments: usize,
    blanks: usize,
    languages: BTreeMap<LanguageType, LanguageStats>,
    embedded: BTreeMap<LanguageType, EmbeddedStats>,
    categories: CategoryBreakdown,
    complexity: ComplexityTotals,
    duplication: DuplicationTotals,
}

impl TreeMetrics {
    fn merge(&mut self, other: &Self) {
        self.files += other.files;
        self.lines += other.lines;
        self.code += other.code;
        self.comments += other.comments;
        self.blanks += other.blanks;

        for (language, stats) in &other.languages {
            self.languages.entry(*language).or_default().merge(stats);
        }

        for (language, stats) in &other.embedded {
            let entry = self.embedded.entry(*language).or_default();
            entry.code += stats.code;
            entry.comments += stats.comments;
        }

        self.categories.merge(&other.categories);
        self.complexity.merge(&other.complexity);
        self.duplication.merge(&other.duplication);
    }
}

#[derive(Clone, Debug)]
struct RenderNode {
    label: String,
    kind: NodeKind,
    metrics: TreeMetrics,
    children: BTreeMap<String, RenderNode>,
}

impl RenderNode {
    fn new(label: String, kind: NodeKind) -> Self {
        Self {
            label,
            kind,
            metrics: TreeMetrics::default(),
            children: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug)]
struct RootSpec {
    normalized: PathBuf,
    kind: NodeKind,
}

// ---------------------------------------------------------------------------
// Tree building
// ---------------------------------------------------------------------------

// [spec:tokei:req:cli.tree-view]
fn build_render_roots(
    inputs: &[&str],
    languages: &Languages,
    duplication: Option<&DuplicationReport>,
    cwd: &Path,
) -> Vec<RenderNode> {
    let mut roots = Vec::new();
    let mut specs = Vec::new();

    for input in inputs {
        let input_path = PathBuf::from(input);
        let normalized = normalize_path(cwd, &input_path);
        let kind = std::fs::metadata(&input_path)
            .map(|metadata| {
                if metadata.is_file() {
                    NodeKind::File
                } else {
                    NodeKind::Directory
                }
            })
            .unwrap_or(NodeKind::Directory);

        roots.push(RenderNode::new((*input).to_string(), kind));
        specs.push(RootSpec { normalized, kind });
    }

    let duplication_by_file = duplication
        .map(|report| build_duplication_index(report, cwd))
        .unwrap_or_default();

    for (language_type, language) in languages {
        for report in &language.reports {
            let report_path = normalize_path(cwd, &report.name);
            let Some(root_index) = match_root(&report_path, &specs) else {
                continue;
            };
            let metrics = report_metrics(
                *language_type,
                report,
                duplication_by_file.get(&report_path),
            );
            insert_report(
                &mut roots[root_index],
                &specs[root_index],
                &report_path,
                metrics,
            );
        }
    }

    roots
}

fn build_duplication_index(
    report: &DuplicationReport,
    cwd: &Path,
) -> BTreeMap<PathBuf, DuplicationTotals> {
    let mut index = BTreeMap::new();

    for (group_index, group) in report.groups.iter().enumerate() {
        for member in &group.members {
            let entry = index
                .entry(normalize_path(cwd, &member.path))
                .or_insert_with(DuplicationTotals::default);
            let lines = member.end_line.saturating_sub(member.start_line) + 1;

            match group.kind {
                DuplicateKind::Exact => {
                    entry.exact_group_ids.insert(group_index);
                    entry.exact_lines += lines;
                }
                DuplicateKind::Near => {
                    entry.near_group_ids.insert(group_index);
                    entry.near_lines += lines;
                }
            }
        }
    }

    index
}

// [spec:tokei:req:cli.tree-view]
fn match_root(report_path: &Path, specs: &[RootSpec]) -> Option<usize> {
    specs
        .iter()
        .enumerate()
        .filter_map(|(index, spec)| {
            let matches = match spec.kind {
                NodeKind::File => report_path == spec.normalized,
                NodeKind::Directory => report_path.starts_with(&spec.normalized),
            };
            matches.then_some((index, spec.normalized.components().count()))
        })
        .max_by_key(|(_, length)| *length)
        .map(|(index, _)| index)
}

// [spec:tokei:req:cli.tree-view]
fn insert_report(root: &mut RenderNode, spec: &RootSpec, report_path: &Path, metrics: TreeMetrics) {
    root.metrics.merge(&metrics);

    if spec.kind == NodeKind::File {
        return;
    }

    let mut node = root;
    let components = report_path
        .strip_prefix(&spec.normalized)
        .ok()
        .into_iter()
        .flat_map(Path::components)
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();

    for (index, component) in components.iter().enumerate() {
        let kind = if index + 1 == components.len() {
            NodeKind::File
        } else {
            NodeKind::Directory
        };
        node = node
            .children
            .entry(component.clone())
            .or_insert_with(|| RenderNode::new(component.clone(), kind));
        node.metrics.merge(&metrics);
    }
}

// [spec:tokei:req:cli.tree-view]
fn report_metrics(
    language: LanguageType,
    report: &Report,
    duplication: Option<&DuplicationTotals>,
) -> TreeMetrics {
    let summary = report.stats.summarise();
    let mut metrics = TreeMetrics {
        files: 1,
        lines: summary.lines(),
        code: summary.code,
        comments: summary.comments,
        blanks: summary.blanks,
        ..TreeMetrics::default()
    };
    metrics.languages.insert(
        language,
        LanguageStats {
            files: 1,
            lines: summary.lines(),
            code: summary.code,
            comments: summary.comments,
            blanks: summary.blanks,
        },
    );

    for (embedded_language, stats) in &report.stats.blobs {
        let summary = stats.summarise();
        metrics.embedded.insert(
            *embedded_language,
            EmbeddedStats {
                code: summary.code,
                comments: summary.comments,
            },
        );
    }

    metrics.categories.merge(&categorize_report(
        &report.name,
        language,
        summary.code,
        summary.comments,
    ));

    if let Some(complexity) = &report.complexity {
        for summary in complexity.summary.values() {
            metrics.complexity.functions += summary.functions;
            metrics.complexity.total_cyclomatic += summary.total_cyclomatic;
            metrics.complexity.max_cyclomatic = metrics
                .complexity
                .max_cyclomatic
                .max(summary.max_cyclomatic);
        }
    }

    if let Some(duplication) = duplication {
        metrics.duplication.merge(duplication);
    }

    metrics
}

// [spec:tokei:req:cli.tree-view]
fn normalize_path(cwd: &Path, path: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };

    let mut normalized = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }

    normalized
}
