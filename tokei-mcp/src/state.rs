use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use tokei::MachineOutput;

const MAX_ANALYSES: usize = 64;

// [spec:tokei:def:mcp.state+1]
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

// [spec:tokei:def:mcp.state+1]
#[derive(Debug, Default)]
pub struct AppState {
    next_analysis_id: u64,
    analyses: HashMap<String, AnalysisRecord>,
    order: VecDeque<String>,
}

// [spec:tokei:def:mcp.state+1]
impl AppState {
    pub fn new() -> Self {
        Self {
            next_analysis_id: 1,
            analyses: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn insert_analysis(&mut self, record: AnalysisRecord) -> String {
        while self.analyses.len() >= MAX_ANALYSES {
            if let Some(oldest) = self.order.pop_front() {
                self.analyses.remove(&oldest);
            } else {
                break;
            }
        }
        let id = format!("analysis-{}", self.next_analysis_id);
        self.next_analysis_id += 1;
        self.analyses.insert(id.clone(), record);
        self.order.push_back(id.clone());
        id
    }

    pub fn analysis(&self, id: &str) -> Option<&AnalysisRecord> {
        self.analyses.get(id)
    }
}
