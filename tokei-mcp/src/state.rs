use std::collections::HashMap;
use std::path::PathBuf;

use tokei::MachineOutput;

// [spec:tokei:def:mcp.state]
#[derive(Debug, Clone)]
pub struct AnalysisRecord {
    pub output: MachineOutput,
    pub cwd: PathBuf,
    pub resolved_paths: Vec<PathBuf>,
    pub errors: AnalysisErrors,
    pub available_sections: AnalysisSections,
}

#[derive(Debug, Clone, Default)]
pub struct AnalysisErrors {
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SectionStatus {
    pub requested: bool,
    pub present: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct AnalysisSections {
    pub fidelity: SectionStatus,
    pub complexity: SectionStatus,
    pub entities: SectionStatus,
    pub duplication: SectionStatus,
}

// [spec:tokei:def:mcp.state]
#[derive(Debug, Default)]
pub struct AppState {
    next_analysis_id: u64,
    analyses: HashMap<String, AnalysisRecord>,
}

// [spec:tokei:def:mcp.state]
impl AppState {
    pub fn new() -> Self {
        Self {
            next_analysis_id: 1,
            analyses: HashMap::new(),
        }
    }

    pub fn insert_analysis(&mut self, record: AnalysisRecord) -> String {
        let id = format!("analysis-{}", self.next_analysis_id);
        self.next_analysis_id += 1;
        self.analyses.insert(id.clone(), record);
        id
    }

    pub fn analysis(&self, id: &str) -> Option<&AnalysisRecord> {
        self.analyses.get(id)
    }
}
