mod embedding;
pub mod language_type;
pub mod languages;
mod styx;
mod syntax;

use std::{collections::BTreeMap, mem, ops::AddAssign};

use serde::{Deserialize, Serialize};

pub use self::{language_type::*, languages::Languages};

use crate::{sort::Sort, stats::Report};

/// A struct representing statistics about a single Language.
// [spec:tokei:def:registry.language-and-report]
#[derive(Clone, Debug, Deserialize, Default, PartialEq, Serialize)]
pub struct Language {
    /// The total number of blank lines.
    pub blanks: usize,
    /// The total number of lines of code.
    pub code: usize,
    /// The total number of comments(both single, and multi-line)
    pub comments: usize,
    /// A collection of statistics of individual files.
    pub reports: Vec<Report>,
    /// A map of any languages found in the reports.
    pub children: BTreeMap<LanguageType, Vec<Report>>,
    /// Whether this language had problems with file parsing
    pub inaccurate: bool,
}

impl Language {
    /// Constructs a new empty Language with the comments provided.
    ///
    /// ```
    /// # use tokei::*;
    /// let mut rust = Language::new();
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the total number of lines.
    #[inline]
    #[must_use]
    pub fn lines(&self) -> usize {
        self.blanks + self.code + self.comments
    }

    /// Add a `Report` to the Language. This will not update the totals in the
    /// Language struct.
    // [spec:tokei:def:registry.language-and-report]
    pub fn add_report(&mut self, report: Report) {
        for (lang, stats) in &report.stats.blobs {
            let mut new_report = Report::new(report.name.clone());
            new_report.stats = stats.clone();

            self.children.entry(*lang).or_default().push(new_report);
        }

        self.reports.push(report);
    }

    /// Marks this language as possibly not reflecting correct stats.
    // [spec:tokei:req:registry.inaccurate-tracking]
    #[inline]
    pub fn mark_inaccurate(&mut self) {
        self.inaccurate = true;
    }

    /// Creates a new `Language` from `self`, which is a summarised version
    /// of the language that doesn't contain any children. It will count
    /// non-blank lines in child languages as code unless the child language is
    /// considered "literate" then it will be counted as comments.
    // [spec:tokei:def:registry.language-and-report]
    #[must_use]
    pub fn summarise(&self) -> Language {
        let mut summary = self.clone();

        for reports in self.children.values() {
            for stats in reports.iter().map(|r| r.stats.summarise()) {
                summary.comments += stats.comments;
                summary.code += stats.code;
                summary.blanks += stats.blanks;
            }
        }

        summary
    }

    /// Totals up the statistics of the `Stat` structs currently contained in
    /// the language.
    ///
    /// ```no_run
    /// use std::{collections::BTreeMap, path::PathBuf};
    /// use tokei::Language;
    ///
    /// let mut language = Language::new();
    ///
    /// // Add stats...
    ///
    /// assert_eq!(0, language.lines());
    ///
    /// language.total();
    ///
    /// assert_eq!(10, language.lines());
    /// ```
    // [spec:tokei:def:registry.language-and-report]
    pub fn total(&mut self) {
        let mut blanks = 0;
        let mut code = 0;
        let mut comments = 0;

        for report in &self.reports {
            blanks += report.stats.blanks;
            code += report.stats.code;
            comments += report.stats.comments;
        }

        self.blanks = blanks;
        self.code = code;
        self.comments = comments;
    }

    /// Checks if the language is empty. Empty meaning it doesn't have any
    /// statistics.
    ///
    /// ```
    /// # use tokei::*;
    /// let rust = Language::new();
    ///
    /// assert!(rust.is_empty());
    /// ```
    // [spec:tokei:def:registry.language-and-report]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.code == 0 && self.comments == 0 && self.blanks == 0 && self.children.is_empty()
    }

    /// Sorts each of the `Report`s contained in the language based
    /// on what category is provided.
    ///
    /// ```no_run
    /// use std::{collections::BTreeMap, path::PathBuf};
    /// use tokei::{Language, Sort};
    ///
    /// let mut language = Language::new();
    ///
    /// // Add stats...
    ///
    /// language.sort_by(Sort::Lines);
    /// assert_eq!(20, language.reports[0].stats.lines());
    ///
    /// language.sort_by(Sort::Code);
    /// assert_eq!(8, language.reports[0].stats.code);
    /// ```
    // [spec:tokei:sem:registry.sort-reports]
    pub fn sort_by(&mut self, category: Sort) {
        match category {
            Sort::Blanks => self
                .reports
                .sort_by(|a, b| b.stats.blanks.cmp(&a.stats.blanks)),
            Sort::Comments => self
                .reports
                .sort_by(|a, b| b.stats.comments.cmp(&a.stats.comments)),
            Sort::Code => self.reports.sort_by(|a, b| b.stats.code.cmp(&a.stats.code)),
            Sort::Files => self.reports.sort_by(|a, b| a.name.cmp(&b.name)),
            Sort::Lines => self
                .reports
                .sort_by(|a, b| b.stats.lines().cmp(&a.stats.lines())),
        }
    }
}

// [spec:tokei:req:registry.inaccurate-tracking]
// [spec:tokei:req:registry.languages-map-and-total+1]
impl AddAssign for Language {
    fn add_assign(&mut self, mut rhs: Self) {
        self.comments += rhs.comments;
        self.blanks += rhs.blanks;
        self.code += rhs.code;
        self.reports.extend(mem::take(&mut rhs.reports));
        for (lang, reports) in mem::take(&mut rhs.children) {
            self.children.entry(lang).or_default().extend(reports);
        }
        self.inaccurate |= rhs.inaccurate;
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::stats::CodeStats;

    fn make_report(name: &str, blanks: usize, code: usize, comments: usize) -> Report {
        let mut report = Report::new(PathBuf::from(name));
        report.stats = CodeStats {
            blanks,
            code,
            comments,
            blobs: BTreeMap::new(),
        };
        report
    }

    // [spec:tokei:req:registry.inaccurate-tracking/test]
    // [spec:tokei:req:registry.languages-map-and-total+1/test]
    #[test]
    fn language_add_assign_merges_children_and_inaccurate() {
        let mut left = Language::new();
        let mut r1 = make_report("a.styx", 1, 2, 3);
        r1.stats.blobs.insert(
            LanguageType::Rust,
            CodeStats {
                blanks: 0,
                code: 4,
                comments: 1,
                blobs: BTreeMap::new(),
            },
        );
        left.add_report(r1);
        left.total();

        let mut right = Language::new();
        let mut r2 = make_report("b.styx", 2, 5, 1);
        r2.stats.blobs.insert(
            LanguageType::Rust,
            CodeStats {
                blanks: 1,
                code: 3,
                comments: 0,
                blobs: BTreeMap::new(),
            },
        );
        r2.stats.blobs.insert(
            LanguageType::Json,
            CodeStats {
                blanks: 0,
                code: 2,
                comments: 0,
                blobs: BTreeMap::new(),
            },
        );
        right.add_report(r2);
        right.total();
        right.mark_inaccurate();

        left += right;

        assert_eq!((left.blanks, left.code, left.comments), (3, 7, 4));
        assert_eq!(left.reports.len(), 2);
        assert_eq!(left.children[&LanguageType::Rust].len(), 2);
        assert_eq!(left.children[&LanguageType::Json].len(), 1);
        assert!(left.inaccurate);

        let clean = Language::new();
        left += clean;
        assert!(left.inaccurate);
    }

    // [spec:tokei:sem:registry.sort-reports/test]
    #[test]
    fn sort_by_orders_reports_across_all_keys() {
        let mut lang = Language::new();
        lang.add_report(make_report("c.rs", 5, 1, 10));
        lang.add_report(make_report("a.rs", 1, 20, 2));
        lang.add_report(make_report("b.rs", 3, 5, 5));

        fn names(l: &Language) -> Vec<&str> {
            l.reports.iter().map(|r| r.name.to_str().unwrap()).collect()
        }

        lang.sort_by(Sort::Blanks);
        assert_eq!(names(&lang), vec!["c.rs", "b.rs", "a.rs"]);

        lang.sort_by(Sort::Comments);
        assert_eq!(names(&lang), vec!["c.rs", "b.rs", "a.rs"]);

        lang.sort_by(Sort::Code);
        assert_eq!(names(&lang), vec!["a.rs", "b.rs", "c.rs"]);

        lang.sort_by(Sort::Lines);
        assert_eq!(names(&lang), vec!["a.rs", "c.rs", "b.rs"]);

        lang.sort_by(Sort::Files);
        assert_eq!(names(&lang), vec!["a.rs", "b.rs", "c.rs"]);
    }
}
