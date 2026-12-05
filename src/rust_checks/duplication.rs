use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    path::PathBuf,
};

use dupes_core::grouper::DuplicateGroup as CoreDuplicateGroup;
use dupes_rust::parser::parse_source;
use serde::{Deserialize, Serialize};

use crate::{
    fidelity::{Scope, rust_scope_map},
    language::Language,
};

/// Configuration for Rust duplicate detection.
#[derive(Clone, Copy, Debug, PartialEq)]
// [spec:tokei:def:rust-checks.duplication-model]
pub struct DuplicationConfig {
    /// Minimum similarity for near-duplicate groups.
    pub similarity_threshold: f64,
    /// Minimum normalized AST node count for analyzed units.
    pub min_nodes: usize,
    /// Minimum source line count for analyzed units.
    pub min_lines: usize,
}

impl Default for DuplicationConfig {
    fn default() -> Self {
        Self {
            similarity_threshold: 0.8,
            min_nodes: 10,
            min_lines: 0,
        }
    }
}

/// Scope bucket for a duplicate group.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
// [spec:tokei:def:rust-checks.duplication-model]
pub enum DuplicateScope {
    /// All members are production code.
    Prod,
    /// All members are test code.
    Test,
    /// Members span both production and test code.
    Mixed,
}

impl fmt::Display for DuplicateScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Prod => f.write_str("Prod"),
            Self::Test => f.write_str("Test"),
            Self::Mixed => f.write_str("Mixed"),
        }
    }
}

/// Duplicate group kind.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
// [spec:tokei:def:rust-checks.duplication-model]
pub enum DuplicateKind {
    /// Exact duplicate group.
    Exact,
    /// Near-duplicate group.
    Near,
}

impl fmt::Display for DuplicateKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exact => f.write_str("Exact"),
            Self::Near => f.write_str("Near"),
        }
    }
}

/// A single member in a duplicate group.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
// [spec:tokei:def:rust-checks.duplication-model]
pub struct DuplicateMember {
    /// Member name.
    pub name: String,
    /// File path containing the member.
    pub path: PathBuf,
    /// Scope bucket for the member.
    pub scope: Scope,
    /// 1-based start line.
    pub start_line: usize,
    /// 1-based end line.
    pub end_line: usize,
}

/// A duplicate or near-duplicate code group.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
// [spec:tokei:def:rust-checks.duplication-model]
pub struct DuplicateGroup {
    /// Duplicate group kind.
    pub kind: DuplicateKind,
    /// Aggregate scope bucket for the group.
    pub scope: DuplicateScope,
    /// Sum of duplicated lines across all members.
    pub duplicated_lines: usize,
    /// Minimum similarity within the group for near duplicates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub similarity: Option<f64>,
    /// Members in the group.
    pub members: Vec<DuplicateMember>,
}

/// Summary statistics for a duplicate scope bucket.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
// [spec:tokei:def:rust-checks.duplication-model]
pub struct DuplicationSummary {
    /// Total duplicate groups in the bucket.
    pub groups: usize,
    /// Exact duplicate groups in the bucket.
    pub exact_groups: usize,
    /// Near-duplicate groups in the bucket.
    pub near_groups: usize,
    /// Sum of duplicated lines across the bucket.
    pub duplicated_lines: usize,
    /// Distinct files participating in the bucket.
    pub affected_files: usize,
}

/// Rust duplication analysis output.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
// [spec:tokei:def:rust-checks.duplication-model]
pub struct DuplicationReport {
    /// Per-scope summary statistics.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub summary: BTreeMap<DuplicateScope, DuplicationSummary>,
    /// Duplicate groups.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<DuplicateGroup>,
    /// Non-fatal warnings encountered while analyzing files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl DuplicationReport {
    /// Returns whether the report contains any duplicate groups.
    #[must_use]
    // [spec:tokei:def:rust-checks.duplication-model]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }
}

/// Analyze duplicate and near-duplicate Rust code units for a language bucket.
#[must_use]
// [spec:tokei:req:rust-checks.duplication-grouping]
// [spec:tokei:sem:rust-checks.duplication-scoping]
pub fn analyze_rust_duplication(
    language: &Language,
    config: DuplicationConfig,
) -> DuplicationReport {
    let mut units = Vec::new();
    let mut warnings = Vec::new();
    let mut scopes = BTreeMap::new();

    for report in &language.reports {
        let path = &report.name;
        let source = match fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) => {
                warnings.push(format!("Failed to read {}: {}", path.display(), error));
                continue;
            }
        };

        if let Some(scope_map) = rust_scope_map(path, source.as_bytes()) {
            scopes.insert(path.clone(), scope_map);
        }

        match parse_source(path, &source, config.min_nodes, config.min_lines) {
            Ok(mut file_units) => units.append(&mut file_units),
            Err(error) => warnings.push(error),
        }
    }

    let exact_groups = dupes_core::grouper::group_exact_duplicates(&units);
    let exact_fingerprints = exact_groups
        .iter()
        .map(|group| group.fingerprint)
        .collect::<Vec<_>>();
    let near_groups = dupes_core::grouper::find_near_duplicates(
        &units,
        config.similarity_threshold,
        &exact_fingerprints,
    );

    let mut groups = Vec::new();
    groups.extend(
        exact_groups
            .iter()
            .map(|group| build_group(group, DuplicateKind::Exact, &scopes)),
    );
    groups.extend(
        near_groups
            .iter()
            .map(|group| build_group(group, DuplicateKind::Near, &scopes)),
    );

    groups.sort_by(|left, right| {
        left.kind
            .cmp(&right.kind)
            .then_with(|| right.duplicated_lines.cmp(&left.duplicated_lines))
            .then_with(|| {
                right
                    .similarity
                    .partial_cmp(&left.similarity)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| left.members.len().cmp(&right.members.len()))
    });

    let mut file_sets: BTreeMap<DuplicateScope, BTreeSet<PathBuf>> = BTreeMap::new();
    let mut summary = BTreeMap::new();
    for group in &groups {
        let entry = summary
            .entry(group.scope)
            .or_insert_with(DuplicationSummary::default);
        entry.groups += 1;
        entry.duplicated_lines += group.duplicated_lines;
        match group.kind {
            DuplicateKind::Exact => entry.exact_groups += 1,
            DuplicateKind::Near => entry.near_groups += 1,
        }

        let files = file_sets.entry(group.scope).or_default();
        for member in &group.members {
            files.insert(member.path.clone());
        }
    }

    for (scope, files) in file_sets {
        if let Some(entry) = summary.get_mut(&scope) {
            entry.affected_files = files.len();
        }
    }

    DuplicationReport {
        summary,
        groups,
        warnings,
    }
}

// [spec:tokei:req:rust-checks.duplication-grouping]
// [spec:tokei:sem:rust-checks.duplication-scoping]
fn build_group(
    group: &CoreDuplicateGroup,
    kind: DuplicateKind,
    scopes: &BTreeMap<PathBuf, crate::fidelity::RustScopeMap>,
) -> DuplicateGroup {
    let mut members = group
        .members
        .iter()
        .map(|member| {
            let scope = scopes
                .get(&member.file)
                .map(|scope_map| scope_map.scope_for_span(member.line_start, member.line_end))
                .unwrap_or(Scope::Prod);

            DuplicateMember {
                name: member.name.clone(),
                path: member.file.clone(),
                scope,
                start_line: member.line_start,
                end_line: member.line_end,
            }
        })
        .collect::<Vec<_>>();

    members.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.start_line.cmp(&right.start_line))
            .then_with(|| left.name.cmp(&right.name))
    });

    let scope = if members.iter().all(|member| member.scope == Scope::Prod) {
        DuplicateScope::Prod
    } else if members.iter().all(|member| member.scope == Scope::Test) {
        DuplicateScope::Test
    } else {
        DuplicateScope::Mixed
    };

    DuplicateGroup {
        kind,
        scope,
        duplicated_lines: members
            .iter()
            .map(|member| member.end_line.saturating_sub(member.start_line) + 1)
            .sum(),
        similarity: (kind == DuplicateKind::Near).then_some(group.similarity),
        members,
    }
}
