mod error;
mod install;
mod state;
mod tools;

use std::sync::Arc;

use async_trait::async_trait;
use clap::{Parser, Subcommand};
use rust_mcp_sdk::mcp_server::{McpServerOptions, ServerHandler, server_runtime};
use rust_mcp_sdk::schema::schema_utils::CallToolError;
use rust_mcp_sdk::schema::{
    CallToolRequestParams, CallToolResult, Implementation, InitializeResult, ListToolsResult,
    PaginatedRequestParams, ProtocolVersion, RpcError, ServerCapabilities,
    ServerCapabilitiesTools,
};
use rust_mcp_sdk::{McpServer, StdioTransport, ToMcpServerHandler, TransportOptions};
use serde_json::{Value, json};
use state::AppState;
use tokio::sync::Mutex;
use tools::{mcp_tool_response, tool_descriptors};
use tracing_subscriber::{EnvFilter, fmt};

#[derive(Parser)]
#[command(name = "tokei-mcp", version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Install the MCP server for AI assistants (Claude Code, Codex)
    // [spec:tokei:req:mcp-install]
    Install {
        /// Install only for Claude Code
        #[arg(long)]
        claude: bool,
        /// Install only for Codex CLI
        #[arg(long)]
        codex: bool,
    },
}

// [spec:tokei:def:mcp]
struct TokeiMcpHandler {
    state: Arc<Mutex<AppState>>,
}

#[async_trait]
impl ServerHandler for TokeiMcpHandler {
    async fn handle_list_tools_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListToolsResult, RpcError> {
        Ok(ListToolsResult {
            tools: tool_descriptors(),
            meta: None,
            next_cursor: None,
        })
    }

    // [spec:tokei:req:mcp.error]
    async fn handle_call_tool_request(
        &self,
        params: CallToolRequestParams,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<CallToolResult, CallToolError> {
        let arguments = params
            .arguments
            .map(Value::Object)
            .unwrap_or_else(|| json!({}));
        let result = tools::handle_tool_call(self.state.clone(), &params.name, arguments)
            .await
            .map_err(|err| err.into_call_tool_error())?;
        Ok(mcp_tool_response(result))
    }
}

// [spec:tokei:def:mcp]
#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    match cli.command {
        Some(Command::Install { claude, codex }) => {
            return install::run(claude, codex).map_err(Into::into);
        }
        None => {}
    }

    init_tracing();

    let server_details = InitializeResult {
        server_info: Implementation {
            name: "tokei-mcp".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: None,
            description: None,
            icons: Vec::new(),
            website_url: None,
        },
        capabilities: ServerCapabilities {
            tools: Some(ServerCapabilitiesTools { list_changed: None }),
            ..Default::default()
        },
        protocol_version: ProtocolVersion::V2025_11_25.into(),
        instructions: None,
        meta: None,
    };

    let transport = StdioTransport::new(TransportOptions::default())?;
    let handler = TokeiMcpHandler {
        state: Arc::new(Mutex::new(AppState::new())),
    };
    let server = server_runtime::create_server(McpServerOptions {
        transport,
        handler: handler.to_mcp_server_handler(),
        server_details,
        task_store: None,
        client_task_store: None,
        message_observer: None,
    });
    server.start().await?;
    Ok(())
}

// [spec:tokei:def:mcp]
fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .or_else(|_| EnvFilter::try_new("warn"))
        .unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .try_init();
}
