use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use rust_mcp_sdk::schema::{CallToolResult, ContentBlock, Tool, ToolInputSchema};
use serde_json::{Map, Value, json};
use tokei::{
    AnalysisOptions, Config, DuplicationConfig, FidelityDepth, FidelityMode, LanguageType,
    Languages, MachineOutput, PathTree, Scope, analyze_rust_duplication,
};
use tokio::sync::Mutex;

use crate::error::{AppError, AppResult};
use crate::state::{AnalysisErrors, AnalysisRecord, AnalysisSections, AppState, SectionStatus};

// [spec:tokei:def:mcp]
pub fn mcp_tool_response(result: Value) -> CallToolResult {
    let text = serde_json::to_string_pretty(&result).unwrap_or_else(|_| "{}".to_owned());
    let structured = match result {
        Value::Object(map) => Some(map),
        other => {
            let mut map = serde_json::Map::new();
            map.insert("value".to_owned(), other);
            Some(map)
        }
    };
    CallToolResult {
        content: vec![ContentBlock::text_content(text)],
        is_error: None,
        meta: None,
        structured_content: structured,
    }
}

// [spec:tokei:def:mcp]
pub fn tool_descriptors() -> Vec<Tool> {
    vec![
        tool(
            "tokei_languages",
            "List all languages tokei can count and their file extensions. Use to check if a language is supported before running analyze.",
            json!({
                "type": "object",
                "properties": {}
            }),
        ),
        tool(
            "tokei_analyze",
            "Required first step: run tokei analysis on one or more paths. Returns a cached analysisId for the view tools (summary/discovery/refactor/porting). By default, separates test from production code via fidelity='tests'. Pass entities=true for function/type/test counts, complexity=true for cyclomatic metrics, duplicates=true for Rust AST duplication detection.",
            json!({
                "type": "object",
                "required": ["cwd"],
                "properties": {
                    "cwd": { "type": "string", "description": "Absolute path to the repository root to analyze." },
                    "paths": { "type": "array", "items": { "type": "string" } },
                    "exclude": { "type": "array", "items": { "type": "string" } },
                    "hidden": { "type": "boolean" },
                    "noIgnore": { "type": "boolean" },
                    "noIgnoreParent": { "type": "boolean" },
                    "noIgnoreDot": { "type": "boolean" },
                    "noIgnoreVcs": { "type": "boolean" },
                    "types": { "type": "array", "items": { "type": "string" } },
                    "fidelity": {
                        "type": "string",
                        "enum": ["tests", "semantic"],
                        "description": "AST-aware reporting mode (defaults to 'tests'). 'tests' separates test from production code; 'semantic' additionally classifies lines as imports/declarations/executable/misc."
                    },
                    "fidelityDepth": {
                        "oneOf": [
                            { "type": "string", "enum": ["file"] },
                            { "type": "integer", "minimum": 0 }
                        ],
                        "description": "Maximum path depth to render in fidelity trees. Integer for component count, 'file' for individual files."
                    },
                    "detail": { "type": "string", "enum": ["compact", "full"] },
                    "sections": {
                        "type": "array",
                        "items": {
                            "type": "string",
                            "enum": ["languages", "fidelity", "complexity", "entities", "duplication"]
                        }
                    },
                    "complexity": { "type": "boolean" },
                    "entities": { "type": "boolean" },
                    "duplicates": { "type": "boolean" },
                    "duplicateThreshold": { "type": "number" },
                    "duplicateMinNodes": { "type": "integer" },
                    "duplicateMinLines": { "type": "integer" }
                }
            }),
        ),
        tool(
            "tokei_summary",
            "Headline numbers from a prior tokei_analyze call: top N languages, top N files, entity totals, complexity hotspots, duplicate groups. Use when you want the quick rollup.",
            json!({
                "type": "object",
                "properties": {
                    "analysisId": { "type": "string" },
                    "sortBy": { "type": "string", "enum": ["code", "lines", "comments", "blanks"] },
                    "limit": { "type": "integer" }
                },
                "required": ["analysisId"]
            }),
        ),
        tool(
            "tokei_discovery",
            "Codebase shape for onboarding to a new repo: language mix, directory tree with test distribution, largest files, entity counts. Best with fidelity='tests' (the default).",
            json!({
                "type": "object",
                "properties": {
                    "analysisId": { "type": "string" },
                    "maxDepth": { "type": "integer" },
                    "limit": { "type": "integer" }
                },
                "required": ["analysisId"]
            }),
        ),
        tool(
            "tokei_refactor",
            "Hotspot report for planning refactors: complex functions (cyclomatic), duplicate groups, large files, test footprint by directory. Requires complexity=true and/or duplicates=true on the analyze call.",
            json!({
                "type": "object",
                "properties": {
                    "analysisId": { "type": "string" },
                    "limit": { "type": "integer" }
                },
                "required": ["analysisId"]
            }),
        ),
        tool(
            "tokei_quick",
            "One-shot analyze + summary for the common 'just give me the numbers' case. Runs analysis with fidelity='tests' and entities=true, then returns the summary view. Use this when you don't need the analysisId for follow-up view calls.",
            json!({
                "type": "object",
                "required": ["cwd"],
                "properties": {
                    "cwd": { "type": "string", "description": "Absolute path to the repository root to analyze." },
                    "paths": { "type": "array", "items": { "type": "string" } },
                    "exclude": { "type": "array", "items": { "type": "string" } },
                    "types": { "type": "array", "items": { "type": "string" } },
                    "limit": { "type": "integer" }
                }
            }),
        ),
        tool(
            "tokei_porting",
            "Stable snapshot for before/after comparison during porting work: language mix, directory rollups, file sizes, tests, entities. Use with consistent `limit` across runs to diff the numbers.",
            json!({
                "type": "object",
                "properties": {
                    "analysisId": { "type": "string" },
                    "maxDepth": { "type": "integer" },
                    "limit": { "type": "integer" }
                },
                "required": ["analysisId"]
            }),
        ),
    ]
}

// [spec:tokei:def:mcp]
// [spec:tokei:req:mcp.error]
pub async fn handle_tool_call(
    state: Arc<Mutex<AppState>>,
    name: &str,
    arguments: Value,
) -> AppResult<Value> {
    match name {
        "tokei_languages" => tokei_languages(&arguments),
        "tokei_analyze" => tokei_analyze(state, &arguments).await,
        "tokei_quick" => tokei_quick(state, &arguments).await,
        "tokei_summary" => tokei_summary(state, &arguments).await,
        "tokei_discovery" => tokei_discovery(state, &arguments).await,
        "tokei_refactor" => tokei_refactor(state, &arguments).await,
        "tokei_porting" => tokei_porting(state, &arguments).await,
        _ => Err(AppError::invalid_params(format!("unknown tool: {name}"))),
    }
}

fn tool(name: &str, description: &str, input_schema: Value) -> Tool {
    let schema: ToolInputSchema =
        serde_json::from_value(input_schema).expect("valid tool input schema");
    Tool {
        name: name.to_owned(),
        description: Some(description.to_owned()),
        input_schema: schema,
        annotations: None,
        execution: None,
        icons: Vec::new(),
        meta: None,
        output_schema: None,
        title: None,
    }
}

// [spec:tokei:def:mcp.languages]
fn tokei_languages(_arguments: &Value) -> AppResult<Value> {
    let languages = LanguageType::list()
        .into_iter()
        .map(|(language, extensions)| {
            json!({
                "language": language.name(),
                "extensions": extensions,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "languages": languages,
        "count": languages.len(),
    }))
}

// [spec:tokei:req:mcp.analyze.validation]
// [spec:tokei:req:mcp.analyze.execution]
async fn tokei_analyze(state: Arc<Mutex<AppState>>, arguments: &Value) -> AppResult<Value> {
    let cwd = arguments
        .get("cwd")
        .and_then(Value::as_str)
        .ok_or_else(|| {
            AppError::invalid_params(
                "cwd is required: pass an absolute path to the repository root",
            )
        })?;
    let cwd = PathBuf::from(cwd);
    if !cwd.is_absolute() {
        return Err(AppError::invalid_params(format!(
            "cwd must be an absolute path, got: {}",
            cwd.display()
        )));
    }
    let paths = parse_string_list(arguments, "paths");
    let paths = if paths.is_empty() {
        vec![PathBuf::from(".")]
    } else {
        paths.into_iter().map(PathBuf::from).collect::<Vec<_>>()
    };
    let resolved_paths = paths
        .into_iter()
        .map(|path| resolve_path(&cwd, &path))
        .collect::<Vec<_>>();
    for path in &resolved_paths {
        if !path.exists() {
            return Err(AppError::invalid_params(format!(
                "input path not found: {}",
                display_path(path, &cwd)
            )));
        }
    }

    let exclude = parse_string_list(arguments, "exclude");
    let exclude_refs = exclude.iter().map(String::as_str).collect::<Vec<_>>();

    let fidelity = match arguments.get("fidelity") {
        Some(Value::String(value)) => Some(value.parse::<FidelityMode>().map_err(|_| {
            AppError::invalid_params(format!(
                "unsupported fidelity: {value}; valid values are \"tests\" or \"semantic\""
            ))
        })?),
        Some(Value::Null) | None => Some(FidelityMode::Tests),
        Some(_) => {
            return Err(AppError::invalid_params(
                "fidelity must be \"tests\" or \"semantic\"",
            ));
        }
    };
    let fidelity_depth = match arguments.get("fidelityDepth") {
        Some(Value::String(value)) => Some(value.parse::<FidelityDepth>().map_err(|_| {
            AppError::invalid_params(format!(
                "unsupported fidelityDepth: {value}; use \"file\" or a non-negative integer"
            ))
        })?),
        Some(Value::Number(value)) => Some(
            value
                .as_u64()
                .ok_or_else(|| {
                    AppError::invalid_params("fidelityDepth must be a non-negative integer")
                })?
                .try_into()
                .map(FidelityDepth::Levels)
                .map_err(|_| AppError::invalid_params("fidelityDepth is too large"))?,
        ),
        Some(Value::Null) | None => None,
        Some(_) => {
            return Err(AppError::invalid_params(
                "fidelityDepth must be \"file\" or a non-negative integer",
            ));
        }
    };
    let complexity = arguments
        .get("complexity")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let detail = parse_detail(arguments)?;
    let selected_sections = parse_analysis_sections(arguments)?;
    if detail == AnalyzeDetail::Full && !selected_sections.is_empty() {
        return Err(AppError::invalid_params(
            "sections can only be used with detail=\"compact\"",
        ));
    }
    let entities = arguments
        .get("entities")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let duplicates = arguments
        .get("duplicates")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let duplicate_threshold = arguments
        .get("duplicateThreshold")
        .and_then(Value::as_f64)
        .unwrap_or(0.8);
    if !(0.0..=1.0).contains(&duplicate_threshold) {
        return Err(AppError::invalid_params(
            "duplicateThreshold must be between 0.0 and 1.0",
        ));
    }
    let duplicate_min_nodes = parse_usize(arguments, "duplicateMinNodes")?.unwrap_or(10);
    let duplicate_min_lines = parse_usize(arguments, "duplicateMinLines")?.unwrap_or(0);

    let types = parse_string_list(arguments, "types")
        .into_iter()
        .map(|name| {
            name.parse::<LanguageType>()
                .map_err(AppError::invalid_params)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let config = Config {
        hidden: bool_flag(arguments, "hidden"),
        no_ignore: bool_flag(arguments, "noIgnore"),
        no_ignore_parent: bool_flag(arguments, "noIgnoreParent"),
        no_ignore_dot: bool_flag(arguments, "noIgnoreDot"),
        no_ignore_vcs: bool_flag(arguments, "noIgnoreVcs"),
        types: (!types.is_empty()).then_some(types),
        ..Config::default()
    };

    let analysis_options = AnalysisOptions {
        fidelity,
        complexity,
        entities,
    };
    let mut languages = Languages::new();
    if analysis_options.is_enabled() {
        languages.get_statistics_with_analysis(
            &resolved_paths,
            &exclude_refs,
            &config,
            analysis_options,
        );
    } else {
        languages.get_statistics(&resolved_paths, &exclude_refs, &config);
    }

    let duplication = if duplicates {
        languages.get(&LanguageType::Rust).map(|language| {
            analyze_rust_duplication(
                language,
                DuplicationConfig {
                    similarity_threshold: duplicate_threshold,
                    min_nodes: duplicate_min_nodes,
                    min_lines: duplicate_min_lines,
                },
            )
        })
    } else {
        None
    };

    let errors = AnalysisErrors {
        warnings: duplication
            .as_ref()
            .map(|report| report.warnings.clone())
            .unwrap_or_default(),
    };
    let output = MachineOutput::from_languages(
        &languages,
        fidelity.map(|_| fidelity_depth.unwrap_or_default()),
        duplication.as_ref(),
    );
    let available_sections = AnalysisSections {
        fidelity: SectionStatus {
            requested: fidelity.is_some(),
            present: output.fidelity.is_some(),
        },
        complexity: SectionStatus {
            requested: complexity,
            present: output.complexity.is_some(),
        },
        entities: SectionStatus {
            requested: entities,
            present: output.entities.is_some(),
        },
        duplication: SectionStatus {
            requested: duplicates,
            present: output.duplication.is_some(),
        },
    };
    let record = AnalysisRecord {
        output,
        cwd: cwd.clone(),
        resolved_paths: resolved_paths.clone(),
        errors: errors.clone(),
        available_sections,
    };

    let mut state = state.lock().await;
    let analysis_id = state.insert_analysis(record.clone());
    let analysis = build_analysis_payload(&record, detail, &selected_sections)?;
    let language_limit = record.output.languages.len().max(1);

    let mut response = Map::new();
    response.insert("analysisId".to_owned(), Value::String(analysis_id));
    response.insert(
        "total".to_owned(),
        json!({
            "lines": record.output.totals.lines(),
            "code": record.output.totals.code,
            "comments": record.output.totals.comments,
            "blanks": record.output.totals.blanks,
        }),
    );
    response.insert(
        "languages".to_owned(),
        Value::Array(top_languages(&record, SortMetric::Code, language_limit)),
    );
    if let Some(analysis) = analysis {
        response.insert("analysis".to_owned(), analysis);
    }
    response.insert(
        "availableSections".to_owned(),
        available_sections_value(record.available_sections),
    );
    response.insert("errors".to_owned(), errors_value(&record.errors));
    response.insert(
        "options".to_owned(),
        json!({
            "cwd": cwd.display().to_string(),
            "paths": resolved_paths.iter().map(|path| display_path(path, &cwd)).collect::<Vec<_>>(),
            "exclude": exclude,
            "hidden": config.hidden.unwrap_or(false),
            "noIgnore": config.no_ignore.unwrap_or(false),
            "noIgnoreParent": config.no_ignore_parent.unwrap_or(false),
            "noIgnoreDot": config.no_ignore_dot.unwrap_or(false),
            "noIgnoreVcs": config.no_ignore_vcs.unwrap_or(false),
            "types": config.types.as_ref().map(|items| items.iter().map(|language| language.name()).collect::<Vec<_>>()).unwrap_or_default(),
            "fidelity": fidelity.map(|mode| mode.to_string()),
            "fidelityDepth": fidelity.map(|_| format_fidelity_depth(fidelity_depth.unwrap_or_default())),
            "detail": detail.as_str(),
            "sections": selected_sections
                .iter()
                .map(|section| section.as_str())
                .collect::<Vec<_>>(),
            "complexity": complexity,
            "entities": entities,
            "duplicates": duplicates,
            "duplicateThreshold": duplicate_threshold,
            "duplicateMinNodes": duplicate_min_nodes,
            "duplicateMinLines": duplicate_min_lines
        }),
    );

    Ok(Value::Object(response))
}

// [spec:tokei:sem:mcp.quick]
async fn tokei_quick(state: Arc<Mutex<AppState>>, arguments: &Value) -> AppResult<Value> {
    // Compose analyze + summary. Inject sensible defaults for the "give me the numbers" case.
    let mut analyze_args = match arguments {
        Value::Object(map) => map.clone(),
        _ => {
            return Err(AppError::invalid_params(
                "tokei_quick arguments must be an object",
            ));
        }
    };
    // Forwarded as-is: cwd, paths, exclude, types.
    // Strip fields that don't apply to analyze.
    let limit = analyze_args.remove("limit");
    // Apply quick-mode defaults.
    analyze_args.entry("fidelity").or_insert(json!("tests"));
    analyze_args.entry("entities").or_insert(json!(true));

    let analyze_result = tokei_analyze(state.clone(), &Value::Object(analyze_args)).await?;
    let analysis_id = analyze_result
        .get("analysisId")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::invalid_params("tokei_analyze did not return analysisId"))?
        .to_owned();

    let mut summary_args = Map::new();
    summary_args.insert("analysisId".to_owned(), Value::String(analysis_id));
    if let Some(limit) = limit {
        summary_args.insert("limit".to_owned(), limit);
    }
    tokei_summary(state, &Value::Object(summary_args)).await
}

// [spec:tokei:req:mcp.summary]
async fn tokei_summary(state: Arc<Mutex<AppState>>, arguments: &Value) -> AppResult<Value> {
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
    if complexity_functions.is_empty() {
        missing_sections.push("complexity".to_owned());
    }
    complexity_functions.truncate(limit);

    let mut duplicate_groups = duplicate_hotspots(record);
    if duplicate_groups.is_empty() {
        missing_sections.push("duplication".to_owned());
    }
    sort_objects(&mut duplicate_groups, SortMetric::Lines, "kind");
    duplicate_groups.truncate(limit);

    let fidelity_summary = output
        .fidelity
        .as_ref()
        .map(|fidelity| build_fidelity_summary(fidelity, &record.cwd));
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
        "errors": errors_value(&record.errors),
        "missingSections": missing_sections,
        "paths": record.resolved_paths.iter().map(|path| display_path(path, &record.cwd)).collect::<Vec<_>>(),
    }))
}

// [spec:tokei:def:mcp.discovery]
async fn tokei_discovery(state: Arc<Mutex<AppState>>, arguments: &Value) -> AppResult<Value> {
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
        "errors": errors_value(&record.errors),
    }))
}

// [spec:tokei:sem:mcp.refactor]
async fn tokei_refactor(state: Arc<Mutex<AppState>>, arguments: &Value) -> AppResult<Value> {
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
    if complexity.is_empty() {
        missing_sections.push("complexity");
    }
    if duplicates.is_empty() {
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
        "errors": errors_value(&record.errors),
    }))
}

// [spec:tokei:def:mcp.porting]
async fn tokei_porting(state: Arc<Mutex<AppState>>, arguments: &Value) -> AppResult<Value> {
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
        "errors": errors_value(&record.errors),
        "paths": record.resolved_paths.iter().map(|path| display_path(path, &record.cwd)).collect::<Vec<_>>(),
    }))
}

#[derive(Clone, Copy)]
enum SortMetric {
    Code,
    Lines,
    Comments,
    Blanks,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum AnalyzeDetail {
    Compact,
    Full,
}

impl AnalyzeDetail {
    fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Full => "full",
        }
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum AnalyzeSection {
    Languages,
    Fidelity,
    Complexity,
    Entities,
    Duplication,
}

impl AnalyzeSection {
    fn as_str(self) -> &'static str {
        match self {
            Self::Languages => "languages",
            Self::Fidelity => "fidelity",
            Self::Complexity => "complexity",
            Self::Entities => "entities",
            Self::Duplication => "duplication",
        }
    }

    fn json_key(self) -> &'static str {
        match self {
            Self::Languages => "",
            Self::Fidelity => "Fidelity",
            Self::Complexity => "Complexity",
            Self::Entities => "Entities",
            Self::Duplication => "Duplication",
        }
    }
}

#[derive(Clone)]
struct FileRecord {
    language: String,
    path: String,
    parent: String,
    depth: usize,
    lines: usize,
    code: usize,
    comments: usize,
    blanks: usize,
    tests: usize,
    entities: Option<Value>,
}

#[derive(Default)]
struct DirectoryRollup {
    path: String,
    depth: usize,
    files: usize,
    lines: usize,
    code: usize,
    comments: usize,
    blanks: usize,
    tests: usize,
    test_files: usize,
    languages: BTreeMap<String, usize>,
    entities: Option<tokei::EntityReport>,
}

fn required_analysis_id(arguments: &Value) -> AppResult<&str> {
    arguments
        .get("analysisId")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::invalid_params("analysisId is required"))
}

// [spec:tokei:req:mcp.analyze.validation]
fn parse_detail(arguments: &Value) -> AppResult<AnalyzeDetail> {
    match arguments.get("detail").and_then(Value::as_str) {
        Some("full") => Ok(AnalyzeDetail::Full),
        Some("compact") | None => Ok(AnalyzeDetail::Compact),
        Some(other) => Err(AppError::invalid_params(format!(
            "unsupported detail: {other}"
        ))),
    }
}

// [spec:tokei:req:mcp.analyze.validation]
fn parse_analysis_sections(arguments: &Value) -> AppResult<Vec<AnalyzeSection>> {
    let mut sections = Vec::new();
    let Some(items) = arguments.get("sections") else {
        return Ok(sections);
    };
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

// [spec:tokei:req:mcp.summary]
fn parse_sort(arguments: &Value) -> AppResult<SortMetric> {
    match arguments.get("sortBy").and_then(Value::as_str) {
        Some("lines") => Ok(SortMetric::Lines),
        Some("comments") => Ok(SortMetric::Comments),
        Some("blanks") => Ok(SortMetric::Blanks),
        Some("code") | None => Ok(SortMetric::Code),
        Some(other) => Err(AppError::invalid_params(format!(
            "unsupported sortBy: {other}"
        ))),
    }
}

// [spec:tokei:def:mcp.state]
// [spec:tokei:req:mcp.error]
fn lookup_analysis<'a>(state: &'a AppState, analysis_id: &str) -> AppResult<&'a AnalysisRecord> {
    state
        .analysis(analysis_id)
        .ok_or_else(|| AppError::invalid_params(format!("unknown analysisId: {analysis_id}")))
}

// [spec:tokei:req:mcp.analyze.output]
fn build_analysis_payload(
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

// [spec:tokei:req:mcp.analyze.output]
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
                        "Total" | "Fidelity" | "Complexity" | "Entities" | "Duplication"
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

fn top_languages(record: &AnalysisRecord, sort: SortMetric, limit: usize) -> Vec<Value> {
    let mut languages = record
        .output
        .languages
        .iter()
        .map(|(language_type, language)| {
            let summary = language.summarise();
            let entity_totals = language
                .reports
                .iter()
                .filter_map(|report| report.entities.as_ref())
                .fold(tokei::EntityReport::default(), |mut total, entities| {
                    total.merge(entities);
                    total
                });
            json!({
                "language": language_type.name(),
                "files": language.reports.len(),
                "lines": summary.lines(),
                "code": summary.code,
                "comments": summary.comments,
                "blanks": summary.blanks,
                "inaccurate": summary.inaccurate,
                "entities": (!entity_totals.is_empty()).then_some(entity_summary_value(&entity_totals)),
            })
        })
        .collect::<Vec<_>>();
    sort_objects(&mut languages, sort, "language");
    languages.truncate(limit);
    languages
}

fn top_files(record: &AnalysisRecord, sort: SortMetric, limit: usize) -> Vec<Value> {
    let mut files = file_records(record)
        .into_iter()
        .map(|file| {
            json!({
                "language": file.language,
                "path": file.path,
                "directory": file.parent,
                "depth": file.depth,
                "lines": file.lines,
                "code": file.code,
                "comments": file.comments,
                "blanks": file.blanks,
                "tests": file.tests,
                "entities": file.entities,
            })
        })
        .collect::<Vec<_>>();
    sort_objects(&mut files, sort, "path");
    files.truncate(limit);
    files
}

// [spec:tokei:def:mcp.discovery]
fn test_locations(record: &AnalysisRecord, limit: usize) -> Vec<Value> {
    let mut files = file_records(record)
        .into_iter()
        .filter(|file| file.tests > 0 || is_test_like_path(&file.path))
        .map(|file| {
            json!({
                "language": file.language,
                "path": file.path,
                "directory": file.parent,
                "lines": file.lines,
                "code": file.code,
                "tests": file.tests,
                "entities": file.entities,
            })
        })
        .collect::<Vec<_>>();
    sort_objects(&mut files, SortMetric::Lines, "path");
    files.truncate(limit);
    files
}

// [spec:tokei:sem:mcp.refactor]
fn complexity_hotspots(record: &AnalysisRecord) -> Vec<Value> {
    record
        .output
        .complexity
        .as_ref()
        .and_then(|complexity| complexity.languages.get(&LanguageType::Rust))
        .map(|report| {
            report
                .functions
                .iter()
                .map(|function| {
                    json!({
                        "name": function.name,
                        "path": display_path(&function.path, &record.cwd),
                        "scope": function.scope,
                        "startLine": function.start_line,
                        "endLine": function.end_line,
                        "cyclomatic": function.cyclomatic,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

// [spec:tokei:sem:mcp.refactor]
fn duplicate_hotspots(record: &AnalysisRecord) -> Vec<Value> {
    record
        .output
        .duplication
        .as_ref()
        .map(|duplication| {
            duplication
                .rust
                .groups
                .iter()
                .map(|group| {
                    json!({
                        "kind": group.kind,
                        "scope": group.scope,
                        "duplicatedLines": group.duplicated_lines,
                        "similarity": group.similarity,
                        "memberCount": group.members.len(),
                        "members": group.members.iter().map(|member| {
                            json!({
                                "name": member.name,
                                "path": display_path(&member.path, &record.cwd),
                                "scope": member.scope,
                                "startLine": member.start_line,
                                "endLine": member.end_line,
                            })
                        }).collect::<Vec<_>>(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

// [spec:tokei:def:mcp.discovery]
fn build_directory_rollups(
    record: &AnalysisRecord,
    max_depth: usize,
    limit: usize,
    tests_only: bool,
) -> Vec<Value> {
    let mut directories = BTreeMap::<String, DirectoryRollup>::new();

    for file in file_records(record) {
        let parents = parent_directories(&file.path, max_depth);
        for (directory, depth) in parents {
            let entry = directories
                .entry(directory.clone())
                .or_insert_with(|| DirectoryRollup {
                    path: directory.clone(),
                    depth,
                    ..DirectoryRollup::default()
                });
            entry.files += 1;
            entry.lines += file.lines;
            entry.code += file.code;
            entry.comments += file.comments;
            entry.blanks += file.blanks;
            entry.tests += file.tests;
            entry.test_files += usize::from(file.tests > 0 || is_test_like_path(&file.path));
            *entry.languages.entry(file.language.clone()).or_default() += file.code;
            if let Some(entities) = entity_report_from_value(file.entities.as_ref()) {
                entry
                    .entities
                    .get_or_insert_with(tokei::EntityReport::default)
                    .merge(&entities);
            }
        }
    }

    let mut items = directories
        .into_values()
        .filter(|dir| !tests_only || dir.tests > 0 || dir.test_files > 0)
        .map(|dir| {
            let mut languages = dir
                .languages
                .into_iter()
                .map(|(language, code)| json!({ "language": language, "code": code }))
                .collect::<Vec<_>>();
            sort_objects(&mut languages, SortMetric::Code, "language");
            json!({
                "path": dir.path,
                "depth": dir.depth,
                "files": dir.files,
                "lines": dir.lines,
                "code": dir.code,
                "comments": dir.comments,
                "blanks": dir.blanks,
                "tests": dir.tests,
                "testFiles": dir.test_files,
                "languages": languages,
                "entities": dir.entities.as_ref().map(entity_summary_value),
            })
        })
        .collect::<Vec<_>>();
    sort_objects(&mut items, SortMetric::Code, "path");
    items.truncate(limit);
    items
}

fn file_records(record: &AnalysisRecord) -> Vec<FileRecord> {
    record
        .output
        .languages
        .iter()
        .flat_map(|(language_type, language)| {
            language.reports.iter().map(move |report| {
                let path = display_path(&report.name, &record.cwd);
                let parent = Path::new(&path)
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .map(|parent| parent.display().to_string())
                    .unwrap_or_else(|| ".".to_owned());
                let entities = report.entities.as_ref().map(entity_summary_value);
                let tests = report
                    .entities
                    .as_ref()
                    .map(|entities| entities.normalized.tests)
                    .unwrap_or_else(|| usize::from(is_test_like_path(&path)));
                let depth = Path::new(&path).components().count().saturating_sub(1);

                FileRecord {
                    language: language_type.name().to_owned(),
                    path,
                    parent,
                    depth,
                    lines: report.stats.lines(),
                    code: report.stats.code,
                    comments: report.stats.comments,
                    blanks: report.stats.blanks,
                    tests,
                    entities,
                }
            })
        })
        .collect()
}

// [spec:tokei:def:mcp.discovery]
fn parent_directories(path: &str, max_depth: usize) -> Vec<(String, usize)> {
    let parts = path
        .split('/')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    if parts.len() <= 1 {
        return vec![(".".to_owned(), 0)];
    }

    let dir_parts = &parts[..parts.len() - 1];
    let mut directories = vec![(".".to_owned(), 0)];
    for depth in 1..=dir_parts.len().min(max_depth.max(1)) {
        directories.push((dir_parts[..depth].join("/"), depth));
    }
    directories
}

fn entity_summary_value(report: &tokei::EntityReport) -> Value {
    json!({
        "normalized": {
            "functions": report.normalized.functions,
            "types": report.normalized.types,
            "modules": report.normalized.modules,
            "tests": report.normalized.tests,
        },
        "detailed": report.detailed,
    })
}

fn entity_report_from_value(value: Option<&Value>) -> Option<tokei::EntityReport> {
    value
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok())
}

// [spec:tokei:def:mcp.discovery]
fn is_test_like_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.contains("/tests/")
        || lower.contains("/test/")
        || lower.contains("/__tests__/")
        || lower.ends_with("_test.rs")
        || lower.ends_with("_test.py")
        || lower.ends_with(".test.ts")
        || lower.ends_with(".test.tsx")
        || lower.ends_with(".test.js")
        || lower.ends_with(".spec.ts")
        || lower.ends_with(".spec.tsx")
        || lower.ends_with(".spec.js")
        || lower
            .rsplit('/')
            .next()
            .is_some_and(|name| name.starts_with("test_"))
}

// [spec:tokei:sem:mcp.refactor]
fn sort_objects(items: &mut [Value], metric: SortMetric, tie_break_key: &str) {
    items.sort_by(|left, right| compare_objects(right, left, metric, tie_break_key));
}

fn compare_objects(
    left: &Value,
    right: &Value,
    metric: SortMetric,
    tie_break_key: &str,
) -> Ordering {
    metric_value(left, metric)
        .cmp(&metric_value(right, metric))
        .then_with(|| {
            left.get(tie_break_key)
                .and_then(Value::as_str)
                .cmp(&right.get(tie_break_key).and_then(Value::as_str))
        })
}

fn metric_value(value: &Value, metric: SortMetric) -> u64 {
    match metric {
        SortMetric::Code => value.get("code").and_then(Value::as_u64).unwrap_or(0),
        SortMetric::Lines => value
            .get("lines")
            .or_else(|| value.get("duplicatedLines"))
            .and_then(Value::as_u64)
            .unwrap_or(0),
        SortMetric::Comments => value.get("comments").and_then(Value::as_u64).unwrap_or(0),
        SortMetric::Blanks => value.get("blanks").and_then(Value::as_u64).unwrap_or(0),
    }
}

fn parse_string_list(arguments: &Value, key: &str) -> Vec<String> {
    arguments
        .get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

// [spec:tokei:req:mcp.analyze.validation]
fn parse_usize(arguments: &Value, key: &str) -> AppResult<Option<usize>> {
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

fn bool_flag(arguments: &Value, key: &str) -> Option<bool> {
    arguments.get(key).and_then(Value::as_bool)
}

// [spec:tokei:req:mcp.analyze.execution]
fn resolve_path(cwd: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

fn format_fidelity_depth(depth: FidelityDepth) -> String {
    match depth {
        FidelityDepth::Levels(levels) => levels.to_string(),
        FidelityDepth::File => "file".to_owned(),
    }
}

// [spec:tokei:def:mcp.discovery]
fn display_path(path: &Path, cwd: &Path) -> String {
    path.strip_prefix(cwd)
        .map(|relative| relative.display().to_string())
        .unwrap_or_else(|_| path.display().to_string())
}

// [spec:tokei:req:mcp.analyze.output]
fn present_analysis(record: &AnalysisRecord) -> AppResult<Value> {
    let mut value = serde_json::to_value(&record.output)?;
    relativize_value(&mut value, &record.cwd, None);
    if let Some(fidelity) = value.get_mut("Fidelity").and_then(Value::as_object_mut) {
        relativize_fidelity_object(fidelity, &record.cwd);
    }
    Ok(value)
}

// [spec:tokei:req:mcp.analyze.output]
fn relativize_value(value: &mut Value, cwd: &Path, parent_key: Option<&str>) {
    match value {
        Value::Object(object) => {
            let is_report = object.contains_key("stats");
            for (key, entry) in object.iter_mut() {
                let key_str = key.as_str();
                if (key_str == "path" || (key_str == "name" && is_report))
                    && entry.as_str().is_some_and(is_absolute_path_string)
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
        Value::String(text) if parent_key == Some("cwd") && is_absolute_path_string(text) => {
            *value = Value::String(display_path(Path::new(text), cwd));
        }
        _ => {}
    }
}

fn relativize_fidelity_object(object: &mut Map<String, Value>, cwd: &Path) {
    for tree in object.values_mut() {
        relativize_fidelity_tree(tree, cwd);
    }
}

fn relativize_fidelity_tree(tree: &mut Value, cwd: &Path) {
    if let Some(scopes) = tree.get_mut("scopes").and_then(Value::as_object_mut) {
        for scope in scopes.values_mut() {
            if let Some(path) = scope.get_mut("path") {
                relativize_path_tree_value(path, cwd);
            }
            if let Some(kinds) = scope.get_mut("kinds").and_then(Value::as_object_mut) {
                for kind in kinds.values_mut() {
                    relativize_path_tree_value(kind, cwd);
                }
            }
        }
    }
}

fn relativize_path_tree_value(value: &mut Value, cwd: &Path) {
    if let Ok(path_tree) = serde_json::from_value::<PathTree>(value.clone()) {
        if let Ok(new_value) = serde_json::to_value(strip_cwd_prefix(path_tree, cwd)) {
            *value = new_value;
        }
    }
}

// [spec:tokei:req:mcp.analyze.output]
fn strip_cwd_prefix(mut tree: PathTree, cwd: &Path) -> PathTree {
    let components = cwd
        .components()
        .filter_map(normal_component_name)
        .collect::<Vec<_>>();
    for component in components {
        let Some(next) = tree.children.remove(&component) else {
            break;
        };
        tree = next;
    }
    tree
}

fn normal_component_name(component: Component<'_>) -> Option<String> {
    match component {
        Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
        _ => None,
    }
}

fn is_absolute_path_string(value: &str) -> bool {
    Path::new(value).is_absolute()
}

// [spec:tokei:req:mcp.summary]
fn build_fidelity_summary(fidelity: &tokei::FidelityOutput, cwd: &Path) -> Value {
    let total = &fidelity.totals;
    let scopes = total
        .scopes
        .iter()
        .map(|(scope, tree)| {
            let kinds = tree
                .kinds
                .iter()
                .map(|(kind, path_tree)| {
                    (
                        kind.to_string().to_ascii_lowercase(),
                        json!({
                            "code": path_tree.code,
                            "paths": strip_cwd_prefix(path_tree.clone(), cwd),
                        }),
                    )
                })
                .collect::<Map<String, Value>>();
            (
                scope_key(*scope).to_owned(),
                json!({
                    "code": tree.code,
                    "kinds": kinds,
                    "path": tree.path.as_ref().map(|path| strip_cwd_prefix(path.clone(), cwd)),
                }),
            )
        })
        .collect::<Map<String, Value>>();
    json!({
        "mode": total.mode,
        "scopes": scopes,
    })
}

fn scope_key(scope: Scope) -> &'static str {
    match scope {
        Scope::Prod => "prod",
        Scope::Test => "test",
    }
}

fn available_sections_value(sections: AnalysisSections) -> Value {
    json!({
        "fidelity": section_status_value(sections.fidelity),
        "complexity": section_status_value(sections.complexity),
        "entities": section_status_value(sections.entities),
        "duplication": section_status_value(sections.duplication),
    })
}

fn section_status_value(status: SectionStatus) -> Value {
    json!({
        "requested": status.requested,
        "present": status.present,
    })
}

fn errors_value(errors: &AnalysisErrors) -> Value {
    json!({
        "warnings": errors.warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // [spec:tokei:def:mcp.discovery/test]
    #[test]
    fn parent_directories_root_file() {
        assert_eq!(
            parent_directories("Cargo.toml", 3),
            vec![(".".to_owned(), 0)]
        );
    }

    // [spec:tokei:def:mcp.discovery/test]
    #[test]
    fn parent_directories_nested() {
        assert_eq!(
            parent_directories("src/frontend/tests.rs", 3),
            vec![
                (".".to_owned(), 0),
                ("src".to_owned(), 1),
                ("src/frontend".to_owned(), 2),
            ]
        );
    }

    // [spec:tokei:def:mcp.discovery/test]
    #[test]
    fn parent_directories_respects_max_depth() {
        assert_eq!(
            parent_directories("a/b/c/d/e.rs", 2),
            vec![
                (".".to_owned(), 0),
                ("a".to_owned(), 1),
                ("a/b".to_owned(), 2),
            ]
        );
    }

    // [spec:tokei:def:mcp.discovery/test]
    #[test]
    fn parent_directories_zero_depth_treated_as_one() {
        assert_eq!(
            parent_directories("src/lib.rs", 0),
            vec![(".".to_owned(), 0), ("src".to_owned(), 1)]
        );
    }

    // [spec:tokei:def:mcp.discovery/test]
    #[test]
    fn is_test_like_path_matches_test_directories() {
        assert!(is_test_like_path("src/tests/helpers.rs"));
        assert!(is_test_like_path("src/test/util.py"));
        assert!(is_test_like_path("packages/ui/__tests__/button.tsx"));
    }

    // [spec:tokei:def:mcp.discovery/test]
    #[test]
    fn is_test_like_path_matches_suffixes() {
        assert!(is_test_like_path("src/foo_test.rs"));
        assert!(is_test_like_path("src/foo_test.py"));
        assert!(is_test_like_path("src/foo.test.ts"));
        assert!(is_test_like_path("src/foo.test.tsx"));
        assert!(is_test_like_path("src/foo.test.js"));
        assert!(is_test_like_path("src/foo.spec.ts"));
    }

    // [spec:tokei:def:mcp.discovery/test]
    #[test]
    fn is_test_like_path_matches_test_prefix() {
        assert!(is_test_like_path("src/test_foo.py"));
        assert!(is_test_like_path("pkg/sub/test_helpers.rs"));
    }

    // [spec:tokei:def:mcp.discovery/test]
    #[test]
    fn is_test_like_path_rejects_non_tests() {
        assert!(!is_test_like_path("src/lib.rs"));
        assert!(!is_test_like_path("src/testutil.rs"));
        assert!(!is_test_like_path("src/contest.rs"));
    }

    // [spec:tokei:sem:mcp.refactor/test]
    #[test]
    fn sort_objects_sorts_by_metric_descending() {
        let mut items = vec![
            json!({ "path": "a", "code": 10 }),
            json!({ "path": "b", "code": 30 }),
            json!({ "path": "c", "code": 20 }),
        ];
        sort_objects(&mut items, SortMetric::Code, "path");
        assert_eq!(items[0]["path"], "b");
        assert_eq!(items[1]["path"], "c");
        assert_eq!(items[2]["path"], "a");
    }

    // [spec:tokei:sem:mcp.refactor/test]
    #[test]
    fn sort_objects_tie_break_by_key() {
        let mut items = vec![
            json!({ "path": "z", "code": 10 }),
            json!({ "path": "a", "code": 10 }),
        ];
        sort_objects(&mut items, SortMetric::Code, "path");
        // Same code; tie-break by path, descending on the key
        assert_eq!(items[0]["path"], "z");
        assert_eq!(items[1]["path"], "a");
    }

    // [spec:tokei:sem:mcp.refactor/test]
    #[test]
    fn sort_objects_lines_falls_back_to_duplicated_lines() {
        let mut items = vec![
            json!({ "kind": "fn", "duplicatedLines": 5 }),
            json!({ "kind": "impl", "duplicatedLines": 20 }),
        ];
        sort_objects(&mut items, SortMetric::Lines, "kind");
        assert_eq!(items[0]["kind"], "impl");
    }
}
