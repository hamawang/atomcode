//! AgentEvent → ACP SessionUpdate adapter.
//!
//! Pure mapping functions — no I/O, no async. Each function converts an
//! internal event into the corresponding ACP `SessionUpdate` variant that
//! the transport layer will serialize and push to the client.

use serde_json::Value;

use super::protocol::{
    ContentBlock, PermissionOption, PermissionOptionKind, PermissionOutcome, SessionUpdate,
    ToolCallContent, ToolCallStatus, ToolKind,
};

// ── Text / reasoning deltas ────────────────────────────────────────────────

/// Map a text output delta to an `AgentMessageChunk`.
pub fn map_text_delta(text: &str) -> SessionUpdate {
    SessionUpdate::AgentMessageChunk {
        content: ContentBlock::Text {
            text: text.to_owned(),
        },
        message_id: None,
    }
}

/// Map a reasoning / thinking delta to an `AgentThoughtChunk`.
pub fn map_reasoning_delta(thought: &str) -> SessionUpdate {
    SessionUpdate::AgentThoughtChunk {
        content: ContentBlock::Text {
            text: thought.to_owned(),
        },
        message_id: None,
    }
}

// ── Tool lifecycle ─────────────────────────────────────────────────────────

/// Map a tool-use-started event to a `ToolCall` with status `InProgress`.
///
/// `arguments` is the raw JSON string from the model; if it is not valid
/// JSON it is stored as a plain JSON string value.
pub fn map_tool_started(id: &str, name: &str, arguments: &str) -> SessionUpdate {
    let raw_input: Value =
        serde_json::from_str(arguments).unwrap_or_else(|_| Value::String(arguments.to_owned()));

    let title = build_tool_title(name, &raw_input);

    SessionUpdate::ToolCall {
        tool_call_id: id.to_owned(),
        title,
        kind: Some(infer_tool_kind(name)),
        status: Some(ToolCallStatus::InProgress),
        content: None,
        locations: None,
        raw_input: Some(raw_input),
        raw_output: None,
    }
}

fn build_tool_title(name: &str, input: &Value) -> String {
    match name {
        "bash" => {
            let cmd = input.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let short = if cmd.len() > 80 { &cmd[..80] } else { cmd };
            format!("Run: {short}")
        }
        "read_file" => {
            let path = input.get("file_path").and_then(|v| v.as_str()).unwrap_or("");
            format!("Read: {path}")
        }
        "edit_file" | "search_replace" => {
            let path = input.get("file_path").and_then(|v| v.as_str()).unwrap_or("");
            format!("Edit: {path}")
        }
        "create_file" | "write_file" => {
            let path = input.get("file_path").and_then(|v| v.as_str()).unwrap_or("");
            format!("Write: {path}")
        }
        "glob" => {
            let pat = input.get("pattern").and_then(|v| v.as_str()).unwrap_or("");
            format!("Glob: {pat}")
        }
        "grep" => {
            let pat = input.get("pattern").and_then(|v| v.as_str()).unwrap_or("");
            format!("Grep: {pat}")
        }
        "list_directory" => {
            let path = input.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            format!("List: {path}")
        }
        "web_fetch" => {
            let url = input.get("url").and_then(|v| v.as_str()).unwrap_or("");
            format!("Fetch: {url}")
        }
        "web_search" => {
            let q = input.get("query").and_then(|v| v.as_str()).unwrap_or("");
            format!("Search: {q}")
        }
        other => other.to_owned(),
    }
}

/// Map a streaming tool-output chunk to a `ToolCallUpdate` (still in progress).
pub fn map_tool_output_chunk(call_id: &str, chunk: &str) -> SessionUpdate {
    SessionUpdate::ToolCallUpdate {
        tool_call_id: call_id.to_owned(),
        title: None,
        kind: None,
        status: Some(ToolCallStatus::InProgress),
        content: Some(vec![ToolCallContent::Content {
            content: ContentBlock::Text {
                text: chunk.to_owned(),
            },
        }]),
        locations: None,
        raw_input: None,
        raw_output: None,
    }
}

/// Map a completed tool result to a `ToolCallUpdate` with final status.
pub fn map_tool_result(call_id: &str, output: &str, success: bool) -> SessionUpdate {
    let status = if success {
        ToolCallStatus::Completed
    } else {
        ToolCallStatus::Failed
    };

    SessionUpdate::ToolCallUpdate {
        tool_call_id: call_id.to_owned(),
        title: None,
        kind: None,
        status: Some(status),
        content: Some(vec![ToolCallContent::Content {
            content: ContentBlock::Text {
                text: output.to_owned(),
            },
        }]),
        locations: None,
        raw_input: None,
        raw_output: None,
    }
}

// ── Tool kind inference ────────────────────────────────────────────────────

/// Infer the [`ToolKind`] from a tool name string.
///
/// Mapping (ACP SDK v0.21):
/// - `read_file`, `glob`, `grep`, `list_directory`, `read_tool_output` → `Read`
/// - `edit_file`, `create_file`, `write_file`, `search_replace` → `Edit`
/// - `bash` → `Execute`
/// - `web_fetch`, `web_search` → `Fetch`
/// - `mcp__*` → `Other`
/// - everything else → `Other`
pub fn infer_tool_kind(tool_name: &str) -> ToolKind {
    match tool_name {
        "read_file" | "glob" | "grep" | "list_directory" | "read_tool_output"
        | "file_dependencies" => ToolKind::Read,
        "edit_file" | "create_file" | "write_file" | "search_replace" => ToolKind::Edit,
        "bash" => ToolKind::Execute,
        "web_fetch" | "web_search" => ToolKind::Fetch,
        name if name.starts_with("mcp__") => ToolKind::Other,
        _ => ToolKind::Other,
    }
}

// ── Permission helpers ─────────────────────────────────────────────────────

/// Fixed option IDs used when building permission options.
pub const OPTION_ALLOW_ONCE: &str = "allow_once";
pub const OPTION_ALLOW_ALWAYS: &str = "allow_always";
pub const OPTION_REJECT_ONCE: &str = "reject_once";

/// Build the permission options presented to the user.
pub fn build_permission_options() -> Vec<PermissionOption> {
    vec![
        PermissionOption {
            option_id: OPTION_ALLOW_ONCE.to_owned(),
            name: "Allow once".to_owned(),
            kind: PermissionOptionKind::AllowOnce,
        },
        PermissionOption {
            option_id: OPTION_ALLOW_ALWAYS.to_owned(),
            name: "Allow always".to_owned(),
            kind: PermissionOptionKind::AllowAlways,
        },
        PermissionOption {
            option_id: OPTION_REJECT_ONCE.to_owned(),
            name: "Reject".to_owned(),
            kind: PermissionOptionKind::RejectOnce,
        },
    ]
}

/// Parse the client's permission response into a [`PermissionOutcome`].
///
/// The SDK sends `{ "outcome": { "outcome": "selected", "optionId": "..." } }`
/// or `{ "outcome": { "outcome": "cancelled" } }`.
/// Returns `None` if the input is `None` or cannot be parsed.
pub fn parse_permission_outcome(result: &Option<Value>) -> Option<PermissionOutcome> {
    let val = result.as_ref()?;
    // The result object has an `outcome` field containing the tagged enum.
    let outcome_val = val.get("outcome")?;
    serde_json::from_value::<PermissionOutcome>(outcome_val.clone()).ok()
}
