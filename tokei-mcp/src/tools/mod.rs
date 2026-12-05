mod analyze;
mod params;
mod present;
mod rollup;
mod schema;
mod views;

use std::sync::Arc;

use rust_mcp_sdk::schema::{CallToolResult, ContentBlock};
use serde_json::{Value, json};
use tokei::LanguageType;
use tokio::sync::Mutex;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

pub use schema::tool_descriptors;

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
// [spec:tokei:req:mcp.error]
pub async fn handle_tool_call(
    state: Arc<Mutex<AppState>>,
    name: &str,
    arguments: Value,
) -> AppResult<Value> {
    match name {
        "tokei_languages" => tokei_languages(&arguments),
        "tokei_analyze" => analyze::tokei_analyze(state, &arguments).await,
        "tokei_quick" => analyze::tokei_quick(state, &arguments).await,
        "tokei_summary" => views::tokei_summary(state, &arguments).await,
        "tokei_discovery" => views::tokei_discovery(state, &arguments).await,
        "tokei_refactor" => views::tokei_refactor(state, &arguments).await,
        "tokei_porting" => views::tokei_porting(state, &arguments).await,
        _ => Err(AppError::invalid_params(format!("unknown tool: {name}"))),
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
