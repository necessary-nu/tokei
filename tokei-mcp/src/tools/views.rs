use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::error::{AppError, AppResult};
use crate::state::{AnalysisRecord, AppState};

use super::params::{SortMetric, display_path, parse_sort, parse_usize, required_analysis_id};
use super::rollup::{
    available_sections_value, build_directory_rollups, build_fidelity_summary, complexity_hotspots,
    duplicate_hotspots, entity_summary_value, file_records, sort_objects, test_locations,
    top_files, top_languages,
};

// [spec:tokei:def:mcp.state+1]
// [spec:tokei:req:mcp.error]
fn lookup_analysis<'a>(state: &'a AppState, analysis_id: &str) -> AppResult<&'a AnalysisRecord> {
    let Some(record) = state.analysis(analysis_id) else {
        return Err(AppError::invalid_params(format!(
            "unknown analysisId: {analysis_id}"
        )));
    };
    Ok(record)
}

// [spec:tokei:req:mcp.summary+1]
pub(super) async fn tokei_summary(
    state: Arc<Mutex<AppState>>,
    arguments: &Value,
) -> AppResult<Value> {
    let analysis_id = required_analysis_id(arguments)?;
    let sort = parse_sort(arguments)?;
    let limit = parse_usize(arguments, "limit")?.unwrap_or(10);

    let state = state.lock().await;
    let record = lookup_analysis(&state, analysis_id)?;
    let output = &record.output;

    let total = json!({
        "lines": output.totals.lines(),
        "code": output.totals.code,
        "comments": output.totals.comments,
        "blanks": output.totals.blanks,
    });

    let mut languages = output
        .languages
        .iter()
        .map(|(language_type, language)| {
            let summary = language.summarise();
            json!({
                "language": language_type.name(),
                "files": language.reports.len(),
                "lines": summary.lines(),
                "code": summary.code,
                "comments": summary.comments,
                "blanks": summary.blanks,
                "inaccurate": summary.inaccurate,
            })
        })
        .collect::<Vec<_>>();
    sort_objects(&mut languages, sort, "language");
    languages.truncate(limit);

    let mut files = output
        .languages
        .iter()
        .flat_map(|(language_type, language)| {
            language.reports.iter().map(move |report| {
                json!({
                    "language": language_type.name(),
                    "path": display_path(&report.name, &record.cwd),
                    "lines": report.stats.lines(),
                    "code": report.stats.code,
                    "comments": report.stats.comments,
                    "blanks": report.stats.blanks,
                })
            })
        })
        .collect::<Vec<_>>();
    sort_objects(&mut files, sort, "path");
    files.truncate(limit);

    let mut missing_sections = Vec::new();
    let mut complexity_functions = complexity_hotspots(record);
    if output.complexity.is_none() {
        missing_sections.push("complexity".to_owned());
    }
    complexity_functions.truncate(limit);

    let mut duplicate_groups = duplicate_hotspots(record);
    if output.duplication.is_none() {
        missing_sections.push("duplication".to_owned());
    }
    sort_objects(&mut duplicate_groups, SortMetric::Lines, "kind");
    duplicate_groups.truncate(limit);

    let fidelity_summary = output.fidelity.as_ref().map(build_fidelity_summary);
    if fidelity_summary.is_none() {
        missing_sections.push("fidelity".to_owned());
    }
    let entity_summary = output
        .entities
        .as_ref()
        .map(|entities| entity_summary_value(&entities.totals));
    if entity_summary.is_none() {
        missing_sections.push("entities".to_owned());
    }

    Ok(json!({
        "analysisId": analysis_id,
        "total": total,
        "topLanguages": languages,
        "topFiles": files,
        "entitySummary": entity_summary,
        "topComplexityFunctions": complexity_functions,
        "topDuplicateGroups": duplicate_groups,
        "fidelitySummary": fidelity_summary,
        "availableSections": available_sections_value(record.available_sections),
        "errors": { "warnings": record.errors.warnings },
        "missingSections": missing_sections,
        "paths": record.resolved_paths.iter().map(|path| display_path(path, &record.cwd)).collect::<Vec<_>>(),
    }))
}

// [spec:tokei:def:mcp.discovery+1]
pub(super) async fn tokei_discovery(
    state: Arc<Mutex<AppState>>,
    arguments: &Value,
) -> AppResult<Value> {
    let analysis_id = required_analysis_id(arguments)?;
    let max_depth = parse_usize(arguments, "maxDepth")?.unwrap_or(3);
    let limit = parse_usize(arguments, "limit")?.unwrap_or(10);

    let state = state.lock().await;
    let record = lookup_analysis(&state, analysis_id)?;
    let directories = build_directory_rollups(record, max_depth, limit, false);
    let largest_files = top_files(record, SortMetric::Code, limit);
    let test_locations = test_locations(record, limit);
    let languages = top_languages(record, SortMetric::Code, limit);

    Ok(json!({
        "analysisId": analysis_id,
        "profile": {
            "files": file_records(record).len(),
            "languages": record.output.languages.len(),
            "lines": record.output.totals.lines(),
            "code": record.output.totals.code,
            "comments": record.output.totals.comments,
            "blanks": record.output.totals.blanks,
            "paths": record.resolved_paths.iter().map(|path| display_path(path, &record.cwd)).collect::<Vec<_>>(),
        },
        "languages": languages,
        "directories": directories,
        "largestFiles": largest_files,
        "testLocations": test_locations,
        "entityTotals": record
            .output
            .entities
            .as_ref()
            .map(|entities| entity_summary_value(&entities.totals)),
        "availableSections": available_sections_value(record.available_sections),
        "errors": { "warnings": record.errors.warnings },
    }))
}

// [spec:tokei:sem:mcp.refactor+1]
pub(super) async fn tokei_refactor(
    state: Arc<Mutex<AppState>>,
    arguments: &Value,
) -> AppResult<Value> {
    let analysis_id = required_analysis_id(arguments)?;
    let limit = parse_usize(arguments, "limit")?.unwrap_or(10);

    let state = state.lock().await;
    let record = lookup_analysis(&state, analysis_id)?;
    let largest_files = top_files(record, SortMetric::Code, limit);
    let complexity = complexity_hotspots(record)
        .into_iter()
        .take(limit)
        .collect::<Vec<_>>();
    let duplicates = duplicate_hotspots(record)
        .into_iter()
        .take(limit)
        .collect::<Vec<_>>();
    let test_footprint = build_directory_rollups(record, 3, limit, true);
    let mut missing_sections = Vec::new();
    if record.output.complexity.is_none() {
        missing_sections.push("complexity");
    }
    if record.output.duplication.is_none() {
        missing_sections.push("duplication");
    }
    if record.output.entities.is_none() {
        missing_sections.push("entities");
    }

    Ok(json!({
        "analysisId": analysis_id,
        "largeFiles": largest_files,
        "complexityHotspots": complexity,
        "duplicateHotspots": duplicates,
        "testFootprintByDirectory": test_footprint,
        "entityTotals": record
            .output
            .entities
            .as_ref()
            .map(|entities| entity_summary_value(&entities.totals)),
        "availableSections": available_sections_value(record.available_sections),
        "missingSections": missing_sections,
        "errors": { "warnings": record.errors.warnings },
    }))
}

// [spec:tokei:def:mcp.porting]
pub(super) async fn tokei_porting(
    state: Arc<Mutex<AppState>>,
    arguments: &Value,
) -> AppResult<Value> {
    let analysis_id = required_analysis_id(arguments)?;
    let max_depth = parse_usize(arguments, "maxDepth")?.unwrap_or(3);
    let limit = parse_usize(arguments, "limit")?.unwrap_or(10);

    let state = state.lock().await;
    let record = lookup_analysis(&state, analysis_id)?;

    Ok(json!({
        "analysisId": analysis_id,
        "snapshot": {
            "total": {
                "lines": record.output.totals.lines(),
                "code": record.output.totals.code,
                "comments": record.output.totals.comments,
                "blanks": record.output.totals.blanks,
            },
            "languages": top_languages(record, SortMetric::Code, limit),
            "directories": build_directory_rollups(record, max_depth, limit, false),
            "largestFiles": top_files(record, SortMetric::Code, limit),
            "testLocations": test_locations(record, limit),
            "entityTotals": record
                .output
                .entities
                .as_ref()
                .map(|entities| entity_summary_value(&entities.totals)),
        },
        "availableSections": available_sections_value(record.available_sections),
        "errors": { "warnings": record.errors.warnings },
        "paths": record.resolved_paths.iter().map(|path| display_path(path, &record.cwd)).collect::<Vec<_>>(),
    }))
}
