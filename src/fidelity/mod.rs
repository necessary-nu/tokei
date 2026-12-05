use std::{
    collections::BTreeMap,
    fmt,
    path::{Component, Path},
    str::FromStr,
};

use serde::{Deserialize, Serialize};

use crate::{Language, Report};

mod ntreesitter;

pub(crate) use self::ntreesitter::{RustScopeMap, classify_report, rust_scope_map};

#[derive(Clone, Copy, Debug)]
// [spec:tokei:def:fidelity]
pub(crate) struct CodeLineMetric {
    pub(crate) line_index: usize,
    pub(crate) first_code_byte: usize,
}

/// The fidelity mode used for AST-aware reporting.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
// [spec:tokei:def:fidelity]
pub enum FidelityMode {
    /// Distinguish production and test code.
    Tests,
    /// Distinguish production/test code and coarse semantic buckets.
    Semantic,
}

impl fmt::Display for FidelityMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tests => f.write_str("tests"),
            Self::Semantic => f.write_str("semantic"),
        }
    }
}

impl FromStr for FidelityMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "tests" => Ok(Self::Tests),
            "semantic" => Ok(Self::Semantic),
            value => Err(format!("Unsupported fidelity option: {}", value)),
        }
    }
}

/// The maximum path depth to render for fidelity trees.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
// [spec:tokei:def:fidelity]
pub enum FidelityDepth {
    /// Limit rendered path segments to the given number of components.
    Levels(usize),
    /// Render path segments down to individual files.
    File,
}

impl Default for FidelityDepth {
    fn default() -> Self {
        Self::Levels(0)
    }
}

impl FromStr for FidelityDepth {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.eq_ignore_ascii_case("file") {
            Ok(Self::File)
        } else {
            s.parse::<usize>()
                .map(Self::Levels)
                .map_err(|_| format!("Unsupported fidelity depth: {}", s))
        }
    }
}

/// The scope a line of code belongs to.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
// [spec:tokei:def:fidelity]
pub enum Scope {
    /// Production code.
    Prod,
    /// Test code.
    Test,
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Prod => f.write_str("Prod"),
            Self::Test => f.write_str("Test"),
        }
    }
}

/// The coarse semantic bucket a line of code belongs to.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
// [spec:tokei:def:fidelity]
pub enum SemanticKind {
    /// Import and include-like lines.
    Imports,
    /// Declarations such as functions, types, and modules.
    Declarations,
    /// Executable statements and expressions.
    Executable,
    /// Attributes, decorators, annotations, and unclassified syntax.
    Misc,
}

impl fmt::Display for SemanticKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Imports => f.write_str("Imports"),
            Self::Declarations => f.write_str("Declarations"),
            Self::Executable => f.write_str("Executable"),
            Self::Misc => f.write_str("Misc"),
        }
    }
}

/// A fidelity tree for a file, language, or total aggregate.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
// [spec:tokei:def:fidelity]
pub struct FidelityTree {
    /// The fidelity mode represented by this tree.
    pub mode: FidelityMode,
    /// The scope subtrees contained in this tree.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub scopes: BTreeMap<Scope, ScopeTree>,
}

impl FidelityTree {
    /// Create an empty fidelity tree.
    #[must_use]
    pub fn new(mode: FidelityMode) -> Self {
        Self {
            mode,
            scopes: BTreeMap::new(),
        }
    }

    /// Returns the covered code lines in the tree.
    #[must_use]
    pub fn code(&self) -> usize {
        self.scopes.values().map(|scope| scope.code).sum()
    }

    /// Returns whether the tree is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.scopes.is_empty()
    }

    /// Merge another fidelity tree into this one.
    // [spec:tokei:req:fidelity.aggregation]
    pub fn merge(&mut self, other: &Self) {
        if self.mode != other.mode {
            return;
        }

        for (scope, subtree) in &other.scopes {
            self.scopes.entry(*scope).or_default().merge(subtree);
        }
    }

    /// Clone the tree with path nodes truncated to the configured depth.
    #[must_use]
    // [spec:tokei:req:fidelity.path-truncation]
    pub fn truncate_paths(&self, depth: FidelityDepth) -> Self {
        let mut tree = self.clone();

        for scope in tree.scopes.values_mut() {
            scope.truncate_paths(depth, self.mode);
        }

        tree
    }

    // [spec:tokei:req:fidelity.legacy-invariance]
    pub(crate) fn from_counts(
        path: &Path,
        mode: FidelityMode,
        scope_counts: &BTreeMap<Scope, usize>,
        semantic_counts: &BTreeMap<(Scope, SemanticKind), usize>,
    ) -> Option<Self> {
        let mut tree = Self::new(mode);

        for (scope, count) in scope_counts {
            if *count == 0 {
                continue;
            }

            let entry = tree.scopes.entry(*scope).or_default();
            entry.code += count;

            match mode {
                FidelityMode::Tests => {
                    entry
                        .path
                        .get_or_insert_with(PathTree::default)
                        .add_path(path, *count);
                }
                FidelityMode::Semantic => {}
            }
        }

        if mode == FidelityMode::Semantic {
            for ((scope, kind), count) in semantic_counts {
                if *count == 0 {
                    continue;
                }

                let scope_entry = tree.scopes.entry(*scope).or_default();
                scope_entry
                    .kinds
                    .entry(*kind)
                    .or_default()
                    .add_path(path, *count);
            }
        }

        (!tree.is_empty()).then_some(tree)
    }
}

impl Default for FidelityTree {
    fn default() -> Self {
        Self::new(FidelityMode::Semantic)
    }
}

/// The subtree for a single scope.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
// [spec:tokei:def:fidelity]
pub struct ScopeTree {
    /// Covered code lines in the scope.
    pub code: usize,
    /// Semantic buckets for semantic fidelity mode.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub kinds: BTreeMap<SemanticKind, PathTree>,
    /// Path tree for test fidelity mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathTree>,
}

impl ScopeTree {
    // [spec:tokei:req:fidelity.aggregation]
    fn merge(&mut self, other: &Self) {
        self.code += other.code;

        for (kind, tree) in &other.kinds {
            self.kinds.entry(*kind).or_default().merge(tree);
        }

        if let Some(path) = &other.path {
            self.path.get_or_insert_with(PathTree::default).merge(path);
        }
    }

    // [spec:tokei:req:fidelity.path-truncation]
    fn truncate_paths(&mut self, depth: FidelityDepth, mode: FidelityMode) {
        match mode {
            FidelityMode::Tests => {
                if let Some(path) = &mut self.path {
                    path.truncate(depth);
                }
            }
            FidelityMode::Semantic => {
                for tree in self.kinds.values_mut() {
                    tree.truncate(depth);
                }
            }
        }
    }
}

/// A path tree that aggregates covered code by path segment.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[non_exhaustive]
// [spec:tokei:def:fidelity]
pub struct PathTree {
    /// Covered code lines for this subtree.
    pub code: usize,
    /// Child path segments.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub children: BTreeMap<String, PathTree>,
}

impl PathTree {
    // [spec:tokei:req:fidelity.path-truncation]
    fn add_path(&mut self, path: &Path, count: usize) {
        self.code += count;

        let mut node = self;
        for component in path.components() {
            if let Component::Normal(name) = component {
                node = node
                    .children
                    .entry(name.to_string_lossy().into_owned())
                    .or_default();
                node.code += count;
            }
        }
    }

    // [spec:tokei:req:fidelity.aggregation]
    fn merge(&mut self, other: &Self) {
        self.code += other.code;

        for (name, child) in &other.children {
            self.children.entry(name.clone()).or_default().merge(child);
        }
    }

    // [spec:tokei:req:fidelity.path-truncation]
    fn truncate(&mut self, depth: FidelityDepth) {
        match depth {
            FidelityDepth::File => {
                for child in self.children.values_mut() {
                    child.truncate(depth);
                }
            }
            FidelityDepth::Levels(0) => self.children.clear(),
            FidelityDepth::Levels(levels) => {
                for child in self.children.values_mut() {
                    child.truncate(FidelityDepth::Levels(levels - 1));
                }
            }
        }
    }
}

/// Aggregate fidelity from the reports contained in a language.
#[must_use]
// [spec:tokei:req:fidelity.aggregation]
pub fn aggregate_language_fidelity(language: &Language) -> Option<FidelityTree> {
    aggregate_report_fidelity(language.reports.iter())
}

/// Aggregate fidelity from an iterator of reports.
#[must_use]
// [spec:tokei:req:fidelity.aggregation]
pub fn aggregate_report_fidelity<'a, I>(reports: I) -> Option<FidelityTree>
where
    I: IntoIterator<Item = &'a Report>,
{
    let mut iter = reports
        .into_iter()
        .filter_map(|report| report.fidelity.as_ref());
    let first = iter.next()?.clone();
    let mut tree = first;

    for fidelity in iter {
        if fidelity.mode != tree.mode {
            return None;
        }
        tree.merge(fidelity);
    }

    Some(tree)
}
