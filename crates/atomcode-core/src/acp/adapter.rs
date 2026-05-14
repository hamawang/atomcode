//! AgentEvent → ACP SessionUpdate adapter.
//!
//! Pure mapping functions — no I/O, no async. Each function converts an
//! internal event into the corresponding ACP `SessionUpdate` variant that
//! the transport layer will serialize and push to the client.

use serde_json::Value;

use super::protocol::{
    ContentBlock, PermissionOption, PermissionOptionKind, PermissionOutcome, SessionUpdate,
    ToolKind, ToolStatus,
};

// ── Text / reasoning deltas ────────────────────────────────────────────────

/// Map a text output delta to an `AgentMessageChunk`.
pub fn map_text_delta(text: &str) -> SessionUpdate {
    SessionUpdate::AgentMessageChunk {
        content: ContentBlock::Text {
            text: text.to_owned(),
        },
    }
}

/// Map a reasoning / thinking delta to an `AgentThoughtChunk`.
pub fn map_reasoning_delta(thought: &str) -> SessionUpdate {
    SessionUpdate::AgentThoughtChunk {
        content: ContentBlock::Text {
            text: thought.to_owned(),
        },
    }
}

// ── Tool lifecycle ─────────────────────────────────────────────────────────

/// Map a tool-use-started event to a `ToolCall` with status `Running`.
///
/// `arguments` is the raw JSON string from the model; if it is not valid
/// JSON it is stored as a plain JSON string value.
pub fn map_tool_started(id: &str, name: &str, arguments: &str) -> SessionUpdate {
    let input: Value =
        serde_json::from_str(arguments).unwrap_or_else(|_| Value::String(arguments.to_owned()));

    SessionUpdate::ToolCall {
        tool_call_id: id.to_owned(),
        tool_name: name.to_owned(),
        tool_kind: infer_tool_kind(name),
        status: ToolStatus::Running,
        input,
        output: None,
        error: None,
    }
}

/// Map a streaming tool-output chunk to a `ToolCallUpdate` (still running).
pub fn map_tool_output_chunk(call_id: &str, chunk: &str) -> SessionUpdate {
    SessionUpdate::ToolCallUpdate {
        tool_call_id: call_id.to_owned(),
        status: ToolStatus::Running,
        output: Some(chunk.to_owned()),
        error: None,
    }
}

/// Map a completed tool result to a `ToolCallUpdate` with final status.
pub fn map_tool_result(call_id: &str, output: &str, success: bool) -> SessionUpdate {
    if success {
        SessionUpdate::ToolCallUpdate {
            tool_call_id: call_id.to_owned(),
            status: ToolStatus::Completed,
            output: Some(output.to_owned()),
            error: None,
        }
    } else {
        SessionUpdate::ToolCallUpdate {
            tool_call_id: call_id.to_owned(),
            status: ToolStatus::Failed,
            output: None,
            error: Some(output.to_owned()),
        }
    }
}

// ── Tool kind inference ────────────────────────────────────────────────────

/// Infer the [`ToolKind`] from a tool name string.
///
/// - `mcp__*`    → `Mcp`
/// - `skill__*`  → `Skill`
/// - everything else → `Native` (built-in tool)
///
/// `Computer` is reserved for future computer-use tools and is not
/// currently inferred from any name.
pub fn infer_tool_kind(tool_name: &str) -> ToolKind {
    if tool_name.starts_with("mcp__") {
        ToolKind::Mcp
    } else if tool_name.starts_with("skill__") {
        ToolKind::Skill
    } else {
        ToolKind::Native
    }
}

// ── Permission helpers ─────────────────────────────────────────────────────

/// Build the three fixed permission options presented to the user.
pub fn build_permission_options() -> Vec<PermissionOption> {
    vec![
        PermissionOption {
            kind: PermissionOptionKind::Allow,
            label: "Allow once".to_owned(),
            description: Some("Allow this tool call to proceed.".to_owned()),
        },
        PermissionOption {
            kind: PermissionOptionKind::AllowAlways,
            label: "Allow always".to_owned(),
            description: Some(
                "Always allow this tool for the rest of the session.".to_owned(),
            ),
        },
        PermissionOption {
            kind: PermissionOptionKind::Deny,
            label: "Deny".to_owned(),
            description: Some("Reject this tool call.".to_owned()),
        },
    ]
}

/// Parse the client's permission response into a [`PermissionOutcome`].
///
/// Expects a JSON object like `{ "outcome": "allowed" }`.
/// Returns `None` if the input is `None` or cannot be parsed.
pub fn parse_permission_outcome(result: &Option<Value>) -> Option<PermissionOutcome> {
    let val = result.as_ref()?;
    let outcome_str = val.get("outcome")?.as_str()?;
    match outcome_str {
        "allowed" => Some(PermissionOutcome::Allowed),
        "denied" => Some(PermissionOutcome::Denied),
        "allowed_always" => Some(PermissionOutcome::AllowedAlways),
        _ => None,
    }
}
