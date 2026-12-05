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

#[cfg(test)]
mod tests {
    use tokei::{Languages, MachineOutput};

    use super::*;

    fn empty_record() -> AnalysisRecord {
        AnalysisRecord {
            output: MachineOutput::from_languages(&Languages::new(), None, None),
            cwd: PathBuf::from("/tmp"),
            resolved_paths: vec![PathBuf::from("/tmp")],
            errors: AnalysisErrors::default(),
            available_sections: AnalysisSections::default(),
        }
    }

    // [spec:tokei:def:mcp.state+1/test]
    #[test]
    fn state_evicts_oldest_records_past_capacity() {
        let mut state = AppState::new();
        for _ in 0..(MAX_ANALYSES + 2) {
            state.insert_analysis(empty_record());
        }
        assert!(state.analysis("analysis-1").is_none());
        assert!(state.analysis("analysis-2").is_none());
        assert!(state.analysis("analysis-3").is_some());
        assert!(
            state
                .analysis(&format!("analysis-{}", MAX_ANALYSES + 2))
                .is_some()
        );
    }
}
