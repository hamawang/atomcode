//! MCP server request handlers.
//!
//! Each handler corresponds to a single JSON-RPC method exposed by the
//! AtomCode MCP server. They are pure functions (or async fns) that take
//! parsed params and return a `serde_json::Value` result or an error tuple.

use std::sync::Arc;

use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::tool::{ToolContext, ToolRegistry};

/// Tools exposed through the MCP server interface.
/// Only semantic / code-graph tools are whitelisted — no filesystem writes.
const ALLOWED_TOOLS: &[&str] = &[
    "list_symbols",
    "read_symbol",
    "find_references",
    "trace_callers",
    "trace_callees",
    "trace_chain",
    "blast_radius",
    "file_dependencies",
    "diagnostics",
];

/// Check whether a tool name is in the whitelist.
pub fn is_allowed(name: &str) -> bool {
    ALLOWED_TOOLS.contains(&name)
}

// ─── initialize ─────────────────────────────────────────────────────────────

/// Handle `initialize` — returns server capabilities and protocol version.
pub fn handle_initialize() -> Value {
    json!({
        "protocolVersion": "2024-11-05",
        "capabilities": {
            "tools": {
                "listChanged": false
            }
        },
        "serverInfo": {
            "name": "atomcode",
            "version": env!("CARGO_PKG_VERSION")
        }
    })
}

// ─── tools/list ─────────────────────────────────────────────────────────────

/// Handle `tools/list` — returns whitelisted tool definitions.
pub async fn handle_tools_list(registry: &ToolRegistry) -> Value {
    let defs = registry.get_definitions().await;
    let tools: Vec<Value> = defs
        .into_iter()
        .filter(|d| is_allowed(d.name))
        .map(|d| {
            json!({
                "name": d.name,
                "description": d.description,
                "inputSchema": d.parameters,
            })
        })
        .collect();

    json!({ "tools": tools })
}

// ─── tools/call ─────────────────────────────────────────────────────────────

/// Handle `tools/call` — validates, executes, and wraps the result.
///
/// Returns `Ok(Value)` on success (even if the tool itself reports an error —
/// that is conveyed via `isError` inside the content). Returns `Err((code,
/// msg))` only for JSON-RPC level failures (invalid params, tool not found).
pub async fn handle_tools_call(
    params: Option<&Value>,
    registry: &ToolRegistry,
    tool_context: &Arc<Mutex<ToolContext>>,
) -> Result<Value, (i32, String)> {
    let params = params.ok_or((-32602, "Invalid params: missing params".to_string()))?;

    let name = params
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or((-32602, "Invalid params: missing 'name'".to_string()))?;

    if !is_allowed(name) {
        return Err((-32601, format!("Tool not found: {}", name)));
    }

    let tool = registry
        .get(name)
        .await
        .ok_or((-32601, format!("Tool not found: {}", name)))?;

    // Serialize arguments to a JSON string for Tool::execute.
    let args_value = params.get("arguments").cloned().unwrap_or(json!({}));
    let args_str = serde_json::to_string(&args_value).unwrap_or_else(|_| "{}".to_string());

    let ctx = tool_context.lock().await;
    let result = tool.execute(&args_str, &ctx).await;

    match result {
        Ok(tool_result) => Ok(json!({
            "content": [{
                "type": "text",
                "text": tool_result.output
            }],
            "isError": !tool_result.success
        })),
        Err(e) => {
            // Tool execution errors become isError content, NOT JSON-RPC errors.
            Ok(json!({
                "content": [{
                    "type": "text",
                    "text": format!("Error: {}", e)
                }],
                "isError": true
            }))
        }
    }
}
