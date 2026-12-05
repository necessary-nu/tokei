use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use tokei::{
    AnalysisOptions, Config, DuplicationConfig, FidelityDepth, FidelityMode, LanguageType,
    Languages, MachineOutput, analyze_rust_duplication,
};
use tokio::sync::Mutex;

use crate::error::{AppError, AppResult};
use crate::state::{AnalysisErrors, AnalysisRecord, AnalysisSections, AppState, SectionStatus};

use super::params::{
    AnalyzeDetail, AnalyzeSection, SortMetric, display_path, format_fidelity_depth,
    parse_analysis_sections, parse_bool, parse_detail, parse_duplicate_threshold,
    parse_string_list, parse_usize, resolve_path,
};
use super::present::{build_analysis_payload, relativize_and_truncate_fidelity};
use super::rollup::{available_sections_value, top_languages};
use super::views::tokei_summary;

struct AnalyzeRequest {
    cwd: PathBuf,
    resolved_paths: Vec<PathBuf>,
    exclude: Vec<String>,
    config: Config,
    fidelity: Option<FidelityMode>,
    fidelity_depth: Option<FidelityDepth>,
    complexity: bool,
    detail: AnalyzeDetail,
    selected_sections: Vec<AnalyzeSection>,
    entities: bool,
    duplicates: bool,
    duplicate_threshold: f64,
    duplicate_min_nodes: usize,
    duplicate_min_lines: usize,
}

// [spec:tokei:req:mcp.analyze.validation+1]
fn parse_analyze_request(arguments: &Value) -> AppResult<AnalyzeRequest> {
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
    let paths = parse_string_list(arguments, "paths")?;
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

    let exclude = parse_string_list(arguments, "exclude")?;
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

    let detail = parse_detail(arguments)?;
    let selected_sections = parse_analysis_sections(arguments)?;
    if detail == AnalyzeDetail::Full && !selected_sections.is_empty() {
        return Err(AppError::invalid_params(
            "sections can only be used with detail=\"compact\"",
        ));
    }

    let complexity = parse_bool(arguments, "complexity")?.unwrap_or(false);
    let entities = parse_bool(arguments, "entities")?.unwrap_or(false);
    let duplicates = parse_bool(arguments, "duplicates")?.unwrap_or(false);
    let duplicate_threshold = parse_duplicate_threshold(arguments)?;
    let duplicate_min_nodes = parse_usize(arguments, "duplicateMinNodes")?.unwrap_or(10);
    let duplicate_min_lines = parse_usize(arguments, "duplicateMinLines")?.unwrap_or(0);

    let types = parse_string_list(arguments, "types")?
        .into_iter()
        .map(|name| {
            name.parse::<LanguageType>()
                .map_err(AppError::invalid_params)
        })
        .collect::<Result<Vec<_>, _>>()?;

    let config = Config {
        hidden: parse_bool(arguments, "hidden")?,
        no_ignore: parse_bool(arguments, "noIgnore")?,
        no_ignore_parent: parse_bool(arguments, "noIgnoreParent")?,
        no_ignore_dot: parse_bool(arguments, "noIgnoreDot")?,
        no_ignore_vcs: parse_bool(arguments, "noIgnoreVcs")?,
        types: (!types.is_empty()).then_some(types),
        ..Config::default()
    };

    Ok(AnalyzeRequest {
        cwd,
        resolved_paths,
        exclude,
        config,
        fidelity,
        fidelity_depth,
        complexity,
        detail,
        selected_sections,
        entities,
        duplicates,
        duplicate_threshold,
        duplicate_min_nodes,
        duplicate_min_lines,
    })
}

// [spec:tokei:req:mcp.analyze.validation+1]
// [spec:tokei:req:mcp.analyze.execution]
pub(super) async fn tokei_analyze(
    state: Arc<Mutex<AppState>>,
    arguments: &Value,
) -> AppResult<Value> {
    let req = parse_analyze_request(arguments)?;
    let exclude_refs = req.exclude.iter().map(String::as_str).collect::<Vec<_>>();

    let analysis_options = AnalysisOptions {
        fidelity: req.fidelity,
        complexity: req.complexity,
        entities: req.entities,
    };
    let mut languages = Languages::new();
    if analysis_options.is_enabled() {
        languages.get_statistics_with_analysis(
            &req.resolved_paths,
            &exclude_refs,
            &req.config,
            analysis_options,
        );
    } else {
        languages.get_statistics(&req.resolved_paths, &exclude_refs, &req.config);
    }

    let duplication = if req.duplicates {
        languages.get(&LanguageType::Rust).map(|language| {
            analyze_rust_duplication(
                language,
                DuplicationConfig {
                    similarity_threshold: req.duplicate_threshold,
                    min_nodes: req.duplicate_min_nodes,
                    min_lines: req.duplicate_min_lines,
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
    let effective_depth = req.fidelity.map(|_| req.fidelity_depth.unwrap_or_default());
    let mut output = MachineOutput::from_languages(
        &languages,
        req.fidelity.map(|_| FidelityDepth::File),
        duplication.as_ref(),
    );
    if let (Some(fidelity_output), Some(depth)) = (output.fidelity.as_mut(), effective_depth) {
        relativize_and_truncate_fidelity(fidelity_output, &req.cwd, depth);
    }

    let available_sections = AnalysisSections {
        fidelity: SectionStatus {
            requested: req.fidelity.is_some(),
            present: output.fidelity.is_some(),
        },
        complexity: SectionStatus {
            requested: req.complexity,
            present: output.complexity.is_some(),
        },
        entities: SectionStatus {
            requested: req.entities,
            present: output.entities.is_some(),
        },
        duplication: SectionStatus {
            requested: req.duplicates,
            present: output.duplication.is_some(),
        },
    };
    let record = AnalysisRecord {
        output,
        cwd: req.cwd.clone(),
        resolved_paths: req.resolved_paths.clone(),
        errors: errors.clone(),
        available_sections,
    };

    let mut state = state.lock().await;
    let analysis_id = state.insert_analysis(record.clone());
    let analysis = build_analysis_payload(&record, req.detail, &req.selected_sections)?;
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
    response.insert(
        "errors".to_owned(),
        json!({ "warnings": record.errors.warnings }),
    );
    response.insert(
        "options".to_owned(),
        json!({
            "cwd": req.cwd.display().to_string(),
            "paths": req.resolved_paths.iter().map(|path| display_path(path, &req.cwd)).collect::<Vec<_>>(),
            "exclude": req.exclude,
            "hidden": req.config.hidden.unwrap_or(false),
            "noIgnore": req.config.no_ignore.unwrap_or(false),
            "noIgnoreParent": req.config.no_ignore_parent.unwrap_or(false),
            "noIgnoreDot": req.config.no_ignore_dot.unwrap_or(false),
            "noIgnoreVcs": req.config.no_ignore_vcs.unwrap_or(false),
            "types": req.config.types.as_ref().map(|items| items.iter().map(|language| language.name()).collect::<Vec<_>>()).unwrap_or_default(),
            "fidelity": req.fidelity.map(|mode| mode.to_string()),
            "fidelityDepth": effective_depth.map(format_fidelity_depth),
            "detail": req.detail.as_str(),
            "sections": req.selected_sections
                .iter()
                .map(|section| section.as_str())
                .collect::<Vec<_>>(),
            "complexity": req.complexity,
            "entities": req.entities,
            "duplicates": req.duplicates,
            "duplicateThreshold": req.duplicate_threshold,
            "duplicateMinNodes": req.duplicate_min_nodes,
            "duplicateMinLines": req.duplicate_min_lines
        }),
    );

    Ok(Value::Object(response))
}

// [spec:tokei:sem:mcp.quick]
pub(super) async fn tokei_quick(
    state: Arc<Mutex<AppState>>,
    arguments: &Value,
) -> AppResult<Value> {
    let mut analyze_args = match arguments {
        Value::Object(map) => map.clone(),
        _ => {
            return Err(AppError::invalid_params(
                "tokei_quick arguments must be an object",
            ));
        }
    };
    let limit = analyze_args.remove("limit");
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
