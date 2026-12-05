//! # Tokei: Count your code quickly.
//!
//! A simple, efficient library for counting code in directories. This
//! functionality is also provided as a
//! [CLI utility](//github.com/XAMPPRocky/tokei). Tokei uses a small state
//! machine rather than regular expressions found in other code counters. Tokei
//! can accurately count a lot more edge cases such as nested comments, or
//! comment syntax inside string literals.
//!
//! # Examples
//!
//! Gets the total lines of code from all rust files in current directory,
//! and all subdirectories.
//!
//! ```no_run
//! use std::collections::BTreeMap;
//! use std::fs::File;
//! use std::io::Read;
//!
//! use tokei::{Config, Languages, LanguageType};
//!
//! // The paths to search. Accepts absolute, relative, and glob paths.
//! let paths = &["src", "tests"];
//! // Exclude any path that contains any of these strings.
//! let excluded = &["target"];
//! // `Config` allows you to configure what is searched and counted.
//! let config = Config::default();
//!
//! let mut languages = Languages::new();
//! languages.get_statistics(paths, excluded, &config);
//! let rust = &languages[&LanguageType::Rust];
//!
//! println!("Lines of code: {}", rust.code);
//! ```

#![deny(
    trivial_casts,
    trivial_numeric_casts,
    unused_variables,
    unstable_features,
    unused_import_braces,
    missing_docs
)]

#[macro_use]
extern crate log;
#[macro_use]
extern crate serde;

#[macro_use]
mod utils;
mod analysis;
/// Path and language-based file classification into code, tests, and docs.
pub mod classify;
mod config;
mod consts;
/// Typed entity counting for supported AST languages.
pub mod entities;
/// AST-aware fidelity reporting for code statistics.
pub mod fidelity;
mod language;
/// Structured machine-readable output shared by the CLI and MCP integrations.
pub mod output;
/// Rust-only extended analysis reporting.
pub mod rust_checks;
mod sort;
mod stats;
mod syntax_tree;

pub use self::{
    analysis::AnalysisOptions,
    config::Config,
    consts::*,
    entities::{
        aggregate_language_entities, aggregate_report_entities, analyze_entities, EntityCounts,
        EntityOutput, EntityReport,
    },
    fidelity::{
        aggregate_language_fidelity, aggregate_report_fidelity, FidelityDepth, FidelityMode,
        FidelityTree, PathTree, Scope, ScopeTree, SemanticKind,
    },
    language::{Language, LanguageType, Languages},
    output::{
        CategoriesOutput, ComplexityOutput, DuplicationOutput, EntitiesOutput, FidelityOutput,
        LanguageMap, MachineOutput,
    },
    rust_checks::{
        aggregate_language_complexity, aggregate_report_complexity, analyze_rust_complexity,
        analyze_rust_duplication, ComplexitySummary, DuplicateGroup, DuplicateKind,
        DuplicateMember, DuplicateScope, DuplicationConfig, DuplicationReport, DuplicationSummary,
        FunctionComplexity, RustComplexityReport,
    },
    sort::Sort,
    stats::{find_char_boundary, CodeStats, Report},
};
