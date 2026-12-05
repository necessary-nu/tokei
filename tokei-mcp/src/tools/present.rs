use std::path::{Component, Path};

use serde_json::{Map, Value};
use tokei::{FidelityDepth, FidelityOutput, FidelityTree, PathTree};

use crate::error::{AppError, AppResult};
use crate::state::AnalysisRecord;

use super::params::{AnalyzeDetail, AnalyzeSection, display_path};

// [spec:tokei:req:mcp.analyze.output+1]
pub(super) fn build_analysis_payload(
    record: &AnalysisRecord,
    detail: AnalyzeDetail,
    sections: &[AnalyzeSection],
) -> AppResult<Option<Value>> {
    match detail {
        AnalyzeDetail::Full => present_analysis(record).map(Some),
        AnalyzeDetail::Compact if sections.is_empty() => Ok(None),
        AnalyzeDetail::Compact => build_partial_analysis(record, sections).map(Some),
    }
}

// [spec:tokei:req:mcp.analyze.output+1]
fn build_partial_analysis(
    record: &AnalysisRecord,
    sections: &[AnalyzeSection],
) -> AppResult<Value> {
    let analysis = present_analysis(record)?;
    let mut partial = Map::new();
    let object = analysis
        .as_object()
        .ok_or_else(|| AppError::invalid_params("analysis payload must be an object"))?;

    if let Some(total) = object.get("Total") {
        partial.insert("Total".to_owned(), total.clone());
    }

    for section in sections {
        match section {
            AnalyzeSection::Languages => {
                for (key, value) in object {
                    if matches!(
                        key.as_str(),
                        "Total"
                            | "Categories"
                            | "Fidelity"
                            | "Complexity"
                            | "Entities"
                            | "Duplication"
                    ) {
                        continue;
                    }
                    partial.insert(key.clone(), value.clone());
                }
            }
            _ => {
                let key = section.json_key();
                if let Some(value) = object.get(key) {
                    partial.insert(key.to_owned(), value.clone());
                }
            }
        }
    }

    Ok(Value::Object(partial))
}

// [spec:tokei:req:mcp.analyze.output+1]
fn present_analysis(record: &AnalysisRecord) -> AppResult<Value> {
    let mut value = serde_json::to_value(&record.output)?;
    relativize_value(&mut value, &record.cwd, None);
    Ok(value)
}

// [spec:tokei:req:mcp.analyze.output+1]
fn relativize_value(value: &mut Value, cwd: &Path, parent_key: Option<&str>) {
    match value {
        Value::Object(object) => {
            let is_report = object.contains_key("stats");
            for (key, entry) in object.iter_mut() {
                let key_str = key.as_str();
                if (key_str == "path" || (key_str == "name" && is_report))
                    && entry
                        .as_str()
                        .is_some_and(|text| Path::new(text).is_absolute())
                {
                    if let Some(path) = entry.as_str() {
                        *entry = Value::String(display_path(Path::new(path), cwd));
                    }
                    continue;
                }
                relativize_value(entry, cwd, Some(key_str));
            }
        }
        Value::Array(items) => {
            for entry in items {
                relativize_value(entry, cwd, parent_key);
            }
        }
        Value::String(text) if parent_key == Some("cwd") && Path::new(text).is_absolute() => {
            *value = Value::String(display_path(Path::new(text), cwd));
        }
        _ => {}
    }
}

// [spec:tokei:req:mcp.analyze.output+1]
pub(super) fn relativize_and_truncate_fidelity(
    fidelity: &mut FidelityOutput,
    cwd: &Path,
    depth: FidelityDepth,
) {
    relativize_and_truncate_tree(&mut fidelity.totals, cwd, depth);
    for tree in fidelity.languages.values_mut() {
        relativize_and_truncate_tree(tree, cwd, depth);
    }
}

fn relativize_and_truncate_tree(tree: &mut FidelityTree, cwd: &Path, depth: FidelityDepth) {
    for scope in tree.scopes.values_mut() {
        if let Some(path_tree) = scope.path.take() {
            scope.path = Some(strip_cwd_prefix(path_tree, cwd));
        }
        for kind_tree in scope.kinds.values_mut() {
            let taken = std::mem::take(kind_tree);
            *kind_tree = strip_cwd_prefix(taken, cwd);
        }
    }
    *tree = tree.truncate_paths(depth);
}

// [spec:tokei:req:mcp.analyze.output+1]
pub(super) fn strip_cwd_prefix(mut tree: PathTree, cwd: &Path) -> PathTree {
    let components = cwd
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>();
    for component in components {
        let Some(next) = tree.children.remove(&component) else {
            break;
        };
        tree = next;
    }
    tree
}
