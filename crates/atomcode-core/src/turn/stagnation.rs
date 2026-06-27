//! Content-based stagnation detection for tool execution.
//!
//! Detects when the model is making the same tool calls with the same results
//! (i.e., going in circles) by computing SHA-256 signatures of tool executions
//! and tracking recent signatures in a rolling set.
//!
//! **Key insight**: for *mutating* tools (`edit_file`, `write_file`, `bash`,
//! `search_replace`, `create_file`) the arguments are included in the signature —
//! so two edits on *different* content are counted as distinct progress even if
//! both return "edit applied". For read-only tools (`read`, `grep`, `web_search`)
//! only the output matters.
//!
//! This is a *companion* to [`super::loop_guard`]: loop_guard catches
//! exact `(name, arguments)` repeats at the *dispatch* gate, while this
//! module catches repeats in *results* — a model can invoke `bash` with
//! different commands (passing loop_guard) but still get the exact same
//! output (making zero progress).

use std::collections::HashSet;

use sha2::{Digest, Sha256};

/// Tools whose identical *success* messages can still be real progress when
/// arguments differ (e.g., many consecutive `edit()` calls on the same file
/// each replace a different `old_string`).
const MUTATING_PROGRESS_TOOLS: &[&str] = &["edit_file", "write_file", "bash", "search_replace", "create_file"];

/// Max recent signatures before the set is cleared (keeps memory bounded).
const MAX_SIGNATURES: usize = 32;

/// Metadata keys that reflect per-run infrastructure rather than meaningful
/// content divergence. Stripped before building the signature so that
/// transient differences (e.g. a new session_id) don't falsely look like
/// forward progress.
const IGNORED_METADATA_KEYS: &[&str] = &[
    "attempts",
    "session_id",
    "child_session_id",
    "subagent_id",
    "duration_ms",
    "cache_hit",
];

// ── Public API ───────────────────────────────────────────────────────────────

/// Check whether a single tool execution made forward progress.
///
/// Returns `(made_progress, updated_signatures)`.
///
/// * `made_progress` — `true` if this execution is novel (genuine forward
///   progress), `false` if it's a repeat of something we've already seen
///   (stagnation).
/// * `updated_signatures` — the caller should store this for the **next**
///   call so the rolling set persists across the turn.
pub fn execution_made_progress(
    tool_name: &str,
    arguments: &serde_json::Value,
    result_content: &str,
    metadata: Option<&std::collections::HashMap<String, serde_json::Value>>,
    recent_signatures: &HashSet<String>,
) -> (bool, HashSet<String>) {
    // Error results never count as progress (and also shouldn't trigger
    // stagnation warnings — errors are legitimate events, not loops).
    // Return the original set unchanged.
    if result_content.is_empty() || result_content.contains("[error:") || result_content.contains("Error: ") {
        return (false, recent_signatures.clone());
    }

    let tool_args = if MUTATING_PROGRESS_TOOLS.contains(&tool_name) {
        Some(arguments)
    } else {
        None
    };

    let Some(sig) = build_tool_progress_signature(tool_name, result_content, metadata, tool_args)
    else {
        // Unserializable payload — can't judge, assume progress.
        return (true, recent_signatures.clone());
    };

    let mut updated = recent_signatures.clone();
    if updated.contains(&sig) {
        return (false, updated);
    }

    if updated.len() >= MAX_SIGNATURES {
        updated.clear();
    }
    updated.insert(sig);
    (true, updated)
}

// ── Internal helpers ─────────────────────────────────────────────────────────

/// Build a deterministic SHA-256 hex signature for one tool execution.
///
/// When `tool_arguments` is `Some` (mutating tools) the arguments are folded
/// into the signature so that *different* changes on *different* code produce
/// *different* signatures even if the tool returns identical-looking text.
fn build_tool_progress_signature(
    tool_name: &str,
    result_content: &str,
    metadata: Option<&std::collections::HashMap<String, serde_json::Value>>,
    tool_arguments: Option<&serde_json::Value>,
) -> Option<String> {
    let normalized_metadata = normalize_progress_metadata(metadata);

    let mut payload = serde_json::Map::new();
    payload.insert("tool".into(), serde_json::Value::String(tool_name.to_owned()));
    payload.insert("content".into(), serde_json::Value::String(result_content.to_owned()));
    payload.insert("metadata".into(), normalized_metadata);

    if let Some(args) = tool_arguments {
        payload.insert("arguments".into(), args.clone());
    }

    let serialized = serde_json::to_string(&serde_json::Value::Object(payload));
    let serialized = serialized.ok()?;
    // Defensive guard: serde_json::to_string always produces at least "{}" (2 chars)
    // for a valid JSON object, so this check should never trigger — kept as a
    // safety net in case of future refactoring.
    if serialized.is_empty() {
        return None;
    }

    let mut hasher = Sha256::new();
    hasher.update(serialized.as_bytes());
    let result = hasher.finalize();
    Some(format!("{result:x}"))
}

/// Strip per-run infrastructure keys from metadata before signing.
fn normalize_progress_metadata(
    metadata: Option<&std::collections::HashMap<String, serde_json::Value>>,
) -> serde_json::Value {
    let Some(meta) = metadata else {
        return serde_json::Value::Object(serde_json::Map::new());
    };

    let mut filtered = serde_json::Map::new();
    for (key, value) in meta {
        if !IGNORED_METADATA_KEYS.contains(&key.as_str()) {
            filtered.insert(key.clone(), value.clone());
        }
    }
    serde_json::Value::Object(filtered)
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn empty_result_is_not_progress() {
        let sigs = HashSet::new();
        let args = serde_json::json!({});
        let (progress, _) = execution_made_progress("read", &args, "", None, &sigs);
        assert!(!progress, "empty result cannot be progress");
    }

    #[test]
    fn error_content_is_not_progress() {
        let sigs = HashSet::new();
        let args = serde_json::json!({});
        let (progress, _) =
            execution_made_progress("read", &args, "[error: file not found]", None, &sigs);
        assert!(!progress, "error content cannot be progress");
    }

    #[test]
    fn error_capital_e_format_is_not_progress() {
        let sigs = HashSet::new();
        let args = serde_json::json!({});
        let (progress, _) =
            execution_made_progress("read", &args, "Error: unknown tool 'foo'", None, &sigs);
        assert!(!progress, "'Error: ' format cannot be progress");
    }

    #[test]
    fn first_execution_makes_progress() {
        let sigs = HashSet::new();
        let args = serde_json::json!({});
        let (progress, updated) =
            execution_made_progress("read", &args, "file content", None, &sigs);
        assert!(progress, "first execution must count as progress");
        assert_eq!(updated.len(), 1, "one signature inserted");
    }

    #[test]
    fn identical_execution_does_not_make_progress() {
        let mut sigs = HashSet::new();
        let args = serde_json::json!({});

        let (_, updated) = execution_made_progress("read", &args, "same output", None, &sigs);
        sigs = updated;

        let (progress, _) = execution_made_progress("read", &args, "same output", None, &sigs);
        assert!(!progress, "identical output must be stagnation");
    }

    #[test]
    fn different_output_makes_progress() {
        let mut sigs = HashSet::new();
        let args = serde_json::json!({});

        let (_, updated) = execution_made_progress("read", &args, "old output", None, &sigs);
        sigs = updated;

        let (progress, _) = execution_made_progress("read", &args, "new output", None, &sigs);
        assert!(progress, "different output is progress");
    }

    #[test]
    fn mutating_tool_with_different_args_makes_progress() {
        let mut sigs = HashSet::new();
        let args1 = serde_json::json!({"file_path": "a.rs", "old_string": "x"});
        let args2 = serde_json::json!({"file_path": "b.rs", "old_string": "y"});

        let (_, updated) =
            execution_made_progress("edit_file", &args1, "edit applied", None, &sigs);
        sigs = updated;

        // Different args on mutating tool → different signature → progress
        let (progress, _) =
            execution_made_progress("edit_file", &args2, "edit applied", None, &sigs);
        assert!(progress, "different edit target is progress");
    }

    #[test]
    fn mutating_tool_same_args_same_result_stagnates() {
        let mut sigs = HashSet::new();
        let args = serde_json::json!({"file_path": "a.rs", "old_string": "x"});

        let (_, updated) =
            execution_made_progress("edit_file", &args, "edit applied", None, &sigs);
        sigs = updated;

        let (progress, _) =
            execution_made_progress("edit_file", &args, "edit applied", None, &sigs);
        assert!(!progress, "same edit call with same result is stagnation");
    }

    #[test]
    fn non_mutating_tool_ignores_argument_differences() {
        let mut sigs = HashSet::new();
        let args1 = serde_json::json!({"query": "foo"});
        let args2 = serde_json::json!({"query": "bar"});

        let (_, updated) =
            execution_made_progress("grep", &args1, "match found", None, &sigs);
        sigs = updated;

        // read-only tool: different args but same output → stagnation
        let (progress, _) =
            execution_made_progress("grep", &args2, "match found", None, &sigs);
        assert!(!progress, "non-mutating: same output is stagnation even with different args");
    }

    #[test]
    fn metadata_ignored_keys_filtered() {
        let mut meta = HashMap::new();
        meta.insert("duration_ms".into(), serde_json::json!(100));
        meta.insert("file_path".into(), serde_json::json!("/test"));

        let normalized = normalize_progress_metadata(Some(&meta));
        let obj = normalized.as_object().unwrap();
        assert!(!obj.contains_key("duration_ms"), "duration_ms should be filtered out");
        assert!(obj.contains_key("file_path"), "file_path should be preserved");
    }

    #[test]
    fn null_metadata_produces_empty_object() {
        let normalized = normalize_progress_metadata(None);
        assert!(normalized.is_object(), "null metadata → empty object");
        assert!(normalized.as_object().unwrap().is_empty(), "empty object");
    }

    #[test]
    fn set_bounded_by_max_signatures() {
        // Fill to MAX_SIGNATURES, then one more → set clears and inserts one
        let sigs: HashSet<String> = (0..MAX_SIGNATURES)
            .map(|i| format!("sig-{i}"))
            .collect();
        assert_eq!(sigs.len(), MAX_SIGNATURES);

        let args = serde_json::json!({});
        let (progress, updated) =
            execution_made_progress("read", &args, "brand new output", None, &sigs);

        assert!(progress, "should accept new output even when full");
        assert_eq!(updated.len(), 1, "set cleared then inserted one signature");
    }

    #[test]
    fn identical_bash_produces_same_signature() {
        let mut sigs = HashSet::new();
        let args = serde_json::json!({"command": "cargo check"});

        let (_, updated) =
            execution_made_progress("bash", &args, "checking...", None, &sigs);
        sigs = updated;

        // Same command, same output
        let (progress, _) =
            execution_made_progress("bash", &args, "checking...", None, &sigs);
        assert!(!progress, "same bash command + same output is stagnation");
    }

    #[test]
    fn different_bash_commands_produce_different_signatures() {
        let mut sigs = HashSet::new();
        let args1 = serde_json::json!({"command": "cargo check"});
        let args2 = serde_json::json!({"command": "cargo build"});

        let (_, updated) =
            execution_made_progress("bash", &args1, "checking...", None, &sigs);
        sigs = updated;

        let (progress, _) =
            execution_made_progress("bash", &args2, "checking...", None, &sigs);
        assert!(progress, "different bash command is progress (mutating)");
    }
}
