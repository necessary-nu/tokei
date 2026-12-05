use std::{
    collections::{btree_map, BTreeMap},
    iter::IntoIterator,
    ops::{AddAssign, Deref, DerefMut},
    path::Path,
};

use rayon::prelude::*;

use crate::{
    analysis::AnalysisOptions,
    config::Config,
    fidelity::FidelityMode,
    language::{Language, LanguageType},
    utils,
};

/// A newtype representing a list of languages counted in the provided
/// directory.
/// ([_List of
/// Languages_](https://github.com/XAMPPRocky/tokei#supported-languages))
// [spec:tokei:req:registry.languages-map-and-total+1]
#[derive(Debug, Default, PartialEq)]
pub struct Languages {
    inner: BTreeMap<LanguageType, Language>,
}

// [spec:tokei:req:registry.languages-map-and-total+1]
impl serde::Serialize for Languages {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.inner.serialize(serializer)
    }
}

// [spec:tokei:req:registry.languages-map-and-total+1]
impl<'de> serde::Deserialize<'de> for Languages {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let map = <_>::deserialize(deserializer)?;

        Ok(Self::from_previous(map))
    }
}

impl Languages {
    // [spec:tokei:req:registry.languages-map-and-total+1]
    fn from_previous(map: BTreeMap<LanguageType, Language>) -> Self {
        use std::collections::btree_map::Entry;
        let mut me = Self::new();

        for (name, input_language) in map {
            match me.entry(name) {
                Entry::Occupied(mut entry) => {
                    *entry.get_mut() += input_language;
                }
                Entry::Vacant(entry) => {
                    entry.insert(input_language);
                }
            }
        }
        me
    }

    /// Populates the `Languages` struct with statistics about languages
    /// provided by [`Language`].
    ///
    /// Takes a `&[&str]` of paths to recursively traverse, paths can be
    /// relative, absolute or glob paths. A second `&[&str]` of paths to ignore,
    /// these strings use the `.gitignore` syntax, such as `target`
    /// or `**/*.bk`.
    ///
    /// ```no_run
    /// use tokei::{Config, Languages};
    ///
    /// let mut languages = Languages::new();
    /// languages.get_statistics(&["."], &[".git", "target"], &Config::default());
    /// ```
    ///
    /// [`Language`]: struct.Language.html
    // [spec:tokei:req:registry.languages-map-and-total+1]
    pub fn get_statistics<A: AsRef<Path>>(
        &mut self,
        paths: &[A],
        ignored: &[&str],
        config: &Config,
    ) {
        utils::fs::get_all_files(paths, ignored, &mut self.inner, config);
        self.inner.par_iter_mut().for_each(|(_, l)| l.total());
    }

    /// Populates the `Languages` struct with statistics and optional fidelity
    /// trees for supported languages.
    // [spec:tokei:req:registry.languages-map-and-total+1]
    pub fn get_statistics_with_fidelity<A: AsRef<Path>>(
        &mut self,
        paths: &[A],
        ignored: &[&str],
        config: &Config,
        mode: FidelityMode,
    ) {
        self.get_statistics_with_analysis(
            paths,
            ignored,
            config,
            AnalysisOptions {
                fidelity: Some(mode),
                complexity: false,
                entities: false,
            },
        );
    }

    /// Populates the `Languages` struct with statistics and the requested
    /// extended analyses.
    // [spec:tokei:req:registry.languages-map-and-total+1]
    pub fn get_statistics_with_analysis<A: AsRef<Path>>(
        &mut self,
        paths: &[A],
        ignored: &[&str],
        config: &Config,
        analysis: AnalysisOptions,
    ) {
        utils::fs::get_all_files_with_analysis(paths, ignored, &mut self.inner, config, analysis);
        self.inner.par_iter_mut().for_each(|(_, l)| l.total());
    }

    /// Constructs a new, Languages struct. Languages is always empty and does
    /// not allocate.
    ///
    /// ```rust
    /// # use tokei::*;
    /// let languages = Languages::new();
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Languages::default()
    }

    /// Summary of the Languages struct.
    // [spec:tokei:req:registry.languages-map-and-total+1]
    // [spec:tokei:req:registry.inaccurate-tracking]
    #[must_use]
    pub fn total(self: &Languages) -> Language {
        let mut total = Language::new();
        for (ty, l) in self {
            let language = l.summarise();
            total.comments += language.comments;
            total.blanks += language.blanks;
            total.code += language.code;
            total.inaccurate |= language.inaccurate;
            total.children.insert(*ty, language.reports.clone());
        }
        total
    }
}

impl IntoIterator for Languages {
    type Item = <BTreeMap<LanguageType, Language> as IntoIterator>::Item;
    type IntoIter = <BTreeMap<LanguageType, Language> as IntoIterator>::IntoIter;

    fn into_iter(self) -> Self::IntoIter {
        self.inner.into_iter()
    }
}

impl<'a> IntoIterator for &'a Languages {
    type Item = (&'a LanguageType, &'a Language);
    type IntoIter = btree_map::Iter<'a, LanguageType, Language>;

    fn into_iter(self) -> Self::IntoIter {
        self.inner.iter()
    }
}

impl<'a> IntoIterator for &'a mut Languages {
    type Item = (&'a LanguageType, &'a mut Language);
    type IntoIter = btree_map::IterMut<'a, LanguageType, Language>;

    fn into_iter(self) -> Self::IntoIter {
        self.inner.iter_mut()
    }
}

// [spec:tokei:req:registry.languages-map-and-total+1]
impl AddAssign<BTreeMap<LanguageType, Language>> for Languages {
    fn add_assign(&mut self, rhs: BTreeMap<LanguageType, Language>) {
        use std::collections::btree_map::Entry;
        for (name, language) in rhs {
            match self.inner.entry(name) {
                Entry::Occupied(mut entry) => *entry.get_mut() += language,
                Entry::Vacant(entry) => {
                    entry.insert(language);
                }
            }
        }
    }
}

impl Deref for Languages {
    type Target = BTreeMap<LanguageType, Language>;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for Languages {
    fn deref_mut(&mut self) -> &mut BTreeMap<LanguageType, Language> {
        &mut self.inner
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeMap, fs, path::PathBuf};

    use tempfile::TempDir;

    use super::*;
    use crate::stats::{CodeStats, Report};

    // [spec:tokei:req:registry.languages-map-and-total+1/test]
    #[test]
    fn languages_statistics_variants_populate_totals() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("lib.rs"),
            "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
        )
        .unwrap();

        let mut plain = Languages::new();
        plain.get_statistics(&[dir.path()], &[], &Config::default());
        let plain_rust = &plain[&LanguageType::Rust];
        assert_eq!(plain_rust.code, 3);
        assert!(plain_rust.reports[0].fidelity.is_none());

        let mut with_fidelity = Languages::new();
        with_fidelity.get_statistics_with_fidelity(
            &[dir.path()],
            &[],
            &Config::default(),
            FidelityMode::Semantic,
        );
        let fid_rust = &with_fidelity[&LanguageType::Rust];
        assert_eq!(fid_rust.code, 3);
        assert!(fid_rust.reports[0].fidelity.is_some());

        let mut with_analysis = Languages::new();
        with_analysis.get_statistics_with_analysis(
            &[dir.path()],
            &[],
            &Config::default(),
            AnalysisOptions {
                fidelity: Some(FidelityMode::Semantic),
                complexity: true,
                entities: true,
            },
        );
        let full_rust = &with_analysis[&LanguageType::Rust];
        assert_eq!(full_rust.code, 3);
        assert!(full_rust.reports[0].fidelity.is_some());
        assert!(full_rust.reports[0].complexity.is_some());
        assert!(full_rust.reports[0].entities.is_some());
    }

    // [spec:tokei:req:registry.languages-map-and-total+1/test]
    // [spec:tokei:req:registry.inaccurate-tracking/test]
    #[test]
    fn languages_total_summarises_children_and_flags() {
        let mut languages = Languages::new();

        let mut md = Language::new();
        let mut md_report = Report::new(PathBuf::from("README.md"));
        md_report.stats = CodeStats {
            blanks: 1,
            code: 0,
            comments: 4,
            blobs: BTreeMap::from([(
                LanguageType::Rust,
                CodeStats {
                    blanks: 1,
                    code: 3,
                    comments: 1,
                    blobs: BTreeMap::new(),
                },
            )]),
        };
        md.add_report(md_report);
        md.total();
        languages.insert(LanguageType::Markdown, md);

        let mut rs = Language::new();
        let mut rs_report = Report::new(PathBuf::from("main.rs"));
        rs_report.stats.code = 2;
        rs.add_report(rs_report);
        rs.total();
        rs.mark_inaccurate();
        languages.insert(LanguageType::Rust, rs);

        let total = languages.total();
        assert_eq!((total.blanks, total.code, total.comments), (2, 5, 5));
        assert!(total.inaccurate);
        assert_eq!(total.children[&LanguageType::Markdown].len(), 1);
        assert_eq!(total.children[&LanguageType::Rust].len(), 1);
    }

    // [spec:tokei:req:registry.languages-map-and-total+1/test]
    #[test]
    fn languages_serde_and_add_assign_insert_or_merge() {
        let mut left = Languages::new();
        let mut rs_a = Language::new();
        rs_a.code = 5;
        left.insert(LanguageType::Rust, rs_a);

        let serialized = serde_json::to_value(&left).unwrap();
        assert!(serialized.get("Rust").is_some());

        let dup_json = r#"{"Rust":{"blanks":0,"code":1,"comments":0,"reports":[],"children":{},"inaccurate":false},"Rust":{"blanks":0,"code":9,"comments":0,"reports":[],"children":{},"inaccurate":false}}"#;
        let parsed: Languages = serde_json::from_str(dup_json).unwrap();
        assert_eq!(parsed[&LanguageType::Rust].code, 9);

        let mut rhs = BTreeMap::new();
        let mut rs_b = Language::new();
        rs_b.code = 7;
        rhs.insert(LanguageType::Rust, rs_b);
        let mut py = Language::new();
        py.code = 4;
        rhs.insert(LanguageType::Python, py);

        left += rhs;
        assert_eq!(left[&LanguageType::Rust].code, 12);
        assert_eq!(left[&LanguageType::Python].code, 4);
    }
}
