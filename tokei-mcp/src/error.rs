use rust_mcp_sdk::schema::schema_utils::CallToolError;
use thiserror::Error;

pub type AppResult<T> = Result<T, AppError>;

// [spec:tokei:req:mcp.error]
#[derive(Debug, Error)]
#[error("{0}")]
pub struct AppError(String);

// [spec:tokei:req:mcp.error]
impl AppError {
    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    pub fn into_call_tool_error(self) -> CallToolError {
        CallToolError::from_message(self.0)
    }
}

// [spec:tokei:req:mcp.error]
impl From<std::io::Error> for AppError {
    fn from(error: std::io::Error) -> Self {
        Self(format!("io error: {error}"))
    }
}

// [spec:tokei:req:mcp.error]
impl From<serde_json::Error> for AppError {
    fn from(error: serde_json::Error) -> Self {
        Self(format!("json error: {error}"))
    }
}
