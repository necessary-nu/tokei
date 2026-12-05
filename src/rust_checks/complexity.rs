use std::{collections::BTreeMap, path::Path};

use ntreesitter_runtime::Node;
use serde::{Deserialize, Serialize};

use crate::{
    LanguageType,
    fidelity::{RustScopeMap, Scope, rust_scope_map},
    language::Language,
    stats::Report,
    syntax_tree::parse_tree,
};

/// Cyclomatic complexity information for a single Rust function or method.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
// [spec:tokei:def:rust-checks.complexity-model]
pub struct FunctionComplexity {
    /// Function or method name.
    pub name: String,
    /// File path containing the function.
    pub path: std::path::PathBuf,
    /// Scope bucket for the function.
    pub scope: Scope,
    /// 1-based start line.
    pub start_line: usize,
    /// 1-based end line.
    pub end_line: usize,
    /// Cyclomatic complexity score.
    pub cyclomatic: u64,
}

/// Summary statistics for a Rust complexity scope bucket.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
// [spec:tokei:def:rust-checks.complexity-model]
pub struct ComplexitySummary {
    /// Number of functions in the bucket.
    pub functions: usize,
    /// Sum of cyclomatic scores.
    pub total_cyclomatic: u64,
    /// Average cyclomatic score.
    pub average_cyclomatic: f64,
    /// Maximum cyclomatic score.
    pub max_cyclomatic: u64,
}

impl ComplexitySummary {
    // [spec:tokei:req:rust-checks.complexity-aggregation]
    fn record(&mut self, cyclomatic: u64) {
        self.functions += 1;
        self.total_cyclomatic += cyclomatic;
        self.max_cyclomatic = self.max_cyclomatic.max(cyclomatic);
        self.average_cyclomatic = self.total_cyclomatic as f64 / self.functions as f64;
    }

    // [spec:tokei:req:rust-checks.complexity-aggregation]
    fn merge(&mut self, other: &Self) {
        if other.functions == 0 {
            return;
        }

        self.functions += other.functions;
        self.total_cyclomatic += other.total_cyclomatic;
        self.max_cyclomatic = self.max_cyclomatic.max(other.max_cyclomatic);
        self.average_cyclomatic = self.total_cyclomatic as f64 / self.functions as f64;
    }
}

/// Cyclomatic complexity details for a Rust file or aggregate.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
// [spec:tokei:def:rust-checks.complexity-model]
pub struct RustComplexityReport {
    /// Per-scope summary statistics.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub summary: BTreeMap<Scope, ComplexitySummary>,
    /// Individual functions and methods.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub functions: Vec<FunctionComplexity>,
}

impl RustComplexityReport {
    /// Returns whether the report contains any functions.
    #[must_use]
    // [spec:tokei:def:rust-checks.complexity-model]
    pub fn is_empty(&self) -> bool {
        self.functions.is_empty()
    }

    // [spec:tokei:req:rust-checks.complexity-scoring]
    fn from_tree(
        path: &Path,
        scope_map: &RustScopeMap,
        root: Node<'_>,
        source: &[u8],
    ) -> Option<Self> {
        let mut report = Self::default();
        let mut functions = Vec::new();
        collect_rust_functions(root, source, &mut functions);

        for function in functions {
            let scope = scope_map.scope_for_span(function.start_line, function.end_line);
            report
                .summary
                .entry(scope)
                .or_default()
                .record(function.cyclomatic);
            report.functions.push(FunctionComplexity {
                name: function.name,
                path: path.to_path_buf(),
                scope,
                start_line: function.start_line,
                end_line: function.end_line,
                cyclomatic: function.cyclomatic,
            });
        }

        report.sort_functions();

        (!report.is_empty()).then_some(report)
    }

    // [spec:tokei:req:rust-checks.complexity-aggregation]
    fn merge(&mut self, other: &Self) {
        for (scope, summary) in &other.summary {
            self.summary.entry(*scope).or_default().merge(summary);
        }

        self.functions.extend(other.functions.iter().cloned());
        self.sort_functions();
    }

    // [spec:tokei:req:rust-checks.complexity-aggregation]
    fn sort_functions(&mut self) {
        self.functions.sort_by(|left, right| {
            right
                .cyclomatic
                .cmp(&left.cyclomatic)
                .then_with(|| left.path.cmp(&right.path))
                .then_with(|| left.start_line.cmp(&right.start_line))
                .then_with(|| left.name.cmp(&right.name))
        });
    }
}

struct RustFunctionMetric {
    name: String,
    start_line: usize,
    end_line: usize,
    cyclomatic: u64,
}

// [spec:tokei:req:rust-checks.complexity-scoring]
fn collect_rust_functions(node: Node<'_>, source: &[u8], functions: &mut Vec<RustFunctionMetric>) {
    if node.kind() == "function_item" {
        if let Some(name) = node
            .child_by_field_name("name")
            .and_then(|name| name.utf8_text(source).ok())
        {
            functions.push(RustFunctionMetric {
                name: name.to_owned(),
                start_line: node.start_position().row + 1,
                end_line: node.end_position().row + 1,
                cyclomatic: rust_cyclomatic(node),
            });
            return;
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_rust_functions(child, source, functions);
    }
}

// [spec:tokei:req:rust-checks.complexity-scoring]
fn rust_cyclomatic(function: Node<'_>) -> u64 {
    let mut complexity = 1;
    count_rust_decisions(function, &mut complexity);
    complexity
}

// [spec:tokei:req:rust-checks.complexity-scoring]
fn count_rust_decisions(node: Node<'_>, complexity: &mut u64) {
    if matches!(
        node.kind(),
        "if_expression"
            | "for_expression"
            | "while_expression"
            | "loop_expression"
            | "match_arm"
            | "&&"
            | "||"
    ) {
        *complexity += 1;
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        count_rust_decisions(child, complexity);
    }
}

/// Analyze a Rust source file for cyclomatic complexity.
#[must_use]
// [spec:tokei:req:rust-checks.complexity-scoring]
pub fn analyze_rust_complexity(path: &Path, source: &[u8]) -> Option<RustComplexityReport> {
    let scope_map = rust_scope_map(path, source)?;
    let tree = parse_tree(LanguageType::Rust, source)?;

    RustComplexityReport::from_tree(path, &scope_map, tree.root_node(), source)
}

/// Aggregate complexity from the reports contained in a language.
#[must_use]
// [spec:tokei:req:rust-checks.complexity-aggregation]
pub fn aggregate_language_complexity(language: &Language) -> Option<RustComplexityReport> {
    aggregate_report_complexity(language.reports.iter())
}

/// Aggregate complexity from an iterator of reports.
#[must_use]
// [spec:tokei:req:rust-checks.complexity-aggregation]
pub fn aggregate_report_complexity<'a, I>(reports: I) -> Option<RustComplexityReport>
where
    I: IntoIterator<Item = &'a Report>,
{
    let mut iter = reports
        .into_iter()
        .filter_map(|report| report.complexity.as_ref());
    let first = iter.next()?.clone();
    let mut aggregate = first;

    for complexity in iter {
        aggregate.merge(complexity);
    }

    Some(aggregate)
}
