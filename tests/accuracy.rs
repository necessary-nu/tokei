use std::{fs, sync::LazyLock};

use regex::Regex;
use tokei::{Config, Languages};

static LINES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+ lines").unwrap());
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+ code").unwrap());
static COMMENTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+ comments").unwrap());
static BLANKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+ blanks").unwrap());

macro_rules! get_digit {
    ($regex:expr, $text:expr) => {{
        let matched = $regex.find(&$text).expect("Couldn't find category");
        matched
            .as_str()
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<usize>()
            .unwrap()
    }};
}

mod config {
    use tokei::*;

    // [spec:tokei:req:parser.doc-quotes/test]
    #[test]
    fn treating_comments_as_code() {
        let mut languages = Languages::new();
        let config = Config {
            treat_doc_strings_as_comments: Some(true),
            ..Config::default()
        };

        languages.get_statistics(&["tests/data/python.py"], &[], &config);

        if languages.len() != 1 {
            panic!(
                "wrong languages detected: expected just Python, found {:?}",
                languages.into_iter().collect::<Vec<_>>()
            );
        }

        let (_, language) = languages.into_iter().next().unwrap();

        assert_eq!(language.lines(), 15);
        assert_eq!(language.blanks, 3);
        assert_eq!(language.comments, 7);
        assert_eq!(language.code, 5);
    }
}

// [spec:tokei:def:build.codegen]
// [spec:tokei:def:build.codegen/test]
// [spec:tokei:req:build.codegen.delimiter-sorting-and-tests+1/test]
// [spec:tokei:def:registry.code-stats/test]
// [spec:tokei:def:registry.language-and-report/test]
// [spec:tokei:req:registry.path-detection/test]
// [spec:tokei:def:parser/test]
// [spec:tokei:sem:parser.fast-prefix-and-single-line/test]
// [spec:tokei:def:parser.state-machine/test]
// [spec:tokei:req:parser.line-comments-and-fortran/test]
// [spec:tokei:syn:parser.multiline-and-nested-comments/test]
// [spec:tokei:syn:parser.quotes-and-escaping/test]
// [spec:tokei:def:parser.literate-languages/test]
// [spec:tokei:req:parser.embed-markdown/test]
// [spec:tokei:req:parser.embed-rust-doc-comments/test]
// [spec:tokei:req:parser.embed-html-blocks/test]
include!(concat!(env!("OUT_DIR"), "/tests.rs"));
