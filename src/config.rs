use std::{env, fs, path::PathBuf};

use etcetera::BaseStrategy;

use crate::language::LanguageType;
use crate::sort::Sort;
use crate::stats::Report;

/// A configuration struct for how [`Languages::get_statistics`] searches and
/// counts languages.
///
/// ```
/// use tokei::Config;
///
/// let config = Config {
///     treat_doc_strings_as_comments: Some(true),
///     ..Config::default()
/// };
/// ```
///
/// [`Languages::get_statistics`]: struct.Languages.html#method.get_statistics
// [spec:tokei:def:walk]
#[derive(Debug, Default, Deserialize)]
pub struct Config {
    /// Width of columns to be printed to the terminal. _This option is ignored
    /// in the library._ *Default:* Auto detected width of the terminal.
    pub columns: Option<usize>,
    /// Count hidden files and directories. *Default:* `false`.
    pub hidden: Option<bool>,
    /// Don't respect ignore files (.gitignore, .ignore, etc.). This implies --no-ignore-parent,
    /// --no-ignore-dot, and --no-ignore-vcs. *Default:* `false`.
    pub no_ignore: Option<bool>,
    /// Don't respect ignore files (.gitignore, .ignore, etc.) in parent directories.
    /// *Default:* `false`.
    pub no_ignore_parent: Option<bool>,
    /// Don't respect .ignore and .tokeignore files, including those in parent directories.
    /// *Default:* `false`.
    pub no_ignore_dot: Option<bool>,
    /// Don't respect VCS ignore files (.gitignore, .hgignore, etc.), including those in
    /// parent directories. *Default:* `false`.
    pub no_ignore_vcs: Option<bool>,
    /// Whether to treat doc strings in languages as comments.  *Default:*
    /// `false`.
    pub treat_doc_strings_as_comments: Option<bool>,
    /// Sort languages. *Default:* `None`.
    pub sort: Option<Sort>,
    /// Filters languages searched to just those provided. E.g. A directory
    /// containing `C`, `Cpp`, and `Rust` with a `Config.types` of `[Cpp, Rust]`
    /// will count only `Cpp` and `Rust`. *Default:* `None`.
    pub types: Option<Vec<LanguageType>>,
    // /// A map of individual language configuration.
    // pub languages: Option<HashMap<LanguageType, LanguageConfig>>,
    /// Whether to output only the paths for downstream batch processing
    /// *Default:* false
    #[serde(skip)]
    /// Adds a closure for each function, e.g., print the result
    pub for_each_fn: Option<fn(LanguageType, Report)>,
}

impl Config {
    /// Constructs a new `Config` from either `$base/tokei.toml` or
    /// `$base/.tokeirc`. `tokei.toml` takes precedence over `.tokeirc`
    /// as the latter is a hidden file on Unix and not an idiomatic
    /// filename on Windows.
    // [spec:tokei:req:walk.config-precedence]
    fn get_config(base: PathBuf) -> Option<Self> {
        fs::read_to_string(base.join("tokei.toml"))
            .ok()
            .or_else(|| fs::read_to_string(base.join(".tokeirc")).ok())
            .and_then(|s| toml::from_str(&s).ok())
    }

    /// Creates a `Config` from three configuration files if they are available.
    /// Files can have two different names `tokei.toml` and `.tokeirc`.
    /// Firstly it will attempt to find a config in the configuration directory
    /// (see below), secondly from the home directory, `$HOME/`,
    /// and thirdly from the current directory, `./`.
    /// The current directory's configuration will take priority over the configuration
    /// directory.
    ///
    /// |Platform | Value                                 | Example                        |
    /// | ------- | ------------------------------------- | ------------------------------ |
    /// | Linux   | `$XDG_CONFIG_HOME` or `$HOME`/.config | /home/alice/.config            |
    /// | macOS   | `$XDG_CONFIG_HOME` or `$HOME`/.config | /Users/alice/.config           |
    /// | Windows | `{FOLDERID_RoamingAppData}`           | C:\Users\Alice\AppData\Roaming |
    ///
    /// # Example
    /// ```toml
    /// columns = 80
    /// types = ["Python"]
    /// treat_doc_strings_as_comments = true
    // ///
    // /// [[languages.Python]]
    // /// extensions = ["py3"]
    /// ```
    // [spec:tokei:req:walk.config-precedence]
    pub fn from_config_files() -> Self {
        let conf_dir = etcetera::choose_base_strategy()
            .ok()
            .map(|basedirs| basedirs.config_dir());
        let home_dir = etcetera::home_dir().ok();
        let current_dir = env::current_dir().ok();

        Self::from_dirs(conf_dir, home_dir, current_dir)
    }

    // [spec:tokei:req:walk.config-precedence]
    fn from_dirs(
        conf_dir: Option<PathBuf>,
        home_dir: Option<PathBuf>,
        current_dir: Option<PathBuf>,
    ) -> Self {
        let conf_dir = conf_dir.and_then(Self::get_config).unwrap_or_default();
        let home_dir = home_dir.and_then(Self::get_config).unwrap_or_default();
        let current_dir = current_dir.and_then(Self::get_config).unwrap_or_default();

        #[allow(clippy::or_fun_call)]
        Config {
            columns: current_dir
                .columns
                .or(home_dir.columns.or(conf_dir.columns)),
            hidden: current_dir.hidden.or(home_dir.hidden.or(conf_dir.hidden)),
            treat_doc_strings_as_comments: current_dir.treat_doc_strings_as_comments.or(home_dir
                .treat_doc_strings_as_comments
                .or(conf_dir.treat_doc_strings_as_comments)),
            sort: current_dir.sort.or(home_dir.sort.or(conf_dir.sort)),
            types: current_dir.types.or(home_dir.types.or(conf_dir.types)),
            for_each_fn: current_dir
                .for_each_fn
                .or(home_dir.for_each_fn.or(conf_dir.for_each_fn)),
            no_ignore: current_dir
                .no_ignore
                .or(home_dir.no_ignore.or(conf_dir.no_ignore)),
            no_ignore_parent: current_dir
                .no_ignore_parent
                .or(home_dir.no_ignore_parent.or(conf_dir.no_ignore_parent)),
            no_ignore_dot: current_dir
                .no_ignore_dot
                .or(home_dir.no_ignore_dot.or(conf_dir.no_ignore_dot)),
            no_ignore_vcs: current_dir
                .no_ignore_vcs
                .or(home_dir.no_ignore_vcs.or(conf_dir.no_ignore_vcs)),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    // [spec:tokei:req:walk.config-precedence/test]
    #[test]
    fn get_config_prefers_tokei_toml_over_tokeirc() {
        let dir = TempDir::new().unwrap();
        assert!(Config::get_config(dir.path().to_path_buf()).is_none());

        fs::write(dir.path().join(".tokeirc"), "columns = 88\nhidden = true\n").unwrap();
        let rc = Config::get_config(dir.path().to_path_buf()).unwrap();
        assert_eq!(rc.columns, Some(88));
        assert_eq!(rc.hidden, Some(true));

        fs::write(dir.path().join("tokei.toml"), "columns = 120\n").unwrap();
        let toml_cfg = Config::get_config(dir.path().to_path_buf()).unwrap();
        assert_eq!(toml_cfg.columns, Some(120));
        assert_eq!(toml_cfg.hidden, None);

        fs::write(dir.path().join("tokei.toml"), "not valid = [toml").unwrap();
        assert!(Config::get_config(dir.path().to_path_buf()).is_none());
    }

    // [spec:tokei:req:walk.config-precedence/test]
    #[test]
    fn from_dirs_merges_fields_by_precedence() {
        let conf = TempDir::new().unwrap();
        let home = TempDir::new().unwrap();
        let cwd = TempDir::new().unwrap();

        fs::write(
            conf.path().join("tokei.toml"),
            concat!(
                "columns = 70\n",
                "hidden = true\n",
                "treat_doc_strings_as_comments = true\n",
                "sort = \"blanks\"\n",
                "types = [\"C\"]\n",
                "no_ignore = true\n",
                "no_ignore_parent = true\n",
                "no_ignore_dot = true\n",
                "no_ignore_vcs = true\n",
            ),
        )
        .unwrap();
        fs::write(
            home.path().join(".tokeirc"),
            concat!(
                "columns = 90\n",
                "sort = \"code\"\n",
                "types = [\"Python\"]\n",
                "no_ignore_dot = false\n",
            ),
        )
        .unwrap();
        fs::write(
            cwd.path().join("tokei.toml"),
            "columns = 110\nhidden = false\nno_ignore_vcs = false\n",
        )
        .unwrap();

        let merged = Config::from_dirs(
            Some(conf.path().to_path_buf()),
            Some(home.path().to_path_buf()),
            Some(cwd.path().to_path_buf()),
        );

        assert_eq!(merged.columns, Some(110));
        assert_eq!(merged.hidden, Some(false));
        assert_eq!(merged.treat_doc_strings_as_comments, Some(true));
        assert_eq!(merged.sort, Some(Sort::Code));
        assert_eq!(merged.types, Some(vec![LanguageType::Python]));
        assert_eq!(merged.no_ignore, Some(true));
        assert_eq!(merged.no_ignore_parent, Some(true));
        assert_eq!(merged.no_ignore_dot, Some(false));
        assert_eq!(merged.no_ignore_vcs, Some(false));
    }
}

/*
/// Configuration for an individual [`LanguageType`].
///
/// ```
/// use std::collections::HashMap;
/// use tokei::{Config, LanguageConfig, LanguageType};
///
/// let config = Config {
///     languages: {
///         let cpp_conf = LanguageConfig {
///             extensions: vec![String::from("c")],
///         };
///
///         let mut languages_config = HashMap::new();
///         languages_config.insert(LanguageType::Cpp, cpp_conf);
///
///         Some(languages_config)
///     },
///
///     ..Config::default()
/// };
///
/// ```
///
/// [`LanguageType`]: enum.LanguageType.html
#[derive(Debug, Default, Deserialize)]
pub struct LanguageConfig {
    /// Additional extensions for a language. Any extensions that overlap with
    /// already defined extensions from `tokei` will be ignored.
    pub extensions: Vec<String>,
}

impl LanguageConfig {
    /// Creates a new empty configuration. By default this will not change
    /// anything from the default.
    pub fn new() -> Self {
        Self::default()
    }

    /// Accepts a `Vec<String>` representing additional extensions for a
    /// language. Any extensions that overlap with already defined extensions
    /// from `tokei` will be ignored.
    pub fn extensions(&mut self, extensions: Vec<String>) {
        self.extensions = extensions;
    }
}
*/
