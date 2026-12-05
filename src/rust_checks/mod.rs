//! Rust-only extended analysis helpers and report types.

mod complexity;
mod duplication;

// [spec:tokei:def:rust-checks]
pub use self::{
    complexity::{
        aggregate_language_complexity, aggregate_report_complexity, analyze_rust_complexity,
        ComplexitySummary, FunctionComplexity, RustComplexityReport,
    },
    duplication::{
        analyze_rust_duplication, DuplicateGroup, DuplicateKind, DuplicateMember, DuplicateScope,
        DuplicationConfig, DuplicationReport, DuplicationSummary,
    },
};
