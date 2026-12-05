use std::{collections::BTreeMap, ops, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::LanguageType;
use crate::entities::EntityReport;
use crate::fidelity::FidelityTree;
use crate::rust_checks::RustComplexityReport;

/// A struct representing stats about a single blob of code.
// [spec:tokei:def:registry.code-stats]
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[non_exhaustive]
pub struct CodeStats {
    /// The blank lines in the blob.
    pub blanks: usize,
    /// The lines of code in the blob.
    pub code: usize,
    /// The lines of comments in the blob.
    pub comments: usize,
    /// Language blobs that were contained inside this blob.
    pub blobs: BTreeMap<LanguageType, CodeStats>,
}

impl CodeStats {
    /// Creates a new blank `CodeStats`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Get the total lines in a blob of code.
    // [spec:tokei:def:registry.code-stats]
    #[must_use]
    pub fn lines(&self) -> usize {
        self.blanks + self.code + self.comments
    }

    /// Creates a new `CodeStats` from an existing one with all of the child
    /// blobs merged.
    // [spec:tokei:def:registry.code-stats]
    #[must_use]
    pub fn summarise(&self) -> Self {
        let mut summary = self.clone();

        for (_, stats) in std::mem::take(&mut summary.blobs) {
            let child_summary = stats.summarise();

            summary.blanks += child_summary.blanks;
            summary.comments += child_summary.comments;
            summary.code += child_summary.code;
        }

        summary
    }
}

// [spec:tokei:def:registry.code-stats]
impl ops::AddAssign for CodeStats {
    fn add_assign(&mut self, rhs: Self) {
        self.add_assign(&rhs);
    }
}

// [spec:tokei:def:registry.code-stats]
impl ops::AddAssign<&'_ CodeStats> for CodeStats {
    fn add_assign(&mut self, rhs: &'_ CodeStats) {
        self.blanks += rhs.blanks;
        self.code += rhs.code;
        self.comments += rhs.comments;

        for (language, stats) in &rhs.blobs {
            *self.blobs.entry(*language).or_default() += stats;
        }
    }
}

/// A struct representing the statistics of a file.
// [spec:tokei:def:registry.language-and-report]
#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Report {
    /// The code statistics found in the file.
    pub stats: CodeStats,
    /// File name.
    pub name: PathBuf,
    /// Optional AST-aware fidelity information for this report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fidelity: Option<FidelityTree>,
    /// Optional Rust cyclomatic complexity information for this report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub complexity: Option<RustComplexityReport>,
    /// Optional typed entity counts for this report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entities: Option<EntityReport>,
}

impl Report {
    /// Create a new `Report` from a [`PathBuf`].
    ///
    /// [`PathBuf`]: //doc.rust-lang.org/std/path/struct.PathBuf.html
    #[must_use]
    pub fn new(name: PathBuf) -> Self {
        Self {
            name,
            ..Self::default()
        }
    }
}

impl ops::AddAssign<CodeStats> for Report {
    fn add_assign(&mut self, rhs: CodeStats) {
        self.stats += rhs;
    }
}
