use std::{collections::BTreeMap, path::Path};

use ignore::{DirEntry, WalkBuilder, WalkState::Continue, overrides::OverrideBuilder};
use log::error;

use rayon::prelude::*;

use crate::{
    analysis::AnalysisOptions,
    config::Config,
    language::{Language, LanguageType},
};

const IGNORE_FILE: &str = ".tokeignore";

// [spec:tokei:def:walk]
pub fn get_all_files<A: AsRef<Path>>(
    paths: &[A],
    ignored_directories: &[&str],
    languages: &mut BTreeMap<LanguageType, Language>,
    config: &Config,
) {
    get_all_files_inner(paths, ignored_directories, languages, config, None);
}

// [spec:tokei:def:walk]
// [spec:tokei:def:walk.sort-and-analysis-options]
pub fn get_all_files_with_analysis<A: AsRef<Path>>(
    paths: &[A],
    ignored_directories: &[&str],
    languages: &mut BTreeMap<LanguageType, Language>,
    config: &Config,
    analysis: AnalysisOptions,
) {
    get_all_files_inner(
        paths,
        ignored_directories,
        languages,
        config,
        Some(analysis),
    );
}

// [spec:tokei:def:walk]
// [spec:tokei:req:walk.traversal-and-ignore]
fn get_all_files_inner<A: AsRef<Path>>(
    paths: &[A],
    ignored_directories: &[&str],
    languages: &mut BTreeMap<LanguageType, Language>,
    config: &Config,
    analysis: Option<AnalysisOptions>,
) {
    let languages = parking_lot::Mutex::new(languages);
    let (tx, rx) = crossbeam_channel::unbounded();

    let mut paths_iter = paths.iter();
    let Some(first_path) = paths_iter.next() else {
        return;
    };
    let mut walker = WalkBuilder::new(first_path);

    for path in paths_iter {
        walker.add(path);
    }

    if !ignored_directories.is_empty() {
        let override_root = if paths.len() == 1 && first_path.as_ref().is_dir() {
            first_path.as_ref()
        } else {
            Path::new(".")
        };
        let mut overrides = OverrideBuilder::new(override_root);

        for ignored in ignored_directories {
            if let Err(err) = overrides.add(&format!("!{}", ignored)) {
                error!("{}", err);
            }
        }

        match overrides.build() {
            Ok(built) => {
                walker.overrides(built);
            }
            Err(err) => {
                error!("Excludes provided were invalid: {}", err);
            }
        }
    }

    let ignore = config.no_ignore.map(|b| !b).unwrap_or(true);
    let ignore_dot = ignore && config.no_ignore_dot.map(|b| !b).unwrap_or(true);
    let ignore_vcs = ignore && config.no_ignore_vcs.map(|b| !b).unwrap_or(true);

    // Custom ignore files always work even if the `ignore` option is false,
    // so we only add if that option is not present.
    if ignore_dot {
        walker.add_custom_ignore_filename(IGNORE_FILE);
    }

    walker
        .git_exclude(ignore_vcs)
        .git_global(ignore_vcs)
        .git_ignore(ignore_vcs)
        .hidden(config.hidden.map(|b| !b).unwrap_or(true))
        .ignore(ignore_dot)
        .parents(ignore && config.no_ignore_parent.map(|b| !b).unwrap_or(true));

    walker.build_parallel().run(move || {
        let tx = tx.clone();
        Box::new(move |entry| {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    use ignore::Error;
                    if let Error::WithDepth { err: ref error, .. } = error {
                        if let Error::WithPath {
                            ref path,
                            err: ref error,
                        } = **error
                        {
                            error!("{} reading {}", error, path.display());
                            return Continue;
                        }
                    }
                    error!("{}", error);
                    return Continue;
                }
            };

            if entry.file_type().map_or(false, |ft| ft.is_file()) {
                tx.send(entry).unwrap();
            }

            Continue
        })
    });

    // [spec:tokei:req:walk.filter-and-callback]
    // [spec:tokei:req:registry.path-detection]
    let rx_iter = rx
        .into_iter()
        .par_bridge()
        .filter_map(|e| LanguageType::from_path(e.path(), config).map(|l| (e, l)));

    let process = |(entry, language): (DirEntry, LanguageType)| {
        let result = if let Some(analysis) = analysis {
            language.parse_with_analysis(entry.into_path(), config, analysis)
        } else {
            language.parse(entry.into_path(), config)
        };
        let mut lock = languages.lock();
        let entry = lock.entry(language).or_insert_with(Language::new);
        match result {
            Ok(stats) => {
                // [spec:tokei:req:walk.filter-and-callback]
                let func = config.for_each_fn;
                if let Some(f) = func {
                    f(language, stats.clone())
                };
                entry.add_report(stats)
            }
            // [spec:tokei:req:registry.inaccurate-tracking]
            Err((error, path)) => {
                entry.mark_inaccurate();
                error!("Error reading {}:\n{}", path.display(), error);
            }
        }
    };

    // [spec:tokei:req:walk.filter-and-callback]
    if let Some(types) = config.types.as_deref() {
        rx_iter.filter(|(_, l)| types.contains(l)).for_each(process)
    } else {
        rx_iter.for_each(process)
    }
}

// [spec:tokei:req:registry.path-detection]
pub(crate) fn get_extension(path: &Path) -> Option<String> {
    path.extension().map(|e| e.to_string_lossy().to_lowercase())
}

// [spec:tokei:req:registry.path-detection]
pub(crate) fn get_filename(path: &Path) -> Option<String> {
    path.file_name().map(|e| e.to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::IGNORE_FILE;
    use crate::{
        config::Config,
        language::{LanguageType, languages::Languages},
    };

    const FILE_CONTENTS: &[u8] = b"fn main() {}";
    const FILE_NAME: &str = "main.rs";
    const IGNORE_PATTERN: &str = "*.rs";
    const LANGUAGE: &LanguageType = &LanguageType::Rust;

    // [spec:tokei:def:walk/test]
    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn ignore_directory_with_extension() {
        let mut languages = Languages::new();
        let tmp_dir = TempDir::new().expect("Couldn't create temp dir");
        let path_name = tmp_dir.path().join("directory.rs");

        fs::create_dir(path_name).expect("Couldn't create directory.rs within temp");

        super::get_all_files(
            &[tmp_dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &Config::default(),
        );

        assert!(languages.get(LANGUAGE).is_none());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn hidden() {
        let dir = TempDir::new().expect("Couldn't create temp dir.");
        let mut config = Config::default();
        let mut languages = Languages::new();

        fs::write(dir.path().join(".hidden.rs"), FILE_CONTENTS).unwrap();

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());

        config.hidden = Some(true);

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_some());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn no_ignore_implies_dot() {
        let dir = TempDir::new().expect("Couldn't create temp dir.");
        let mut config = Config::default();
        let mut languages = Languages::new();

        fs::write(dir.path().join(".ignore"), IGNORE_PATTERN).unwrap();
        fs::write(dir.path().join(FILE_NAME), FILE_CONTENTS).unwrap();

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());

        config.no_ignore = Some(true);

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_some());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn no_ignore_implies_vcs_gitignore() {
        let dir = TempDir::new().expect("Couldn't create temp dir.");
        let mut config = Config::default();
        let mut languages = Languages::new();

        git2::Repository::init(dir.path()).expect("Couldn't create git repo.");

        fs::write(dir.path().join(".gitignore"), IGNORE_PATTERN).unwrap();
        fs::write(dir.path().join(FILE_NAME), FILE_CONTENTS).unwrap();

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());

        config.no_ignore = Some(true);

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_some());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn no_ignore_parent() {
        let parent_dir = TempDir::new().expect("Couldn't create temp dir.");
        let child_dir = parent_dir.path().join("child/");
        let mut config = Config::default();
        let mut languages = Languages::new();

        fs::create_dir_all(&child_dir)
            .unwrap_or_else(|_| panic!("Couldn't create {:?}", child_dir));
        fs::write(parent_dir.path().join(".ignore"), IGNORE_PATTERN)
            .expect("Couldn't create .gitignore.");
        fs::write(child_dir.join(FILE_NAME), FILE_CONTENTS).expect("Couldn't create child.rs");

        super::get_all_files(
            &[child_dir.as_path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());

        config.no_ignore_parent = Some(true);

        super::get_all_files(
            &[child_dir.as_path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_some());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn no_ignore_dot() {
        let dir = TempDir::new().expect("Couldn't create temp dir.");
        let mut config = Config::default();
        let mut languages = Languages::new();

        fs::write(dir.path().join(".ignore"), IGNORE_PATTERN).unwrap();
        fs::write(dir.path().join(FILE_NAME), FILE_CONTENTS).unwrap();

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());

        config.no_ignore_dot = Some(true);

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_some());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn no_ignore_dot_still_vcs_gitignore() {
        let dir = TempDir::new().expect("Couldn't create temp dir.");
        let mut config = Config::default();
        let mut languages = Languages::new();

        git2::Repository::init(dir.path()).expect("Couldn't create git repo.");

        fs::write(dir.path().join(".gitignore"), IGNORE_PATTERN).unwrap();
        fs::write(dir.path().join(FILE_NAME), FILE_CONTENTS).unwrap();

        config.no_ignore_dot = Some(true);

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn no_ignore_dot_includes_custom_ignore() {
        let dir = TempDir::new().expect("Couldn't create temp dir.");
        let mut config = Config::default();
        let mut languages = Languages::new();

        fs::write(dir.path().join(IGNORE_FILE), IGNORE_PATTERN).unwrap();
        fs::write(dir.path().join(FILE_NAME), FILE_CONTENTS).unwrap();

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());

        config.no_ignore_dot = Some(true);

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_some());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn no_ignore_vcs_gitignore() {
        let dir = TempDir::new().expect("Couldn't create temp dir.");
        let mut config = Config::default();
        let mut languages = Languages::new();

        git2::Repository::init(dir.path()).expect("Couldn't create git repo.");

        fs::write(dir.path().join(".gitignore"), IGNORE_PATTERN).unwrap();
        fs::write(dir.path().join(FILE_NAME), FILE_CONTENTS).unwrap();

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());

        config.no_ignore_vcs = Some(true);

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_some());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn no_ignore_vcs_gitignore_still_dot() {
        let dir = TempDir::new().expect("Couldn't create temp dir.");
        let mut config = Config::default();
        let mut languages = Languages::new();

        fs::write(dir.path().join(".ignore"), IGNORE_PATTERN).unwrap();
        fs::write(dir.path().join(FILE_NAME), FILE_CONTENTS).unwrap();

        config.no_ignore_vcs = Some(true);

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn no_ignore_vcs_gitexclude() {
        let dir = TempDir::new().expect("Couldn't create temp dir.");
        let mut config = Config::default();
        let mut languages = Languages::new();

        git2::Repository::init(dir.path()).expect("Couldn't create git repo.");

        fs::write(dir.path().join(".git/info/exclude"), IGNORE_PATTERN).unwrap();
        fs::write(dir.path().join(FILE_NAME), FILE_CONTENTS).unwrap();

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());

        config.no_ignore_vcs = Some(true);

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_some());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn custom_ignore() {
        let dir = TempDir::new().expect("Couldn't create temp dir.");
        let config = Config::default();
        let mut languages = Languages::new();

        git2::Repository::init(dir.path()).expect("Couldn't create git repo.");

        fs::write(dir.path().join(IGNORE_FILE), IGNORE_PATTERN).unwrap();
        fs::write(dir.path().join(FILE_NAME), FILE_CONTENTS).unwrap();

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_none());

        fs::remove_file(dir.path().join(IGNORE_FILE)).unwrap();

        super::get_all_files(
            &[dir.path().to_str().unwrap()],
            &[],
            &mut languages,
            &config,
        );

        assert!(languages.get(LANGUAGE).is_some());
    }

    // [spec:tokei:req:walk.traversal-and-ignore/test]
    #[test]
    fn walker_handles_empty_paths_and_rooted_excludes() {
        let mut empty_langs = Languages::new();
        let empty_paths: &[&str] = &[];
        super::get_all_files(empty_paths, &[], &mut empty_langs, &Config::default());
        assert!(empty_langs.is_empty());

        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join("skip")).unwrap();
        fs::create_dir_all(dir.path().join("keep")).unwrap();
        fs::write(dir.path().join("skip/ignored.rs"), FILE_CONTENTS).unwrap();
        fs::write(dir.path().join("keep/main.rs"), FILE_CONTENTS).unwrap();

        let mut languages = Languages::new();
        super::get_all_files(
            &[dir.path()],
            &["skip/**"],
            &mut languages,
            &Config::default(),
        );

        let rust = languages.get(LANGUAGE).expect("keep/main.rs counted");
        assert_eq!(rust.reports.len(), 1);
        assert!(rust.reports[0].name.ends_with("keep/main.rs"));
    }

    // [spec:tokei:req:walk.filter-and-callback/test]
    #[test]
    fn walker_filters_types_and_invokes_callback() {
        use std::sync::Mutex;

        static RECORDED: std::sync::LazyLock<Mutex<Vec<(LanguageType, std::path::PathBuf)>>> =
            std::sync::LazyLock::new(|| Mutex::new(Vec::new()));

        fn record(lang: LanguageType, report: crate::stats::Report) {
            RECORDED.lock().unwrap().push((lang, report.name));
        }

        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("keep.rs"), FILE_CONTENTS).unwrap();
        fs::write(dir.path().join("skip.py"), b"x = 1\n").unwrap();
        fs::write(dir.path().join("unknown.unknownext"), b"ignored\n").unwrap();

        let config = Config {
            types: Some(vec![LanguageType::Rust]),
            for_each_fn: Some(record),
            ..Config::default()
        };

        let mut languages = Languages::new();
        super::get_all_files(&[dir.path()], &[], &mut languages, &config);

        assert!(languages.contains_key(&LanguageType::Rust));
        assert!(!languages.contains_key(&LanguageType::Python));

        let seen: Vec<_> = RECORDED
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, p)| p.starts_with(dir.path()))
            .cloned()
            .collect();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, LanguageType::Rust);
        assert!(seen[0].1.ends_with("keep.rs"));
    }

    // [spec:tokei:req:registry.inaccurate-tracking/test]
    #[cfg(unix)]
    #[test]
    fn inaccurate_file_marks_language_and_continues() {
        use std::os::unix::fs::PermissionsExt;

        let dir = TempDir::new().unwrap();
        let good = dir.path().join("good.rs");
        let bad = dir.path().join("bad.rs");
        fs::write(&good, FILE_CONTENTS).unwrap();
        fs::write(&bad, FILE_CONTENTS).unwrap();
        fs::set_permissions(&bad, fs::Permissions::from_mode(0o000)).unwrap();

        let unreadable = fs::File::open(&bad).is_err();
        let mut languages = Languages::new();
        super::get_all_files(&[dir.path()], &[], &mut languages, &Config::default());
        let _ = fs::set_permissions(&bad, fs::Permissions::from_mode(0o644));

        if unreadable {
            let rust = languages.get(LANGUAGE).expect("good.rs still counted");
            assert!(rust.inaccurate);
            assert_eq!(rust.reports.len(), 1);
            assert!(rust.reports[0].name.ends_with("good.rs"));
        }
    }
}
