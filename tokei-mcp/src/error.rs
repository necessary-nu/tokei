use rust_mcp_sdk::schema::schema_utils::CallToolError;
use thiserror::Error;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Message(String),
}

impl AppError {
    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }

    pub fn into_call_tool_error(self) -> CallToolError {
        match self {
            Self::Json(error) => CallToolError::from_message(error.to_string()),
            Self::Io(error) => CallToolError::from_message(error.to_string()),
            Self::Message(message) => CallToolError::from_message(message),
        }
    }
}
