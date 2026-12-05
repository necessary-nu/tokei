use std::process;

use clap::{ArgAction, Parser, crate_description, crate_version};
use colored::Colorize;
use log::debug;
use tabled::{
    builder::Builder,
    settings::style::{HorizontalLine, Style},
};
use tokei::{
    BLANKS_COLUMN_WIDTH, CODE_COLUMN_WIDTH, COMMENTS_COLUMN_WIDTH, Config, FidelityDepth,
    FidelityMode, LANGUAGE_COLUMN_WIDTH, LINES_COLUMN_WIDTH, LanguageType, PATH_COLUMN_WIDTH, Sort,
};

use crate::{
    cli_utils::{NumberFormatStyle, TerminalDepth},
    input::Format,
};

/// Streaming output format.
// [spec:tokei:def:cli+1]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Streaming {
    /// Simple aligned text lines.
    Simple,
    /// One JSON object per line.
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

// [spec:tokei:def:cli+1]
// [spec:tokei:req:cli.config-precedence+1]
#[derive(Debug, Parser)]
#[command(
    name = "tokei",
    version = concat!(crate_version!(), " compiled with serialization support: json"),
    author = "Erin P. <xampprocky@gmail.com> + Contributors",
    styles = clap_cargo::style::CLAP_STYLING,
    about = concat!(
        crate_description!(),
        "\n",
        "Support this project on GitHub Sponsors: https://github.com/sponsors/XAMPPRocky"
    ),
)]
pub struct Cli {
    /// Ignore all files & directories matching the pattern.
    #[arg(short = 'e', long = "exclude")]
    pub exclude: Vec<String>,

    /// Shorthand for '--depth file'.
    #[arg(short = 'f', long = "files", conflicts_with = "depth")]
    pub files: bool,

    /// Maximum rendered terminal tree depth, or 'auto' or 'file'.
    #[arg(long = "depth")]
    pub depth: Option<TerminalDepth>,

    /// Enable AST-aware reporting with either tests or semantic fidelity.
    #[arg(long = "fidelity", conflicts_with = "streaming")]
    pub fidelity: Option<FidelityMode>,

    /// Deprecated compatibility depth for fidelity output.
    #[arg(long = "fidelity-depth", requires = "fidelity", hide = true)]
    pub fidelity_depth: Option<FidelityDepth>,

    /// Enable Rust cyclomatic complexity annotations.
    #[arg(long = "complexity", conflicts_with = "streaming")]
    pub complexity: bool,

    /// Enable Rust duplicate and near-duplicate annotations.
    #[arg(long = "duplicates", conflicts_with = "streaming")]
    pub duplicates: bool,

    /// Minimum similarity for near-duplicate Rust groups.
    #[arg(
        long = "duplicate-threshold",
        default_value_t = 0.8,
        requires = "duplicates"
    )]
    pub duplicate_threshold: f64,

    /// Minimum normalized AST node count for Rust duplicate analysis.
    #[arg(
        long = "duplicate-min-nodes",
        default_value_t = 10,
        requires = "duplicates"
    )]
    pub duplicate_min_nodes: usize,

    /// Minimum source line count for Rust duplicate analysis.
    #[arg(
        long = "duplicate-min-lines",
        default_value_t = 0,
        requires = "duplicates"
    )]
    pub duplicate_min_lines: usize,

    /// Gives statistics from a previous tokei run (file path or "stdin").
    #[arg(short = 'i', long = "input")]
    pub file_input: Option<String>,

    /// Count hidden files.
    #[arg(long = "hidden")]
    pub hidden: bool,

    /// The path(s) to the file or directory to be counted. (default current directory)
    #[arg(conflicts_with = "print_languages")]
    pub input: Vec<String>,

    /// Prints out supported languages and their extensions.
    #[arg(short = 'l', long = "languages", conflicts_with = "input")]
    pub print_languages: bool,

    /// Don't respect ignore files (.gitignore, .ignore, etc.).
    #[arg(long = "no-ignore")]
    pub no_ignore: bool,

    /// Don't respect ignore files in parent directories.
    #[arg(long = "no-ignore-parent")]
    pub no_ignore_parent: bool,

    /// Don't respect .ignore and .tokeignore files.
    #[arg(long = "no-ignore-dot")]
    pub no_ignore_dot: bool,

    /// Don't respect VCS ignore files (.gitignore, .hgignore, etc.).
    #[arg(long = "no-ignore-vcs")]
    pub no_ignore_vcs: bool,

    /// Outputs Tokei in a specific format (json).
    #[arg(short = 'o', long = "output")]
    pub output: Option<Format>,

    /// Prints records as simple lines or JSON for batch processing.
    #[arg(long = "streaming")]
    pub streaming: Option<Streaming>,

    /// Sort tree siblings by an aggregated metric.
    #[arg(short = 's', long = "sort", conflicts_with = "rsort")]
    pub sort: Option<Sort>,

    /// Reverse-sort tree siblings by an aggregated metric.
    #[arg(short = 'r', long = "rsort", conflicts_with = "sort")]
    pub rsort: Option<Sort>,

    /// Filters output by language type, separated by a comma.
    #[arg(short = 't', long = "types")]
    pub types: Option<Vec<String>>,

    /// Suppress embedded-language and other low-priority inline badges.
    #[arg(short = 'C', long = "compact")]
    pub compact: bool,

    /// Format of printed numbers (plain, commas, dots, or underscores).
    #[arg(
        short = 'n',
        long = "num-format",
        default_value = "plain",
        conflicts_with = "output"
    )]
    pub num_format: NumberFormatStyle,

    /// Set log output level (-v, -vv, -vvv).
    #[arg(short = 'v', long = "verbose", action = ArgAction::Count)]
    pub verbose: u8,
}

impl Cli {
    // [spec:tokei:req:cli.config-precedence+1]
    pub fn from_args() -> Self {
        let cli = Self::parse();
        if !(0.0..=1.0).contains(&cli.duplicate_threshold) {
            eprintln!(
                "Error:\n--duplicate-threshold must be between 0.0 and 1.0, got {}",
                cli.duplicate_threshold
            );
            process::exit(1);
        }
        crate::cli_utils::setup_logger(u64::from(cli.verbose));
        debug!("CLI Config: {:#?}", cli);
        cli
    }

    #[cfg(test)]
    pub(crate) fn try_from_args<I, T>(args: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = T>,
        T: Into<std::ffi::OsString> + Clone,
    {
        let cli = Self::try_parse_from(args).map_err(|err| err.to_string())?;
        if !(0.0..=1.0).contains(&cli.duplicate_threshold) {
            return Err(format!(
                "--duplicate-threshold must be between 0.0 and 1.0, got {}",
                cli.duplicate_threshold
            ));
        }
        Ok(cli)
    }

    // [spec:tokei:req:cli.tree-view+1]
    pub fn resolved_depth(&self) -> TerminalDepth {
        if self.files {
            TerminalDepth::File
        } else if let Some(depth) = self.depth {
            depth
        } else if let Some(depth) = self.fidelity_depth {
            depth.into()
        } else {
            TerminalDepth::Auto
        }
    }

    // [spec:tokei:req:cli.config-precedence+1]
    pub fn input_paths(&self) -> Vec<&str> {
        if self.input.is_empty() {
            vec!["."]
        } else {
            self.input.iter().map(String::as_str).collect()
        }
    }

    // [spec:tokei:def:cli+1]
    pub fn print_supported_languages() -> Result<(), Box<dyn std::error::Error>> {
        let mut builder = Builder::default();
        builder.push_record([
            format!(" {}", "Language".bold().blue()),
            "Extensions".bold().blue().to_string(),
        ]);
        for (key, ext) in LanguageType::list() {
            let extensions = if ext.is_empty() {
                "<None>".to_owned()
            } else {
                ext.join(", ")
            };
            builder.push_record([format!(" {}", key.name()), extensions]);
        }

        let mut table = builder.build();
        table.with(
            Style::empty()
                .top('━')
                .bottom('━')
                .horizontals([(1, HorizontalLine::new('━'))]),
        );
        println!("{table}");
        Ok(())
    }

    // [spec:tokei:req:cli.config-precedence+1]
    pub fn override_config(&mut self, mut config: Config) -> Config {
        if self.hidden {
            config.hidden = Some(true);
        }
        if self.no_ignore {
            config.no_ignore = Some(true);
        }
        if self.no_ignore_parent {
            config.no_ignore_parent = Some(true);
        }
        if self.no_ignore_dot {
            config.no_ignore_dot = Some(true);
        }
        if self.no_ignore_vcs {
            config.no_ignore_vcs = Some(true);
        }

        // [spec:tokei:sem:cli.streaming]
        config.for_each_fn = match self.streaming {
            Some(Streaming::Json) => Some(|l: LanguageType, e| {
                println!("{}", serde_json::json!({"language": l.name(), "stats": e}));
            }),
            Some(Streaming::Simple) => Some(|l: LanguageType, e| {
                println!(
                    "{:>LANGUAGE_COLUMN_WIDTH$} {:<PATH_COLUMN_WIDTH$} {:>LINES_COLUMN_WIDTH$} {:>CODE_COLUMN_WIDTH$} {:>COMMENTS_COLUMN_WIDTH$} {:>BLANKS_COLUMN_WIDTH$}",
                    l.name(),
                    e.name.to_string_lossy(),
                    e.stats.lines(),
                    e.stats.code,
                    e.stats.comments,
                    e.stats.blanks
                );
            }),
            None => None,
        };

        let parsed_types = self.types.take().map(|raw| {
            raw.into_iter()
                .flat_map(|entry| {
                    entry
                        .split(',')
                        .filter_map(|name| name.parse::<LanguageType>().ok())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        });
        config.types = parsed_types.or(config.types);

        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // [spec:tokei:req:cli.config-precedence+1/test]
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
