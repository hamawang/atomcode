//! McpClient — JSON-RPC protocol handler for a single MCP server.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::json;

use crate::config::McpServerConfig;

use super::transport::{HttpTransport, StdioTransport, Transport};

/// Timeout for the initialize handshake.
const INIT_TIMEOUT: Duration = Duration::from_secs(5);
/// Timeout for tools/list.
const LIST_TIMEOUT: Duration = Duration::from_secs(5);
/// Timeout for tools/call.
const CALL_TIMEOUT: Duration = Duration::from_secs(60);

/// A tool definition returned by an MCP server.
#[derive(Debug, Clone)]
pub struct McpToolDef {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}

/// Result of a tools/call invocation.
#[derive(Debug)]
pub struct McpToolResult {
    pub content: String,
    pub is_error: bool,
}

/// Deserialization helpers for MCP protocol responses.
#[derive(Deserialize)]
struct ToolsListResult {
    #[serde(default)]
    tools: Vec<RawToolDef>,
}

#[derive(Deserialize)]
struct RawToolDef {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, rename = "inputSchema")]
    input_schema: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct ToolCallResult {
    #[serde(default)]
    content: Vec<ContentPart>,
    #[serde(default, rename = "isError")]
    is_error: bool,
}

#[derive(Deserialize)]
struct ContentPart {
    #[serde(default, rename = "type")]
    _type: String,
    #[serde(default)]
    text: Option<String>,
}

pub struct McpClient {
    transport: Transport,
    next_id: AtomicU64,
    pub server_name: String,
}

impl McpClient {
    /// Connect to an MCP server: spawn process or open HTTP connection,
    /// then perform the initialize handshake.
    pub async fn connect(config: &McpServerConfig, server_name: &str) -> Result<Self> {
        let transport = if config.is_http() {
            let url = config.url.as_deref()
                .ok_or_else(|| anyhow::anyhow!("HTTP MCP server '{}' missing url", server_name))?;
            Transport::Http(HttpTransport::new(url))
        } else {
            Transport::Stdio(StdioTransport::spawn(&config.command, &config.args, &config.env)?)
        };

        let mut client = Self {
            transport,
            next_id: AtomicU64::new(1),
            server_name: server_name.to_string(),
        };

        client.initialize().await?;

        Ok(client)
    }

    /// Perform the MCP initialize handshake.
    async fn initialize(&mut self) -> Result<()> {
        let id = self.next_id();

        // Send initialize request
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {
                    "name": "atomcode",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        });
        self.transport.send(&req).await?;

        // Wait for response matching our request id
        let resp = self.receive_response(id, INIT_TIMEOUT).await
            .context("MCP initialize handshake failed")?;

        // Check for error
        if let Some(error) = resp.get("error") {
            anyhow::bail!("MCP initialize error: {}", error);
        }

        // Send initialized notification (no id, no response expected)
        let notification = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        self.transport.send(&notification).await?;

        Ok(())
    }

    /// List all tools provided by this server.
    pub async fn list_tools(&mut self) -> Result<Vec<McpToolDef>> {
        let id = self.next_id();

        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/list"
        });
        self.transport.send(&req).await?;

        let resp = self.receive_response(id, LIST_TIMEOUT).await
            .context("MCP tools/list failed")?;

        if let Some(error) = resp.get("error") {
            anyhow::bail!("MCP tools/list error: {}", error);
        }

        let result_val = resp.get("result").cloned()
            .ok_or_else(|| anyhow::anyhow!("MCP tools/list response missing 'result' field"))?;
        let result: ToolsListResult = serde_json::from_value(result_val)?;

        Ok(result
            .tools
            .into_iter()
            .map(|t| McpToolDef {
                name: t.name,
                description: t.description.unwrap_or_default(),
                input_schema: t.input_schema.unwrap_or(json!({"type": "object"})),
            })
            .collect())
    }

    /// Call a tool on this server.
    pub async fn call_tool(
        &mut self,
        name: &str,
        arguments: serde_json::Value,
    ) -> Result<McpToolResult> {
        let id = self.next_id();

        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": arguments
            }
        });
        self.transport.send(&req).await?;

        let resp = self.receive_response(id, CALL_TIMEOUT).await
            .context("MCP tools/call timeout")?;

        if let Some(error) = resp.get("error") {
            return Ok(McpToolResult {
                content: format!("MCP error: {}", error),
                is_error: true,
            });
        }

        let result_val = resp.get("result").cloned()
            .ok_or_else(|| anyhow::anyhow!("MCP tools/call response missing 'result' field"))?;
        let result: ToolCallResult = serde_json::from_value(result_val)?;

        // Concatenate all text content parts
        let content = result
            .content
            .iter()
            .filter_map(|p| p.text.as_deref())
            .collect::<Vec<_>>()
            .join("\n");

        Ok(McpToolResult {
            content: if content.is_empty() {
                "(no output)".to_string()
            } else {
                content
            },
            is_error: result.is_error,
        })
    }

    /// Shutdown the server process.
    pub async fn shutdown(&mut self) {
        self.transport.shutdown().await;
    }

    /// Receive a JSON-RPC response matching the expected id.
    /// Skips notifications (messages without id) to avoid mismatched responses.
    /// Receive a JSON-RPC response matching the expected id.
    /// Skips notifications (messages without id) with a safety limit.
    /// Wait for a JSON-RPC response with the given id, skipping notifications.
    ///
    /// MCP servers may send asynchronous notifications (no `id` field) or
    /// out-of-order responses at any time. Per the JSON-RPC 2.0 spec,
    /// notifications are fire-and-forget and don't require a response, so
    /// skipping them here is correct. The 1000-message cap prevents infinite
    /// loops if a server floods notifications.
    async fn receive_response(
        &mut self,
        expected_id: u64,
        timeout: Duration,
    ) -> Result<serde_json::Value> {
        let deadline = tokio::time::Instant::now() + timeout;
        let mut skipped = 0u32;
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                anyhow::bail!("MCP response timeout waiting for id={}", expected_id);
            }
            let resp = self.transport.receive_timeout(remaining).await?;
            if let Some(resp_id) = resp.get("id").and_then(|v| v.as_u64()) {
                if resp_id == expected_id {
                    return Ok(resp);
                }
            }
            skipped += 1;
            if skipped > 1000 {
                anyhow::bail!("Too many unmatched messages from MCP server while waiting for id={}", expected_id);
            }
        }
    }

    fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_tools_list_result() {
        let json = json!({
            "tools": [
                {
                    "name": "get_weather",
                    "description": "Get weather for a city",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "city": { "type": "string" }
                        },
                        "required": ["city"]
                    }
                }
            ]
        });
        let result: ToolsListResult = serde_json::from_value(json).unwrap();
        assert_eq!(result.tools.len(), 1);
        assert_eq!(result.tools[0].name, "get_weather");
    }

    #[test]
    fn test_parse_tool_call_result() {
        let json = json!({
            "content": [
                { "type": "text", "text": "It's sunny, 25°C" }
            ],
            "isError": false
        });
        let result: ToolCallResult = serde_json::from_value(json).unwrap();
        assert!(!result.is_error);
        assert_eq!(result.content[0].text.as_deref(), Some("It's sunny, 25°C"));
    }

    #[test]
    fn test_parse_tool_call_error() {
        let json = json!({
            "content": [
                { "type": "text", "text": "City not found" }
            ],
            "isError": true
        });
        let result: ToolCallResult = serde_json::from_value(json).unwrap();
        assert!(result.is_error);
    }

    #[test]
    fn test_parse_empty_tools_list() {
        let json = json!({ "tools": [] });
        let result: ToolsListResult = serde_json::from_value(json).unwrap();
        assert!(result.tools.is_empty());
    }
}
