#[macro_use]
extern crate log;

mod cli;
mod cli_utils;
mod input;

use std::{error::Error, io, process};

use tokei::{
    analyze_rust_duplication, AnalysisOptions, Config, DuplicationConfig, LanguageType, Languages,
    BLANKS_COLUMN_WIDTH, CODE_COLUMN_WIDTH, COMMENTS_COLUMN_WIDTH, FALLBACK_ROW_LEN,
    LANGUAGE_COLUMN_WIDTH, LINES_COLUMN_WIDTH, PATH_COLUMN_WIDTH,
};

use crate::{cli::Cli, cli_utils::Printer, input::add_input};

// [spec:tokei:req:cli.config-precedence]
fn resolve_columns(
    cli_columns: Option<usize>,
    config_columns: Option<usize>,
    term_width: Option<usize>,
) -> usize {
    cli_columns
        .or(config_columns)
        .or(term_width)
        .unwrap_or(FALLBACK_ROW_LEN)
        .max(FALLBACK_ROW_LEN)
}

// [spec:tokei:def:cli]
fn main() -> Result<(), Box<dyn Error>> {
    match run() {
        Ok(()) => Ok(()),
        Err(err) => {
            if let Some(io_err) = err.downcast_ref::<io::Error>() {
                if io_err.kind() == io::ErrorKind::BrokenPipe {
                    return Ok(());
                }
            }
            Err(err)
        }
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut cli = Cli::from_args();

    if cli.print_languages {
        Cli::print_supported_languages()?;
        process::exit(0);
    }
    let config = cli.override_config(Config::from_config_files());
    let mut languages = Languages::new();

    // [spec:tokei:req:cli.serialization+2]
    if let Some(input) = cli.file_input() {
        if !add_input(input, &mut languages) {
            eprintln!("Error:\n Failed to parse input file: {}", input);
            process::exit(1);
        }
    }

    let input = cli
        .input()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();

    // [spec:tokei:req:cli.config-precedence]
    for path in &input {
        if ::std::fs::metadata(path).is_err() {
            eprintln!("Error: '{}' not found.", path);
            process::exit(1);
        }
    }

    // [spec:tokei:req:cli.config-precedence]
    let columns = resolve_columns(
        cli.columns,
        config.columns,
        term_size::dimensions().map(|(w, _)| w),
    );

    // [spec:tokei:sem:cli.streaming]
    if cli.streaming == Some(crate::cli::Streaming::Simple) {
        println!(
            "#{:^LANGUAGE_COLUMN_WIDTH$} {:^PATH_COLUMN_WIDTH$} {:^LINES_COLUMN_WIDTH$} {:^CODE_COLUMN_WIDTH$} {:^COMMENTS_COLUMN_WIDTH$} {:^BLANKS_COLUMN_WIDTH$}",
            "language", "path", "lines", "code", "comments", "blanks"
        );
        println!(
            "{:>LANGUAGE_COLUMN_WIDTH$} {:<PATH_COLUMN_WIDTH$} {:>LINES_COLUMN_WIDTH$} {:>CODE_COLUMN_WIDTH$} {:>COMMENTS_COLUMN_WIDTH$} {:>BLANKS_COLUMN_WIDTH$}",
            (0..10).map(|_| "#").collect::<String>(),
            (0..80).map(|_| "#").collect::<String>(),
            (0..12).map(|_| "#").collect::<String>(),
            (0..12).map(|_| "#").collect::<String>(),
            (0..12).map(|_| "#").collect::<String>(),
            (0..12).map(|_| "#").collect::<String>()
        );
    }

    let analysis = AnalysisOptions {
        fidelity: cli.fidelity,
        complexity: cli.complexity,
        entities: false,
    };
    if analysis.is_enabled() {
        languages.get_statistics_with_analysis(
            &input,
            &cli.ignored_directories(),
            &config,
            analysis,
        );
    } else {
        languages.get_statistics(&input, &cli.ignored_directories(), &config);
    }
    // [spec:tokei:sem:cli.streaming]
    if config.for_each_fn.is_some() {
        process::exit(0);
    }

    let duplication = if cli.duplicates {
        languages.get(&LanguageType::Rust).map(|language| {
            analyze_rust_duplication(
                language,
                DuplicationConfig {
                    similarity_threshold: cli.duplicate_threshold,
                    min_nodes: cli.duplicate_min_nodes,
                    min_lines: cli.duplicate_min_lines,
                },
            )
        })
    } else {
        None
    };

    // [spec:tokei:req:cli.serialization+2]
    if let Some(format) = cli.output {
        let rendered = format.print(
            &languages,
            cli.fidelity.map(|_| cli.fidelity_depth),
            duplication.as_ref(),
        )?;
        use io::Write;
        io::stdout().write_all(rendered.as_bytes())?;
        process::exit(0);
    }

    let mut printer = Printer::new(
        columns,
        cli.depth,
        cli.compact,
        cli.sort.or(config.sort),
        cli.sort_reverse,
        io::BufWriter::new(io::stdout()),
        cli.number_format,
    );

    // [spec:tokei:req:cli.tree-view+1]
    if languages.iter().any(|(_, lang)| lang.inaccurate) {
        printer.print_inaccuracy_warning()?;
    }

    let input_refs = input.iter().map(String::as_str).collect::<Vec<_>>();
    printer.print_tree(&input_refs, &languages, duplication.as_ref())?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // [spec:tokei:req:cli.config-precedence/test]
    #[test]
    fn resolve_columns_precedence_and_clamp() {
        assert_eq!(resolve_columns(Some(120), Some(100), Some(90)), 120);
        assert_eq!(resolve_columns(None, Some(100), Some(90)), 100);
        assert_eq!(resolve_columns(None, None, Some(95)), 95);
        assert_eq!(resolve_columns(None, None, None), FALLBACK_ROW_LEN);
        assert_eq!(resolve_columns(Some(40), None, None), FALLBACK_ROW_LEN);
        assert_eq!(resolve_columns(None, Some(50), None), FALLBACK_ROW_LEN);
    }
}
