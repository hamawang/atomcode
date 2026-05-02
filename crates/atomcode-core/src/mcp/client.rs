//! MCP client trait and common utilities.

use anyhow::Result;
use async_trait::async_trait;

use super::types::{CallToolResult, InitializeResult, ListToolsResult, ServerStatus};

/// Information about an MCP tool.
// Like Java: Lombok @Data — auto-generates Debug (toString) and Clone (copy constructor)
#[derive(Debug, Clone)]
// Like Java: POJO/DTO class (data-only struct with named fields)
pub struct McpToolInfo {
    pub server_name: String,
    pub tool_name: String,
    pub description: String,
    // Like Java: Jackson JsonNode (dynamic, untyped JSON tree node)
    pub input_schema: serde_json::Value,
}

/// MCP client trait for communicating with an MCP server.
// Like Java: no exact equivalent — enables async methods inside traits (interfaces)
#[async_trait]
// Like Java: interface with Send+Sync bounds (thread-safe, can be shared/sent across threads)
pub trait McpClient: Send + Sync {
    /// Initialize the connection to the MCP server.
    // Like Java: method returning CompletableFuture<InitializeResult> (non-blocking async)
    async fn initialize(&mut self) -> Result<InitializeResult>;

    /// List available tools from the server.
    async fn list_tools(&self) -> Result<ListToolsResult>;

    /// Call a tool on the server.
    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: serde_json::Value,
    ) -> Result<CallToolResult>;

    /// Get the server name.
    fn server_name(&self) -> &str;

    /// Get the current server status.
    fn status(&self) -> ServerStatus;
}
