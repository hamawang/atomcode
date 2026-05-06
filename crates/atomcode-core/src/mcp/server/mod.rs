//! MCP server module — exposes AtomCode tools over JSON-RPC / stdio.

pub mod handlers;
pub mod stdio;

use std::sync::Arc;

use serde_json::json;
use tokio::sync::Mutex;

use crate::mcp::types::{IncomingJsonRpcRequest, OutgoingError, OutgoingJsonRpcResponse};
use crate::tool::{ToolContext, ToolRegistry};

/// Central request dispatcher for the MCP server.
///
/// Routes incoming JSON-RPC requests to the appropriate handler and
/// constructs the outgoing response envelope.
pub struct Dispatcher {
    tool_registry: Arc<ToolRegistry>,
    tool_context: Arc<Mutex<ToolContext>>,
}

impl Dispatcher {
    pub fn new(
        tool_registry: Arc<ToolRegistry>,
        tool_context: Arc<Mutex<ToolContext>>,
    ) -> Self {
        Self {
            tool_registry,
            tool_context,
        }
    }

    /// Parse `raw` as a JSON-RPC request, route to the matching handler, and
    /// return an `OutgoingJsonRpcResponse`.  Returns `None` for notifications
    /// (requests without an `id`).
    pub async fn dispatch(&self, raw: &str) -> Option<OutgoingJsonRpcResponse> {
        let req: IncomingJsonRpcRequest = match serde_json::from_str(raw) {
            Ok(r) => r,
            Err(e) => {
                return Some(OutgoingJsonRpcResponse {
                    jsonrpc: "2.0",
                    id: serde_json::Value::Null,
                    result: None,
                    error: Some(OutgoingError {
                        code: -32700,
                        message: format!("Parse error: {}", e),
                        data: None,
                    }),
                });
            }
        };

        // Notifications (no id) → no response.
        let id = match req.id {
            Some(id) => id,
            None => {
                // "notifications/initialized" and other notifications.
                return None;
            }
        };

        let (result, error) = match req.method.as_str() {
            "initialize" => (Some(handlers::handle_initialize()), None),

            "notifications/initialized" => {
                // Should not normally carry an id, but if it does, ack it.
                return None;
            }

            "ping" => (Some(json!({})), None),

            "tools/list" => {
                let val = handlers::handle_tools_list(&self.tool_registry).await;
                (Some(val), None)
            }

            "tools/call" => {
                match handlers::handle_tools_call(
                    req.params.as_ref(),
                    &self.tool_registry,
                    &self.tool_context,
                )
                .await
                {
                    Ok(val) => (Some(val), None),
                    Err((code, message)) => (
                        None,
                        Some(OutgoingError {
                            code,
                            message,
                            data: None,
                        }),
                    ),
                }
            }

            _ => (
                None,
                Some(OutgoingError {
                    code: -32601,
                    message: format!("Method not found: {}", req.method),
                    data: None,
                }),
            ),
        };

        Some(OutgoingJsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result,
            error,
        })
    }
}
