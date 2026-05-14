//! AgentEvent → ACP SessionUpdate adapter.
//!
//! Pure mapping functions — no I/O, no async. Each function converts an
//! internal event into the corresponding ACP `SessionUpdate` variant that
//! the transport layer will serialize and push to the client.

use serde_json::Value;

use super::protocol::{
    ContentBlock, PermissionOption, PermissionOptionKind, PermissionOutcome, PlanEntry,
    PlanEntryPriority, PlanEntryStatus, SessionUpdate, ToolCallContent, ToolCallLocation,
    ToolCallStatus, ToolKind,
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

/// Extract file locations from tool arguments for client-side navigation.
pub fn extract_locations(name: &str, input: &Value) -> Option<Vec<ToolCallLocation>> {
    let path = match name {
        "read_file" | "edit_file" | "search_replace" | "write_file" | "create_file" => {
            input.get("file_path")?.as_str()
        }
        "grep" | "glob" | "list_directory" => input.get("path")?.as_str(),
        _ => return None,
    }?;

    if path.is_empty() {
        return None;
    }

    let line = input.get("offset").and_then(|v| v.as_u64());

    Some(vec![ToolCallLocation {
        path: path.to_owned(),
        line,
    }])
}

/// Map a tool-use-started event to a `ToolCall` with status `InProgress`.
///
/// `arguments` is the raw JSON string from the model; if it is not valid
/// JSON it is stored as a plain JSON string value.
pub fn map_tool_started(id: &str, name: &str, arguments: &str) -> SessionUpdate {
    let raw_input: Value =
        serde_json::from_str(arguments).unwrap_or_else(|_| Value::String(arguments.to_owned()));

    let title = build_tool_title(name, &raw_input);
    let locations = extract_locations(name, &raw_input);

    SessionUpdate::ToolCall {
        tool_call_id: id.to_owned(),
        title,
        kind: Some(infer_tool_kind(name)),
        status: Some(ToolCallStatus::InProgress),
        content: Some(build_tool_input_content(name, &raw_input, id)),
        locations,
        raw_input: Some(raw_input),
        raw_output: None,
    }
}

pub(super) fn build_tool_input_content(
    name: &str,
    input: &Value,
    call_id: &str,
) -> Vec<ToolCallContent> {
    if !input.is_object() {
        return vec![ToolCallContent::Content {
            content: ContentBlock::Text {
                text: format!("[{name}]\n{}", format_tool_value(input)),
            },
        }];
    }

    let text = match name {
        "bash" => {
            let cmd = input.get("command").and_then(|v| v.as_str()).unwrap_or("");
            let desc = input
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let mut s = format!("[bash]\n$ {cmd}");
            if !desc.is_empty() {
                s.push_str(&format!("\n\n{desc}"));
            }
            return vec![
                ToolCallContent::Content {
                    content: ContentBlock::Text { text: s },
                },
                ToolCallContent::Terminal {
                    terminal_id: format!("term-{call_id}"),
                },
            ];
        }
        "read_file" => {
            let path = input
                .get("file_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let offset = input.get("offset").and_then(|v| v.as_u64());
            let limit = input.get("limit").and_then(|v| v.as_u64());
            let mut s = format!("[read_file]\n{path}");
            if let Some(o) = offset {
                s.push_str(&format!("\noffset: {o}"));
            }
            if let Some(l) = limit {
                s.push_str(&format!("  limit: {l}"));
            }
            s
        }
        "edit_file" | "search_replace" => {
            let path = input
                .get("file_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let old = input
                .get("old_string")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let new = input
                .get("new_string")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            return vec![ToolCallContent::Diff {
                path: path.to_owned(),
                new_text: new.to_owned(),
                old_text: Some(old.to_owned()),
            }];
        }
        "create_file" | "write_file" => {
            let path = input
                .get("file_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let content = input.get("content").and_then(|v| v.as_str()).unwrap_or("");
            let preview = truncate_str(content, 300);
            format!("[write_file]\n{path}\n\n{preview}")
        }
        "grep" => {
            let pattern = input.get("pattern").and_then(|v| v.as_str()).unwrap_or("");
            let path = input.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            let glob = input.get("glob").and_then(|v| v.as_str());
            let mut s = format!("[grep]\npattern: {pattern}\npath: {path}");
            if let Some(g) = glob {
                s.push_str(&format!("\nglob: {g}"));
            }
            s
        }
        "glob" => {
            let pattern = input.get("pattern").and_then(|v| v.as_str()).unwrap_or("");
            let path = input.get("path").and_then(|v| v.as_str());
            let mut s = format!("[glob]\npattern: {pattern}");
            if let Some(p) = path {
                s.push_str(&format!("\npath: {p}"));
            }
            s
        }
        "list_directory" => {
            let path = input.get("path").and_then(|v| v.as_str()).unwrap_or(".");
            format!("[list_directory]\n{path}")
        }
        "web_fetch" => {
            let url = input.get("url").and_then(|v| v.as_str()).unwrap_or("");
            let prompt = input.get("prompt").and_then(|v| v.as_str()).unwrap_or("");
            let mut s = format!("[web_fetch]\n{url}");
            if !prompt.is_empty() {
                s.push_str(&format!("\n\nprompt: {prompt}"));
            }
            s
        }
        "web_search" => {
            let query = input.get("query").and_then(|v| v.as_str()).unwrap_or("");
            format!("[web_search]\n{query}")
        }
        other if other.starts_with("mcp__") => {
            let readable = mcp_readable_name(other);
            let formatted = serde_json::to_string_pretty(input).unwrap_or_default();
            format!("[{readable}]\n{formatted}")
        }
        other => {
            let formatted = format_tool_value(input);
            format!("[{other}]\n{formatted}")
        }
    };
    vec![ToolCallContent::Content {
        content: ContentBlock::Text { text },
    }]
}

fn format_tool_value(input: &Value) -> String {
    match input {
        Value::String(s) => s.clone(),
        _ => serde_json::to_string_pretty(input).unwrap_or_else(|_| input.to_string()),
    }
}

/// Lookup the title verb + JSON field for a tool. `None` means the tool is
/// not a known built-in (caller falls back to MCP / generic rendering).
fn title_presentation(name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    // (verb, json field, fallback when field is missing/empty)
    Some(match name {
        "bash" => ("Run", "command", ""),
        "read_file" => ("Read", "file_path", ""),
        "edit_file" | "search_replace" => ("Edit", "file_path", ""),
        "create_file" | "write_file" => ("Write", "file_path", ""),
        "glob" => ("Glob", "pattern", ""),
        "grep" => ("Grep", "pattern", ""),
        "list_directory" => ("List", "path", "."),
        "web_fetch" => ("Fetch", "url", ""),
        "web_search" => ("Search", "query", ""),
        _ => return None,
    })
}

const TITLE_TRUNCATE_LIMIT: usize = 80;

fn build_tool_title(name: &str, input: &Value) -> String {
    if let Some((verb, field, fallback)) = title_presentation(name) {
        let raw = input.get(field).and_then(|v| v.as_str()).unwrap_or(fallback);
        if raw.is_empty() {
            return verb.to_owned();
        }
        let short = truncate_str(raw, TITLE_TRUNCATE_LIMIT);
        return format!("{verb}: {short}");
    }

    // MCP tools: mcp__<server>__<tool> → "<server>/<tool>: <first arg hint>"
    if name.starts_with("mcp__") {
        let readable = mcp_readable_name(name);
        let hint = ["query", "command", "path", "url", "text", "pattern"]
            .iter()
            .find_map(|key| input.get(*key).and_then(|v| v.as_str()))
            .unwrap_or("");
        if hint.is_empty() {
            return readable;
        }
        let short = truncate_str(hint, 60);
        return format!("{readable}: {short}");
    }

    name.to_owned()
}

/// Turn `mcp__server__tool_name` into the human-readable `server/tool_name`.
fn mcp_readable_name(name: &str) -> String {
    let stripped = name.strip_prefix("mcp__").unwrap_or(name);
    // Split on the first `__` to get server and tool parts.
    if let Some(pos) = stripped.find("__") {
        let server = &stripped[..pos];
        let tool = &stripped[pos + 2..];
        format!("{server}/{tool}")
    } else {
        stripped.to_owned()
    }
}

/// Truncate a string to `max` bytes at a char boundary, appending "..." if
/// it was shortened.
fn truncate_str(s: &str, max: usize) -> &str {
    if s.len() <= max {
        s
    } else {
        // Find the last char boundary at or before `max`.
        let end = s
            .char_indices()
            .take_while(|(i, _)| *i <= max)
            .last()
            .map(|(i, _)| i)
            .unwrap_or(0);
        &s[..end]
    }
}

/// Map a streaming tool-output chunk to a `ToolCallUpdate` (still in progress).
pub fn map_tool_output_chunk(
    call_id: &str,
    chunk: &str,
    locations: Option<Vec<ToolCallLocation>>,
) -> SessionUpdate {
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
        locations,
        raw_input: None,
        raw_output: None,
    }
}

/// Maximum characters of tool output kept in the ACP update.
/// Longer outputs are truncated with a trailing marker so the client
/// knows the full result was clipped.
const MAX_TOOL_OUTPUT_CHARS: usize = 8000;

/// Truncate `text` to at most `MAX_TOOL_OUTPUT_CHARS`, appending a
/// hint when truncation occurs.
fn truncate_output(text: &str) -> String {
    if text.len() <= MAX_TOOL_OUTPUT_CHARS {
        text.to_owned()
    } else {
        let mut s = text[..MAX_TOOL_OUTPUT_CHARS].to_owned();
        s.push_str("\n\n... (output truncated)");
        s
    }
}

/// Map a completed tool result to a `ToolCallUpdate` with final status.
///
/// Both `content` (structured) and `raw_output` (plain JSON string) are
/// populated so that clients that read either field get the result.
/// Very long outputs are truncated to avoid overwhelming the transport.
pub fn map_tool_result(
    call_id: &str,
    output: &str,
    success: bool,
    locations: Option<Vec<ToolCallLocation>>,
) -> SessionUpdate {
    let status = if success {
        ToolCallStatus::Completed
    } else {
        ToolCallStatus::Failed
    };

    let truncated = truncate_output(output);

    SessionUpdate::ToolCallUpdate {
        tool_call_id: call_id.to_owned(),
        title: None,
        kind: None,
        status: Some(status),
        content: Some(vec![ToolCallContent::Content {
            content: ContentBlock::Text {
                text: truncated.clone(),
            },
        }]),
        locations,
        raw_input: None,
        raw_output: Some(Value::String(truncated)),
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
/// Supports both SDK shapes seen in the wild:
///   - wrapped: `{"outcome": {"outcome": "selected", "optionId": "..."}}`
///   - flat:    `{"outcome": "selected", "optionId": "..."}`
///
/// Returns `None` if the input is `None` or matches neither shape.
pub fn parse_permission_outcome(result: &Option<Value>) -> Option<PermissionOutcome> {
    let val = result.as_ref()?;
    // Try the wrapped shape first — older SDKs (incl. current Happy) double-wrap.
    if let Some(inner) = val.get("outcome") {
        if let Ok(outcome) = serde_json::from_value::<PermissionOutcome>(inner.clone()) {
            return Some(outcome);
        }
    }
    // Fall back to the flat shape — the schema-correct form per the ACP spec.
    serde_json::from_value::<PermissionOutcome>(val.clone()).ok()
}

/// Apply AtomCode's `todo` tool args to an ACP `plan` snapshot.
///
/// IDs blend a content-derived hash with the insertion counter, so that
/// (a) a given task keeps a stable id across an `add`/`update` pair even
/// if a future `add` shifts the counter, and (b) the client sees a unique
/// string id per entry.
///
/// `update` matches by *position* (the agent's `todo` tool uses 1-based
/// sequence ids, which line up with our entries vector) rather than by id
/// string, because the agent does not know the hash we generate.
pub fn map_todo_args_to_plan(
    arguments: &str,
    entries: &mut Vec<PlanEntry>,
    next_id: &mut usize,
) -> Option<SessionUpdate> {
    let input: Value = serde_json::from_str(arguments).ok()?;
    let action = input.get("action")?.as_str()?;

    match action {
        "add" => {
            let content = input
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("Untitled task")
                .to_owned();
            let id = stable_plan_id(&content, *next_id);
            *next_id += 1;
            entries.push(PlanEntry {
                id,
                content,
                status: PlanEntryStatus::Pending,
                priority: PlanEntryPriority::Medium,
                location: None,
            });
        }
        "update" => {
            // Agent's `todo` tool uses 1-based sequence ids matching our
            // entry order. Match by position, then by id-suffix as a fallback.
            let raw_id = input.get("id")?.as_u64()?;
            let agent_id_str = raw_id.to_string();
            let status = input
                .get("status")
                .and_then(|v| v.as_str())
                .map(todo_status_to_plan_status)
                .unwrap_or(PlanEntryStatus::InProgress);
            let position = (raw_id as usize).checked_sub(1);
            // NLL-friendly chained lookup: by index first, then by id suffix.
            let entry = if let Some(p) = position {
                if entries.get(p).is_some() {
                    entries.get_mut(p)
                } else {
                    entries
                        .iter_mut()
                        .find(|entry| entry.id.ends_with(&format!("-{agent_id_str}")))
                }
            } else {
                entries
                    .iter_mut()
                    .find(|entry| entry.id.ends_with(&format!("-{agent_id_str}")))
            }?;
            entry.status = status;
        }
        "list" => return None,
        _ => return None,
    }

    Some(SessionUpdate::Plan {
        entries: entries.clone(),
    })
}

/// Build a plan-entry id that is stable across a single ACP session: the
/// content hash makes the prefix deterministic per task content, and the
/// counter keeps it unique when duplicate content is added.
fn stable_plan_id(content: &str, counter: usize) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    content.hash(&mut hasher);
    let hash = hasher.finish() & 0xffff_ff;
    format!("p{hash:06x}-{counter}")
}

fn todo_status_to_plan_status(status: &str) -> PlanEntryStatus {
    match status {
        "completed" => PlanEntryStatus::Completed,
        "in_progress" => PlanEntryStatus::InProgress,
        _ => PlanEntryStatus::Pending,
    }
}
