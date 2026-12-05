use crate::fidelity::FidelityMode;

/// Options for extended code analysis during file scanning.
// [spec:tokei:def:walk.sort-and-analysis-options]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct AnalysisOptions {
    /// Optional AST-aware fidelity mode.
    pub fidelity: Option<FidelityMode>,
    /// Whether to collect Rust cyclomatic complexity information.
    pub complexity: bool,
    /// Whether to collect typed entity counts for supported AST languages.
    pub entities: bool,
}

impl AnalysisOptions {
    /// Returns whether any extended analysis is enabled.
    // [spec:tokei:def:walk.sort-and-analysis-options]
    #[must_use]
    pub const fn is_enabled(self) -> bool {
        self.fidelity.is_some() || self.complexity || self.entities
    }
}
