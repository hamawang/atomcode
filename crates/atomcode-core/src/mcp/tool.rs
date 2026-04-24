//! McpTool — wraps a remote MCP tool as a native Tool trait implementation.

use std::sync::Arc;

use anyhow::Result;
use async_trait::async_trait;
use tokio::sync::Mutex;

use crate::tool::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

use super::client::McpClient;

/// A tool backed by a remote MCP server.
pub struct McpTool {
    /// Leaked static name for ToolDef compatibility. Created once in new(),
    /// lives for the process lifetime (MCP tools are never unregistered).
    static_name: &'static str,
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
        // SAFETY: Box::leak is intentional here. McpTool instances are created once
        // during MCP server initialization and live for the entire process lifetime
        // (they are stored in the ToolRegistry which is never dropped). The leaked
        // string avoids per-call allocation in definition() which returns &'static str.
        // Total leak is bounded: one short string per MCP tool (typically < 50 tools).
        let name_string = format!("mcp__{}__{}", server_name, remote_name);
        let static_name: &'static str = Box::leak(name_string.into_boxed_str());
        Self {
            static_name,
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
            name: self.static_name,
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
