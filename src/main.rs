mod cli;
mod cli_utils;
mod input;

use std::{
    error::Error,
    io::{self, Write},
    process,
};

use tokei::{
    AnalysisOptions, BLANKS_COLUMN_WIDTH, CODE_COLUMN_WIDTH, COMMENTS_COLUMN_WIDTH, Config,
    DuplicationConfig, LANGUAGE_COLUMN_WIDTH, LINES_COLUMN_WIDTH, LanguageType, Languages,
    PATH_COLUMN_WIDTH, analyze_rust_duplication,
};

use crate::{cli::Cli, cli_utils::Printer, input::add_input};

// [spec:tokei:def:cli+1]
fn main() -> Result<(), Box<dyn Error>> {
    match run() {
        Ok(()) => Ok(()),
        Err(err) => {
            if let Some(io_err) = err.downcast_ref::<io::Error>()
                && io_err.kind() == io::ErrorKind::BrokenPipe
            {
                return Ok(());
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
    if let Some(input) = cli.file_input.as_deref()
        && !add_input(input, &mut languages)
    {
        eprintln!("Error:\n Failed to parse input file: {}", input);
        process::exit(1);
    }

    let input = cli
        .input_paths()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();

    // [spec:tokei:req:cli.config-precedence+1]
    for path in &input {
        if std::fs::metadata(path).is_err() {
            eprintln!("Error: '{}' not found.", path);
            process::exit(1);
        }
    }

    // [spec:tokei:sem:cli.streaming]
    if cli.streaming == Some(crate::cli::Streaming::Simple) {
        println!(
            "#{:^LANGUAGE_COLUMN_WIDTH$} {:^PATH_COLUMN_WIDTH$} {:^LINES_COLUMN_WIDTH$} {:^CODE_COLUMN_WIDTH$} {:^COMMENTS_COLUMN_WIDTH$} {:^BLANKS_COLUMN_WIDTH$}",
            "language", "path", "lines", "code", "comments", "blanks"
        );
        println!(
            "{:>LANGUAGE_COLUMN_WIDTH$} {:<PATH_COLUMN_WIDTH$} {:>LINES_COLUMN_WIDTH$} {:>CODE_COLUMN_WIDTH$} {:>COMMENTS_COLUMN_WIDTH$} {:>BLANKS_COLUMN_WIDTH$}",
            "#".repeat(10),
            "#".repeat(80),
            "#".repeat(12),
            "#".repeat(12),
            "#".repeat(12),
            "#".repeat(12),
        );
    }

    let excluded = cli.exclude.iter().map(String::as_str).collect::<Vec<_>>();
    let analysis = AnalysisOptions {
        fidelity: cli.fidelity,
        complexity: cli.complexity,
        entities: false,
    };
    if analysis.is_enabled() {
        languages.get_statistics_with_analysis(&input, &excluded, &config, analysis);
    } else {
        languages.get_statistics(&input, &excluded, &config);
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
            cli.fidelity.map(|_| cli.fidelity_depth.unwrap_or_default()),
            duplication.as_ref(),
        )?;
        io::stdout().write_all(rendered.as_bytes())?;
        process::exit(0);
    }

    let number_format = cli.num_format.get_format()?;
    let sort = cli.sort.or(cli.rsort).or(config.sort);
    let mut printer = Printer::new(
        cli.resolved_depth(),
        cli.compact,
        sort,
        cli.rsort.is_some(),
        io::BufWriter::new(io::stdout()),
        number_format,
    );

    // [spec:tokei:req:cli.tree-view+1]
    if languages.iter().any(|(_, lang)| lang.inaccurate) {
        printer.print_inaccuracy_warning()?;
    }

    let input_refs = input.iter().map(String::as_str).collect::<Vec<_>>();
    printer.print_tree(&input_refs, &languages, duplication.as_ref())?;

    Ok(())
}
