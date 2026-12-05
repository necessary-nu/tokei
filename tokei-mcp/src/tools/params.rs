use std::path::{Path, PathBuf};

use serde_json::Value;
use tokei::FidelityDepth;

use crate::error::{AppError, AppResult};

#[derive(Clone, Copy)]
pub(super) enum SortMetric {
    Code,
    Lines,
    Comments,
    Blanks,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum AnalyzeDetail {
    Compact,
    Full,
}

impl AnalyzeDetail {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Full => "full",
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum AnalyzeSection {
    Languages,
    Fidelity,
    Complexity,
    Entities,
    Duplication,
}

impl AnalyzeSection {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Languages => "languages",
            Self::Fidelity => "fidelity",
            Self::Complexity => "complexity",
            Self::Entities => "entities",
            Self::Duplication => "duplication",
        }
    }

    pub(super) fn json_key(self) -> &'static str {
        match self {
            Self::Languages => "",
            Self::Fidelity => "Fidelity",
            Self::Complexity => "Complexity",
            Self::Entities => "Entities",
            Self::Duplication => "Duplication",
        }
    }
}

pub(super) fn required_analysis_id(arguments: &Value) -> AppResult<&str> {
    let Some(id) = arguments.get("analysisId").and_then(Value::as_str) else {
        return Err(AppError::invalid_params("analysisId is required"));
    };
    Ok(id)
}

// [spec:tokei:req:mcp.analyze.validation+1]
pub(super) fn parse_detail(arguments: &Value) -> AppResult<AnalyzeDetail> {
    match arguments.get("detail") {
        None | Some(Value::Null) => Ok(AnalyzeDetail::Compact),
        Some(Value::String(value)) => match value.as_str() {
            "full" => Ok(AnalyzeDetail::Full),
            "compact" => Ok(AnalyzeDetail::Compact),
            other => Err(AppError::invalid_params(format!(
                "unsupported detail: {other}"
            ))),
        },
        Some(_) => Err(AppError::invalid_params(
            "detail must be \"compact\" or \"full\"",
        )),
    }
}

// [spec:tokei:req:mcp.analyze.validation+1]
pub(super) fn parse_analysis_sections(arguments: &Value) -> AppResult<Vec<AnalyzeSection>> {
    let mut sections = Vec::new();
    let Some(items) = arguments.get("sections") else {
        return Ok(sections);
    };
    if items.is_null() {
        return Ok(sections);
    }
    let Some(items) = items.as_array() else {
        return Err(AppError::invalid_params("sections must be an array"));
    };

    for item in items {
        let Some(name) = item.as_str() else {
            return Err(AppError::invalid_params("sections entries must be strings"));
        };
        let section = match name {
            "languages" => AnalyzeSection::Languages,
            "fidelity" => AnalyzeSection::Fidelity,
            "complexity" => AnalyzeSection::Complexity,
            "entities" => AnalyzeSection::Entities,
            "duplication" => AnalyzeSection::Duplication,
            other => {
                return Err(AppError::invalid_params(format!(
                    "unsupported section: {other}"
                )));
            }
        };
        if !sections.contains(&section) {
            sections.push(section);
        }
    }

    Ok(sections)
}

// [spec:tokei:req:mcp.summary+1]
// [spec:tokei:req:mcp.analyze.validation+1]
pub(super) fn parse_sort(arguments: &Value) -> AppResult<SortMetric> {
    match arguments.get("sortBy") {
        None | Some(Value::Null) => Ok(SortMetric::Code),
        Some(Value::String(value)) => match value.as_str() {
            "lines" => Ok(SortMetric::Lines),
            "comments" => Ok(SortMetric::Comments),
            "blanks" => Ok(SortMetric::Blanks),
            "code" => Ok(SortMetric::Code),
            other => Err(AppError::invalid_params(format!(
                "unsupported sortBy: {other}"
            ))),
        },
        Some(_) => Err(AppError::invalid_params(
            "sortBy must be \"code\", \"lines\", \"comments\", or \"blanks\"",
        )),
    }
}

// [spec:tokei:req:mcp.analyze.validation+1]
pub(super) fn parse_string_list(arguments: &Value, key: &str) -> AppResult<Vec<String>> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let Some(text) = item.as_str() else {
                    return Err(AppError::invalid_params(format!(
                        "{key} entries must be strings"
                    )));
                };
                out.push(text.to_owned());
            }
            Ok(out)
        }
        Some(_) => Err(AppError::invalid_params(format!(
            "{key} must be an array of strings"
        ))),
    }
}

// [spec:tokei:req:mcp.analyze.validation+1]
pub(super) fn parse_usize(arguments: &Value, key: &str) -> AppResult<Option<usize>> {
    match arguments.get(key) {
        Some(Value::Number(value)) => value
            .as_u64()
            .ok_or_else(|| {
                AppError::invalid_params(format!("{key} must be a non-negative integer"))
            })
            .and_then(|value| {
                value
                    .try_into()
                    .map_err(|_| AppError::invalid_params(format!("{key} is too large")))
            })
            .map(Some),
        Some(Value::Null) | None => Ok(None),
        Some(_) => Err(AppError::invalid_params(format!(
            "{key} must be a non-negative integer"
        ))),
    }
}

// [spec:tokei:req:mcp.analyze.validation+1]
pub(super) fn parse_bool(arguments: &Value, key: &str) -> AppResult<Option<bool>> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(flag)) => Ok(Some(*flag)),
        Some(_) => Err(AppError::invalid_params(format!("{key} must be a boolean"))),
    }
}

// [spec:tokei:req:mcp.analyze.validation+1]
pub(super) fn parse_duplicate_threshold(arguments: &Value) -> AppResult<f64> {
    let threshold = match arguments.get("duplicateThreshold") {
        None | Some(Value::Null) => 0.8,
        Some(Value::Number(value)) => value.as_f64().ok_or_else(|| {
            AppError::invalid_params("duplicateThreshold must be a finite number")
        })?,
        Some(_) => {
            return Err(AppError::invalid_params(
                "duplicateThreshold must be a number between 0.0 and 1.0",
            ));
        }
    };
    if !(0.0..=1.0).contains(&threshold) {
        return Err(AppError::invalid_params(
            "duplicateThreshold must be between 0.0 and 1.0",
        ));
    }
    Ok(threshold)
}

// [spec:tokei:req:mcp.analyze.execution]
pub(super) fn resolve_path(cwd: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

pub(super) fn format_fidelity_depth(depth: FidelityDepth) -> String {
    match depth {
        FidelityDepth::Levels(levels) => levels.to_string(),
        FidelityDepth::File => "file".to_owned(),
    }
}

// [spec:tokei:def:mcp.discovery+1]
pub(super) fn display_path(path: &Path, cwd: &Path) -> String {
    match path.strip_prefix(cwd) {
        Ok(relative) if relative.as_os_str().is_empty() => ".".to_owned(),
        Ok(relative) => relative.display().to_string(),
        Err(_) => path.display().to_string(),
    }
}
