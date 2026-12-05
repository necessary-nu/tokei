use rust_mcp_sdk::schema::{Tool, ToolInputSchema};
use serde_json::{Value, json};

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
