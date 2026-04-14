use std::{collections::BTreeMap, path::Path};

use arborist::{analyze_source, FunctionMetrics, Language as ArboristLanguage};

use crate::{
    fidelity::{rust_scope_map, RustScopeMap, Scope},
    language::Language,
    stats::Report,
};

/// Cyclomatic complexity information for a single Rust function or method.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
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
    fn record(&mut self, cyclomatic: u64) {
        self.functions += 1;
        self.total_cyclomatic += cyclomatic;
        self.max_cyclomatic = self.max_cyclomatic.max(cyclomatic);
        self.average_cyclomatic = self.total_cyclomatic as f64 / self.functions as f64;
    }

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
    pub fn is_empty(&self) -> bool {
        self.functions.is_empty()
    }

    fn from_metrics(
        path: &Path,
        scope_map: &RustScopeMap,
        functions: &[FunctionMetrics],
    ) -> Option<Self> {
        let mut report = Self::default();

        for function in functions {
            let scope = scope_map.scope_for_span(function.start_line, function.end_line);
            report
                .summary
                .entry(scope)
                .or_default()
                .record(function.cyclomatic);
            report.functions.push(FunctionComplexity {
                name: function.name.clone(),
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

    fn merge(&mut self, other: &Self) {
        for (scope, summary) in &other.summary {
            self.summary.entry(*scope).or_default().merge(summary);
        }

        self.functions.extend(other.functions.iter().cloned());
        self.sort_functions();
    }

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

/// Analyze a Rust source file for cyclomatic complexity.
#[must_use]
pub fn analyze_rust_complexity(path: &Path, source: &[u8]) -> Option<RustComplexityReport> {
    let source = String::from_utf8_lossy(source);
    let scope_map = rust_scope_map(path, source.as_bytes())?;
    let arborist_report = analyze_source(&source, ArboristLanguage::Rust).ok()?;

    RustComplexityReport::from_metrics(path, &scope_map, &arborist_report.functions)
}

/// Aggregate complexity from the reports contained in a language.
#[must_use]
pub fn aggregate_language_complexity(language: &Language) -> Option<RustComplexityReport> {
    aggregate_report_complexity(language.reports.iter())
}

/// Aggregate complexity from an iterator of reports.
#[must_use]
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
