//! Path and language-based file classification into code, tests, and docs.

use std::{
    fs,
    path::{Component, Path},
};

use serde::{Deserialize, Serialize};

use crate::{
    LanguageType,
    syntax_tree::{parse_tree, rust_item_has_attr, rust_item_start_row, walk},
};

/// Coarse classification of a file into one of three content buckets.
// [spec:tokei:def:output.categories]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileCategory {
    /// Source code (production).
    Code,
    /// Test code.
    Test,
    /// Documentation.
    Doc,
}

/// Aggregated code/tests/docs line breakdown.
// [spec:tokei:def:output.categories]
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct CategoryBreakdown {
    /// Lines of production code.
    pub code: usize,
    /// Lines of test code.
    pub tests: usize,
    /// Lines of documentation (comments in code files, content in doc files).
    pub docs: usize,
}

impl CategoryBreakdown {
    /// Merge another breakdown into this one.
    // [spec:tokei:def:output.categories]
    pub fn merge(&mut self, other: &Self) {
        self.code += other.code;
        self.tests += other.tests;
        self.docs += other.docs;
    }
}

/// Classify a file by its path and language.
///
/// - **Test** if the path contains a test-like segment (`tests`, `test`,
///   `__tests__`, `spec`, `specs`) or filename matches test patterns.
/// - **Doc** if the language is a documentation language (Markdown, RST, etc.)
///   or the path contains a doc-like segment (`docs`, `doc`, `documentation`).
/// - **Code** otherwise.
// [spec:tokei:req:output.classify-precedence]
pub fn classify(path: &Path, lang: LanguageType) -> FileCategory {
    if is_test_path(path) {
        return FileCategory::Test;
    }
    if is_doc_language(lang) || is_doc_path(path) {
        return FileCategory::Doc;
    }
    FileCategory::Code
}

/// Classify a report's code and comment lines into the three buckets.
///
/// For Rust files classified as Code, inline `#[cfg(test)]` modules are
/// detected and their lines attributed to the tests bucket.
// [spec:tokei:sem:output.inline-test-ratio+1]
pub fn categorize_report(
    path: &Path,
    lang: LanguageType,
    code: usize,
    comments: usize,
) -> CategoryBreakdown {
    let category = classify(path, lang);
    let test_ratio = inline_test_ratio(path, lang, category);

    match category {
        FileCategory::Test => CategoryBreakdown {
            tests: code + comments,
            ..Default::default()
        },
        FileCategory::Doc => CategoryBreakdown {
            docs: code + comments,
            ..Default::default()
        },
        FileCategory::Code if test_ratio > 0.0 => {
            let test_code = (code as f64 * test_ratio).round() as usize;
            let test_comments = (comments as f64 * test_ratio).round() as usize;
            CategoryBreakdown {
                code: code - test_code,
                tests: test_code + test_comments,
                docs: comments - test_comments,
            }
        }
        FileCategory::Code => CategoryBreakdown {
            code,
            docs: comments,
            ..Default::default()
        },
    }
}

/// Returns `true` if the given language is a documentation language.
// [spec:tokei:req:output.classify-precedence]
pub fn is_doc_language(lang: LanguageType) -> bool {
    matches!(
        lang,
        LanguageType::Markdown
            | LanguageType::Mdx
            | LanguageType::Djot
            | LanguageType::Text
            | LanguageType::AsciiDoc
            | LanguageType::ReStructuredText
            | LanguageType::Tex
            | LanguageType::Org
    )
}

/// For Rust files classified as Code, estimate what fraction of the file is
/// inline test code (`#[cfg(test)]` modules). Returns a value in `0.0..=1.0`.
// [spec:tokei:sem:output.inline-test-ratio+1]
fn inline_test_ratio(path: &Path, lang: LanguageType, category: FileCategory) -> f64 {
    if category != FileCategory::Code || lang != LanguageType::Rust {
        return 0.0;
    }

    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(_) => return 0.0,
    };

    let total_lines = content.lines().count();
    if total_lines == 0 {
        return 0.0;
    }

    let bytes = content.as_bytes();
    let Some(tree) = parse_tree(LanguageType::Rust, bytes) else {
        return 0.0;
    };

    let mut test_lines = vec![false; total_lines];
    walk(tree.root_node(), &mut |node| {
        let is_test_item = match node.kind() {
            "mod_item" => rust_item_has_attr(node, bytes, &["cfg(test)"]),
            "function_item" => rust_item_has_attr(
                node,
                bytes,
                &["test", "tokio::test", "async_std::test", "rstest"],
            ),
            _ => false,
        };
        if is_test_item {
            let start = rust_item_start_row(node).min(total_lines - 1);
            let end = node.end_position().row.min(total_lines - 1);
            for slot in &mut test_lines[start..=end] {
                *slot = true;
            }
        }
    });

    let marked = test_lines.into_iter().filter(|&flag| flag).count();
    marked as f64 / total_lines as f64
}

// [spec:tokei:req:output.classify-precedence]
fn is_test_path(path: &Path) -> bool {
    for component in path.components() {
        if let Component::Normal(name) = component {
            let lower = name.to_string_lossy().to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "tests" | "test" | "__tests__" | "spec" | "specs"
            ) {
                return true;
            }
        }
    }

    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        let lower = stem.to_ascii_lowercase();
        if lower.ends_with("_test")
            || lower.ends_with("_tests")
            || lower.ends_with(".test")
            || lower.ends_with(".spec")
            || lower.starts_with("test_")
        {
            return true;
        }
    }

    false
}

// [spec:tokei:req:output.classify-precedence]
fn is_doc_path(path: &Path) -> bool {
    for component in path.components() {
        if let Component::Normal(name) = component {
            let lower = name.to_string_lossy().to_ascii_lowercase();
            if matches!(lower.as_str(), "docs" | "doc" | "documentation") {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    // [spec:tokei:req:output.classify-precedence/test]
    #[test]
    fn classify_precedence_and_all_segments() {
        assert_eq!(
            classify(Path::new("tests/docs/readme.md"), LanguageType::Markdown),
            FileCategory::Test
        );
        assert_eq!(
            classify(Path::new("src/docs/guide.rs"), LanguageType::Rust),
            FileCategory::Doc
        );
        assert_eq!(
            classify(Path::new("src/lib.rs"), LanguageType::Rust),
            FileCategory::Code
        );

        for test_path in [
            "Tests/a.rs",
            "pkg/test/a.rs",
            "web/__tests__/a.ts",
            "spec/a.rb",
            "specs/a.rb",
            "src/foo_test.rs",
            "src/foo_tests.rs",
            "src/foo.test.ts",
            "src/foo.spec.js",
            "src/test_foo.py",
        ] {
            assert_eq!(
                classify(Path::new(test_path), LanguageType::Rust),
                FileCategory::Test,
                "path={test_path}"
            );
        }

        for doc_lang in [
            LanguageType::Markdown,
            LanguageType::Mdx,
            LanguageType::Djot,
            LanguageType::Text,
            LanguageType::AsciiDoc,
            LanguageType::ReStructuredText,
            LanguageType::Tex,
            LanguageType::Org,
        ] {
            assert_eq!(
                classify(Path::new("src/notes.txt"), doc_lang),
                FileCategory::Doc
            );
        }

        for doc_path in ["docs/a.rs", "doc/a.rs", "DOCUMENTATION/a.rs"] {
            assert_eq!(
                classify(Path::new(doc_path), LanguageType::Rust),
                FileCategory::Doc,
                "path={doc_path}"
            );
        }
    }

    // [spec:tokei:sem:output.inline-test-ratio+1/test]
    #[test]
    fn categorize_and_ast_inline_test_ratio() {
        let test_cat = categorize_report(Path::new("tests/it.rs"), LanguageType::Rust, 10, 2);
        assert_eq!((test_cat.code, test_cat.tests, test_cat.docs), (0, 12, 0));

        let doc_cat = categorize_report(Path::new("README.md"), LanguageType::Markdown, 3, 7);
        assert_eq!((doc_cat.code, doc_cat.tests, doc_cat.docs), (0, 0, 10));

        let py_cat = categorize_report(Path::new("src/app.py"), LanguageType::Python, 8, 2);
        assert_eq!((py_cat.code, py_cat.tests, py_cat.docs), (8, 0, 2));

        let dir = TempDir::new().unwrap();
        let mixed = dir.path().join("lib.rs");
        fs::write(
            &mixed,
            concat!(
                "pub fn prod() -> i32 {\n",
                "    1\n",
                "}\n",
                "#[cfg(test)]\n",
                "mod tests {\n",
                "    #[test]\n",
                "    fn it_works() {\n",
                "        assert_eq!(1, 1);\n",
                "    }\n",
                "}\n",
            ),
        )
        .unwrap();
        let mixed_cat = categorize_report(&mixed, LanguageType::Rust, 10, 0);
        assert_eq!(mixed_cat.code, 3);
        assert_eq!(mixed_cat.tests, 7);
        assert_eq!(mixed_cat.docs, 0);

        let fake = dir.path().join("fake.rs");
        fs::write(
            &fake,
            concat!(
                "// #[cfg(test)]\n",
                "pub const SAMPLE: &str = \"#[cfg(test)]\\nmod fake {}\";\n",
                "pub fn prod() -> i32 { 1 }\n",
            ),
        )
        .unwrap();
        let fake_cat = categorize_report(&fake, LanguageType::Rust, 3, 1);
        assert_eq!((fake_cat.code, fake_cat.tests, fake_cat.docs), (3, 0, 1));

        let empty = dir.path().join("empty.rs");
        fs::write(&empty, "").unwrap();
        let empty_cat = categorize_report(&empty, LanguageType::Rust, 0, 0);
        assert_eq!((empty_cat.code, empty_cat.tests, empty_cat.docs), (0, 0, 0));

        let missing_cat =
            categorize_report(&dir.path().join("missing.rs"), LanguageType::Rust, 5, 1);
        assert_eq!(
            (missing_cat.code, missing_cat.tests, missing_cat.docs),
            (5, 0, 1)
        );
    }
}
