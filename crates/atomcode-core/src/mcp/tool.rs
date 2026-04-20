//! McpTool — wraps a remote MCP tool as a native Tool trait implementation.

use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use tokio::sync::Mutex;

use crate::tool::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

use super::client::McpClient;

/// A tool backed by a remote MCP server.
pub struct McpTool {
    /// Registered name: mcp__<server>__<tool>
    registered_name: String,
    /// Original tool name on the MCP server
    remote_name: String,
    /// Server name for display
    server_name: String,
    /// Tool description
    description: String,
    /// JSON Schema for input parameters
    input_schema: serde_json::Value,
    /// Shared client connection to the MCP server
    client: Arc<Mutex<McpClient>>,
}

impl McpTool {
    pub fn new(
        server_name: &str,
        remote_name: &str,
        description: &str,
        input_schema: serde_json::Value,
        client: Arc<Mutex<McpClient>>,
    ) -> Self {
        Self {
            registered_name: format!("mcp__{}__{}", server_name, remote_name),
            remote_name: remote_name.to_string(),
            server_name: server_name.to_string(),
            description: description.to_string(),
            input_schema,
            client,
        }
    }
}

#[async_trait]
impl Tool for McpTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: Box::leak(self.registered_name.clone().into_boxed_str()),
            description: self.description.clone(),
            parameters: self.input_schema.clone(),
        }
    }

    fn approval(&self, _args: &str) -> ApprovalRequirement {
        ApprovalRequirement::RequireApproval(
            format!("MCP: {}/{}", self.server_name, self.remote_name),
        )
    }

    async fn execute(&self, args: &str, _ctx: &ToolContext) -> Result<ToolResult> {
        let arguments: serde_json::Value = serde_json::from_str(args)
            .unwrap_or_else(|_| serde_json::json!({}));

        let mut client = self.client.lock().await;
        match client.call_tool(&self.remote_name, arguments).await {
            Ok(result) => Ok(ToolResult {
                call_id: String::new(),
                output: result.content,
                success: !result.is_error,
            }),
            Err(e) => Ok(ToolResult {
                call_id: String::new(),
                output: format!("MCP tool call failed: {}", e),
                success: false,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_naming() {
        let name = format!("mcp__{}__{}", "github", "create_issue");
        assert_eq!(name, "mcp__github__create_issue");
    }

    #[test]
    fn test_tool_naming_with_special_chars() {
        let name = format!("mcp__{}__{}", "my-server", "list_items");
        assert_eq!(name, "mcp__my-server__list_items");
    }
}
