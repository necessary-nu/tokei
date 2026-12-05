use std::{process, str::FromStr};

use clap::{crate_description, value_parser, Arg, ArgAction, ArgMatches};
use colored::Colorize;
use tokei::{
    Config, FidelityDepth, FidelityMode, LanguageType, Sort, BLANKS_COLUMN_WIDTH,
    CODE_COLUMN_WIDTH, COMMENTS_COLUMN_WIDTH, LANGUAGE_COLUMN_WIDTH, LINES_COLUMN_WIDTH,
    PATH_COLUMN_WIDTH,
};

use crate::{
    cli_utils::{crate_version, NumberFormatStyle, TerminalDepth},
    input::Format,
};

/// Used for sorting languages.
// [spec:tokei:def:cli]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Streaming {
    /// simple lines.
    Simple,
    /// Json outputs.
    Json,
}

// [spec:tokei:sem:cli.streaming]
impl std::str::FromStr for Streaming {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s.to_lowercase().as_ref() {
            "simple" => Streaming::Simple,
            "json" => Streaming::Json,
            s => return Err(format!("Unsupported streaming option: {}", s)),
        })
    }
}

// [spec:tokei:def:cli]
#[derive(Debug)]
pub struct Cli {
    matches: ArgMatches,
    pub columns: Option<usize>,
    pub depth: TerminalDepth,
    pub hidden: bool,
    pub no_ignore: bool,
    pub no_ignore_parent: bool,
    pub no_ignore_dot: bool,
    pub no_ignore_vcs: bool,
    pub output: Option<Format>,
    pub streaming: Option<Streaming>,
    pub print_languages: bool,
    pub sort: Option<Sort>,
    pub sort_reverse: bool,
    pub types: Option<Vec<LanguageType>>,
    pub compact: bool,
    pub fidelity: Option<FidelityMode>,
    pub fidelity_depth: FidelityDepth,
    pub complexity: bool,
    pub duplicates: bool,
    pub duplicate_threshold: f64,
    pub duplicate_min_nodes: usize,
    pub duplicate_min_lines: usize,
    pub number_format: num_format::CustomFormat,
}

impl Cli {
    // [spec:tokei:req:cli.config-precedence]
    fn command() -> clap::Command {
        clap::Command::new("tokei")
            .version(crate_version())
            .author("Erin P. <xampprocky@gmail.com> + Contributors")
            .styles(clap_cargo::style::CLAP_STYLING)
            .about(concat!(
                crate_description!(),
                "\n",
                "Support this project on GitHub Sponsors: https://github.com/sponsors/XAMPPRocky"
            ))
            .arg(
                Arg::new("columns")
                    .long("columns")
                    .short('c')
                    .value_parser(value_parser!(usize))
                    .conflicts_with("output")
                    .help(
                        "Sets a strict column width of the output, only available for \
                        terminal output.",
                    ),
            )
            .arg(
                Arg::new("exclude")
                    .long("exclude")
                    .short('e')
                    .action(ArgAction::Append)
                    .help("Ignore all files & directories matching the pattern."),
            )
            .arg(
                Arg::new("files")
                    .long("files")
                    .short('f')
                    .action(ArgAction::SetTrue)
                    .conflicts_with("depth")
                    .help("Shorthand for '--depth file'."),
            )
            .arg(
                Arg::new("depth")
                    .long("depth")
                    .value_parser(TerminalDepth::from_str)
                    .help("Maximum rendered terminal tree depth, or 'auto' or 'file'."),
            )
            .arg(
                Arg::new("fidelity")
                    .long("fidelity")
                    .value_parser(FidelityMode::from_str)
                    .conflicts_with("streaming")
                    .help("Enable AST-aware reporting with either tests or semantic fidelity."),
            )
            .arg(
                Arg::new("fidelity_depth")
                    .long("fidelity-depth")
                    .requires("fidelity")
                    .value_parser(FidelityDepth::from_str)
                    .hide(true)
                    .help("Deprecated compatibility depth for fidelity output."),
            )
            .arg(
                Arg::new("complexity")
                    .long("complexity")
                    .action(ArgAction::SetTrue)
                    .conflicts_with("streaming")
                    .help("Enable Rust cyclomatic complexity annotations."),
            )
            .arg(
                Arg::new("complexity_top")
                    .long("complexity-top")
                    .default_value("10")
                    .requires("complexity")
                    .value_parser(value_parser!(usize))
                    .hide(true)
                    .help("Deprecated compatibility flag."),
            )
            .arg(
                Arg::new("duplicates")
                    .long("duplicates")
                    .action(ArgAction::SetTrue)
                    .conflicts_with("streaming")
                    .help("Enable Rust duplicate and near-duplicate annotations."),
            )
            .arg(
                Arg::new("duplicate_threshold")
                    .long("duplicate-threshold")
                    .default_value("0.8")
                    .requires("duplicates")
                    .value_parser(value_parser!(f64))
                    .help("Minimum similarity for near-duplicate Rust groups."),
            )
            .arg(
                Arg::new("duplicate_min_nodes")
                    .long("duplicate-min-nodes")
                    .default_value("10")
                    .requires("duplicates")
                    .value_parser(value_parser!(usize))
                    .help("Minimum normalized AST node count for Rust duplicate analysis."),
            )
            .arg(
                Arg::new("duplicate_min_lines")
                    .long("duplicate-min-lines")
                    .default_value("0")
                    .requires("duplicates")
                    .value_parser(value_parser!(usize))
                    .help("Minimum source line count for Rust duplicate analysis."),
            )
            .arg(
                Arg::new("duplicate_top")
                    .long("duplicate-top")
                    .default_value("10")
                    .requires("duplicates")
                    .value_parser(value_parser!(usize))
                    .hide(true)
                    .help("Deprecated compatibility flag."),
            )
            .arg(
                Arg::new("file_input")
                    .long("input")
                    .short('i')
                    .help(
                        "Gives statistics from a previous tokei run. Can be given a file path, \
                        or \"stdin\" to read from stdin.",
                    ),
            )
            .arg(
                Arg::new("hidden")
                    .long("hidden")
                    .action(ArgAction::SetTrue)
                    .help("Count hidden files."),
            )
            .arg(
                Arg::new("input")
                    .num_args(1..)
                    .conflicts_with("languages")
                    .help("The path(s) to the file or directory to be counted. (default current directory)"),
            )
            .arg(
                Arg::new("languages")
                    .long("languages")
                    .short('l')
                    .action(ArgAction::SetTrue)
                    .conflicts_with("input")
                    .help("Prints out supported languages and their extensions."),
            )
            .arg(Arg::new("no_ignore")
                .long("no-ignore")
                .action(ArgAction::SetTrue)
                .help(
                    "\
                        Don't respect ignore files (.gitignore, .ignore, etc.). This implies \
                        --no-ignore-parent, --no-ignore-dot, and --no-ignore-vcs.\
                    ",
                ))
            .arg(Arg::new("no_ignore_parent")
                .long("no-ignore-parent")
                .action(ArgAction::SetTrue)
                .help(
                    "\
                        Don't respect ignore files (.gitignore, .ignore, etc.) in parent \
                        directories.\
                    ",
                ))
            .arg(Arg::new("no_ignore_dot")
                .long("no-ignore-dot")
                .action(ArgAction::SetTrue)
                .help(
                    "\
                        Don't respect .ignore and .tokeignore files, including those in \
                        parent directories.\
                    ",
                ))
            .arg(Arg::new("no_ignore_vcs")
                .long("no-ignore-vcs")
                .action(ArgAction::SetTrue)
                .help(
                    "\
                        Don't respect VCS ignore files (.gitignore, .hgignore, etc.) including \
                        those in parent directories.\
                    ",
                ))
            .arg(
                Arg::new("output")
                    .long("output")
                    .short('o')
                    .value_parser(Format::from_str)
                    .help(
                        "Outputs Tokei in a specific format. Compile with additional features for \
                        more format support.",
                    ),
            )
            .arg(
                Arg::new("streaming")
                    .long("streaming")
                    .value_parser(["simple", "json"])
                    .ignore_case(true)
                    .help(
                        "prints the (language, path, lines, blanks, code, comments) records as \
                        simple lines or as Json for batch processing",
                    ),
            )
            .arg(
                Arg::new("sort")
                    .long("sort")
                    .short('s')
                    .value_parser(["files", "lines", "blanks", "code", "comments"])
                    .ignore_case(true)
                    .conflicts_with("rsort")
                    .help("Sort tree siblings by an aggregated metric"),
            )
            .arg(
                Arg::new("rsort")
                    .long("rsort")
                    .short('r')
                    .value_parser(["files", "lines", "blanks", "code", "comments"])
                    .ignore_case(true)
                    .conflicts_with("sort")
                    .help("Reverse-sort tree siblings by an aggregated metric"),
            )
            .arg(
                Arg::new("types")
                    .long("types")
                    .short('t')
                    .action(ArgAction::Append)
                    .help(
                        "Filters output by language type, separated by a comma. i.e. \
                        -t=Rust,Markdown",
                    ),
            )
            .arg(
                Arg::new("compact")
                    .long("compact")
                    .short('C')
                    .action(ArgAction::SetTrue)
                    .help("Suppress embedded-language and other low-priority inline badges."),
            )
            .arg(
                Arg::new("num_format_style")
                    .long("num-format")
                    .short('n')
                    .value_parser(["commas", "dots", "plain", "underscores"])
                    .conflicts_with("output")
                    .help(
                        "Format of printed numbers, i.e., plain (1234, default), \
                        commas (1,234), dots (1.234), or underscores (1_234). Cannot be \
                        used with --output.",
                    ),
            )
            .arg(
                Arg::new("verbose")
                    .long("verbose")
                    .short('v')
                    .action(ArgAction::Count)
                    .help(
                        "Set log output level:
                        1: to show unknown file extensions,
                        2: reserved for future debugging,
                        3: enable file level trace. Not recommended on multiple files",
                    ),
            )
    }

    // [spec:tokei:req:cli.config-precedence]
    pub fn from_args() -> Self {
        let matches = Self::command().get_matches();
        let verbose = matches.get_count("verbose") as u64;
        let cli = Self::from_matches(matches).unwrap_or_else(|err| {
            eprintln!("Error:\n{}", err);
            process::exit(1);
        });
        crate::cli_utils::setup_logger(verbose);
        debug!("CLI Config: {:#?}", cli);
        cli
    }

    #[cfg(test)]
    pub(crate) fn try_from_args<I, T>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        let matches = Self::command()
            .try_get_matches_from(args)
            .map_err(|err| err.to_string())?;
        Self::from_matches(matches)
    }

    // [spec:tokei:req:cli.config-precedence]
    fn from_matches(matches: ArgMatches) -> Result<Self, String> {
        let columns = matches.get_one::<usize>("columns").cloned();
        // [spec:tokei:req:cli.tree-view+1]
        let depth = if matches.get_flag("files") {
            TerminalDepth::File
        } else if let Some(depth) = matches.get_one::<TerminalDepth>("depth").copied() {
            depth
        } else if let Some(depth) = matches.get_one::<FidelityDepth>("fidelity_depth").copied() {
            depth.into()
        } else {
            TerminalDepth::Auto
        };
        let hidden = matches.get_flag("hidden");
        let no_ignore = matches.get_flag("no_ignore");
        let no_ignore_parent = matches.get_flag("no_ignore_parent");
        let no_ignore_dot = matches.get_flag("no_ignore_dot");
        let no_ignore_vcs = matches.get_flag("no_ignore_vcs");
        let print_languages = matches.get_flag("languages");
        let compact = matches.get_flag("compact");
        let fidelity = matches.get_one::<FidelityMode>("fidelity").copied();
        let fidelity_depth = matches
            .get_one::<FidelityDepth>("fidelity_depth")
            .copied()
            .unwrap_or_default();
        let complexity = matches.get_flag("complexity");
        let duplicates = matches.get_flag("duplicates");
        let duplicate_threshold = matches
            .get_one::<f64>("duplicate_threshold")
            .copied()
            .unwrap_or(0.8);
        if !(0.0..=1.0).contains(&duplicate_threshold) {
            return Err(format!(
                "--duplicate-threshold must be between 0.0 and 1.0, got {}",
                duplicate_threshold
            ));
        }
        let duplicate_min_nodes = matches
            .get_one::<usize>("duplicate_min_nodes")
            .copied()
            .unwrap_or(10);
        let duplicate_min_lines = matches
            .get_one::<usize>("duplicate_min_lines")
            .copied()
            .unwrap_or(0);
        let types = matches.get_many("types").map(|e| {
            e.flat_map(|x: &String| {
                x.split(',')
                    .map(str::parse::<LanguageType>)
                    .filter_map(Result::ok)
                    .collect::<Vec<_>>()
            })
            .collect()
        });

        let num_format_style = matches
            .get_one::<String>("num_format_style")
            .map(|s| NumberFormatStyle::from_str(s))
            .transpose()?
            .unwrap_or_default();

        let number_format = num_format_style.get_format().map_err(|e| e.to_string())?;

        let sort = matches.get_one::<String>("sort");
        let rsort = matches.get_one::<String>("rsort");
        let sort = sort.or(rsort).map(|s| Sort::from_str(s)).transpose()?;
        let sort_reverse = rsort.is_some();

        let output = matches.get_one("output").cloned();
        let streaming = matches
            .get_one::<String>("streaming")
            .map(|s| Streaming::from_str(s))
            .transpose()?;

        Ok(Cli {
            matches,
            columns,
            depth,
            hidden,
            no_ignore,
            no_ignore_parent,
            no_ignore_dot,
            no_ignore_vcs,
            output,
            streaming,
            print_languages,
            sort,
            sort_reverse,
            types,
            compact,
            fidelity,
            fidelity_depth,
            complexity,
            duplicates,
            duplicate_threshold,
            duplicate_min_nodes,
            duplicate_min_lines,
            number_format,
        })
    }

    pub fn file_input(&self) -> Option<&String> {
        self.matches.get_one("file_input")
    }

    pub fn ignored_directories(&self) -> Vec<&str> {
        let mut ignored_directories: Vec<&str> = Vec::new();
        if let Some(user_ignored) = self.matches.get_many::<String>("exclude") {
            ignored_directories.extend(user_ignored.map(|x| x.as_str()));
        }
        ignored_directories
    }

    // [spec:tokei:req:cli.config-precedence]
    pub fn input(&self) -> Vec<&str> {
        match self.matches.get_many::<String>("input") {
            Some(vs) => vs.map(|x| x.as_str()).collect(),
            None => vec!["."],
        }
    }

    // [spec:tokei:def:cli]
    pub fn print_supported_languages() -> Result<(), Box<dyn std::error::Error>> {
        use table_formatter::table::*;
        use table_formatter::{cell, table};
        let term_width = term_size::dimensions().map(|(w, _)| w).unwrap_or(75) - 8;
        let (lang_w, suffix_w) = if term_width <= 80 {
            (term_width / 2, term_width / 2)
        } else {
            (40, term_width - 40)
        };

        let header = vec![
            cell!(
                "Language",
                align = Align::Left,
                padding = Padding::NONE,
                width = Some(lang_w)
            )
            .with_formatter(vec![table_formatter::table::FormatterFunc::Normal(
                Colorize::bold,
            )]),
            cell!(
                "Extensions",
                align = Align::Left,
                padding = Padding::new(3, 0),
                width = Some(suffix_w)
            )
            .with_formatter(vec![table_formatter::table::FormatterFunc::Normal(
                Colorize::bold,
            )]),
        ];
        let content = LanguageType::list()
            .iter()
            .map(|(key, ext)| {
                vec![
                    // table::TableCell::new(table::Cell::TextCell(key.name().to_string()))
                    //     .with_width(lang_w),
                    cell!(key.name()).with_width(Some(lang_w)),
                    cell!(
                        if matches!(key, LanguageType::Emojicode) {
                            ext.join(", ") + "\u{200b}"
                        } else if ext.is_empty() {
                            "<None>".to_string()
                        } else {
                            ext.join(", ")
                        },
                        align = Align::Left,
                        padding = Padding::new(3, 0),
                        width = Some(suffix_w)
                    ),
                ]
            })
            .collect();
        let t = table!(header - content with Border::ALL);

        let mut render_result = Vec::new();
        t.render(&mut render_result)?;
        println!("{}", String::from_utf8(render_result)?);
        Ok(())
    }

    /// Overrides the shared options (See `tokei::Config` for option
    /// descriptions) between the CLI and the config files. CLI flags have
    /// higher precedence than options present in config files.
    ///
    /// #### Shared options
    /// * `hidden`
    /// * `no_ignore`
    /// * `no_ignore_parent`
    /// * `no_ignore_dot`
    /// * `no_ignore_vcs`
    /// * `types`
    // [spec:tokei:req:cli.config-precedence]
    pub fn override_config(&mut self, mut config: Config) -> Config {
        config.hidden = if self.hidden {
            Some(true)
        } else {
            config.hidden
        };

        config.no_ignore = if self.no_ignore {
            Some(true)
        } else {
            config.no_ignore
        };

        config.no_ignore_parent = if self.no_ignore_parent {
            Some(true)
        } else {
            config.no_ignore_parent
        };

        config.no_ignore_dot = if self.no_ignore_dot {
            Some(true)
        } else {
            config.no_ignore_dot
        };

        config.no_ignore_vcs = if self.no_ignore_vcs {
            Some(true)
        } else {
            config.no_ignore_vcs
        };

        // [spec:tokei:sem:cli.streaming]
        config.for_each_fn = match self.streaming {
            Some(Streaming::Json) => Some(|l: LanguageType, e| {
                println!("{}", serde_json::json!({"language": l.name(), "stats": e}));
            }),
            Some(Streaming::Simple) => Some(|l: LanguageType, e| {
                println!(
                    "{:>LANGUAGE_COLUMN_WIDTH$} {:<PATH_COLUMN_WIDTH$} {:>LINES_COLUMN_WIDTH$} {:>CODE_COLUMN_WIDTH$} {:>COMMENTS_COLUMN_WIDTH$} {:>BLANKS_COLUMN_WIDTH$}",
                    l.name(),
                    e.name.to_string_lossy().to_string(),
                    e.stats.lines(),
                    e.stats.code,
                    e.stats.comments,
                    e.stats.blanks
                );
            }),
            _ => None,
        };

        config.types = self.types.take().or(config.types);

        config
    }

    // [spec:tokei:req:cli.serialization+1]
    pub fn print_input_parse_failure(input_filename: &str) {
        eprintln!("Error:\n Failed to parse input file: {}", input_filename);

        let not_supported = Format::not_supported();
        if !not_supported.is_empty() {
            eprintln!(
                "
This version of tokei was compiled without serialization support for the following formats:

    {not_supported}

You may want to install any comma separated combination of {all:?}:

    cargo install tokei --features {all:?}

Or use the 'all' feature:

    cargo install tokei --features all
    \n",
                not_supported = not_supported.join(", "),
                // no space after comma to ease copypaste
                all = self::Format::all_feature_names().join(",")
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [spec:tokei:req:cli.config-precedence/test]
    #[test]
    fn override_config_layers_flags_and_types() {
        let base = Config {
            hidden: Some(false),
            no_ignore: Some(true),
            no_ignore_dot: Some(false),
            types: Some(vec![LanguageType::C]),
            ..Config::default()
        };

        let mut cli = Cli::try_from_args(["tokei", "--hidden", "--no-ignore-vcs"]).unwrap();
        let merged = cli.override_config(base);
        assert_eq!(merged.hidden, Some(true));
        assert_eq!(merged.no_ignore, Some(true));
        assert_eq!(merged.no_ignore_dot, Some(false));
        assert_eq!(merged.no_ignore_vcs, Some(true));
        assert_eq!(merged.types, Some(vec![LanguageType::C]));

        let mut typed = Cli::try_from_args(["tokei", "--types", "Rust,BogusLang,Python"]).unwrap();
        let merged_types = typed.override_config(Config {
            types: Some(vec![LanguageType::C]),
            ..Config::default()
        });
        assert_eq!(
            merged_types.types,
            Some(vec![LanguageType::Rust, LanguageType::Python])
        );

        let bad_threshold =
            Cli::try_from_args(["tokei", "--duplicates", "--duplicate-threshold", "1.5"]);
        assert!(bad_threshold.is_err());
    }
}
