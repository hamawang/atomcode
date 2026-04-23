//! Permission pattern matching and persistence.
//!
//! Patterns:
//!   "read_file"       — matches all read_file calls
//!   "bash(npm)"       — matches bash calls where command starts with "npm"
//!   "bash(cargo test)"— matches bash calls starting with "cargo test"
//!   "git"             — matches all git tool calls
//!   "mcp__*"          — prefix wildcard, matches all MCP tools

use crate::tool::ToolCall;

/// Result of checking permissions from settings.
#[derive(Debug, PartialEq)]
pub enum SettingsPermission {
    Allow,
    Deny,
    /// No matching rule found — fall through to next check.
    NoMatch,
}

/// Check if a tool call matches a permission pattern.
fn matches_pattern(pattern: &str, call: &ToolCall) -> bool {
    // Pattern with argument prefix: "tool(prefix)"
    if let Some(paren_pos) = pattern.find('(') {
        if pattern.ends_with(')') {
            let tool_name = &pattern[..paren_pos];
            let prefix = &pattern[paren_pos + 1..pattern.len() - 1];

            if call.name != tool_name {
                return false;
            }

            // Extract the command/input from arguments
            return match extract_command_from_args(&call.arguments) {
                Some(cmd) => cmd.starts_with(prefix),
                None => false,
            };
        }
    }

    // Wildcard suffix: "mcp__*"
    if pattern.ends_with('*') {
        let prefix = &pattern[..pattern.len() - 1];
        return call.name.starts_with(prefix);
    }

    // Exact tool name match
    call.name == pattern
}

/// Extract the primary command string from tool arguments JSON.
/// Returns None when JSON is invalid or no extractable field exists,
/// preventing false matches on empty strings.
fn extract_command_from_args(args_json: &str) -> Option<String> {
    let args: serde_json::Value = serde_json::from_str(args_json).ok()?;

    // Try "command" field first (bash tool)
    if let Some(cmd) = args.get("command").and_then(|v| v.as_str()) {
        return Some(cmd.to_string());
    }

    // Try "subcommand" field (git tool)
    if let Some(sub) = args.get("subcommand").and_then(|v| v.as_str()) {
        return Some(sub.to_string());
    }

    // Fallback: first string field
    if let Some(obj) = args.as_object() {
        for (_key, val) in obj {
            if let Some(s) = val.as_str() {
                return Some(s.to_string());
            }
        }
    }

    None
}

/// Evaluate a tool call against settings permission lists.
/// Order: deny > allow > NoMatch.
pub fn check_settings_permission(
    allow: &[String],
    deny: &[String],
    call: &ToolCall,
) -> SettingsPermission {
    // Deny takes priority
    for pattern in deny {
        if matches_pattern(pattern, call) {
            return SettingsPermission::Deny;
        }
    }

    // Then allow
    for pattern in allow {
        if matches_pattern(pattern, call) {
            return SettingsPermission::Allow;
        }
    }

    SettingsPermission::NoMatch
}

/// Add a permission pattern to the allow list.
/// Updates both the in-memory settings (if provided) and the global settings file.
pub fn persist_allow(pattern: &str, live: Option<&std::sync::Arc<super::Settings>>) {
    // Update global file
    let path = super::Settings::global_path();
    let mut file_settings = super::Settings::load(&path);
    if !file_settings.permissions.allow.contains(&pattern.to_string()) {
        file_settings.permissions.allow.push(pattern.to_string());
        if let Err(e) = file_settings.save(&path) {
            eprintln!("[settings] warning: failed to save permission: {}", e);
        }
    }
    // Note: Arc<Settings> is immutable; the caller should reload settings
    // or the new permission takes effect on next session.
    // For immediate effect within current session, use PermissionStore::grant_session().
    let _ = live; // Acknowledged: full live-reload requires Arc<RwLock<Settings>>
}

/// Add a permission pattern to the deny list.
/// Updates the global settings file.
pub fn persist_deny(pattern: &str) {
    let path = super::Settings::global_path();
    let mut file_settings = super::Settings::load(&path);
    if !file_settings.permissions.deny.contains(&pattern.to_string()) {
        file_settings.permissions.deny.push(pattern.to_string());
        if let Err(e) = file_settings.save(&path) {
            eprintln!("[settings] warning: failed to save permission: {}", e);
        }
    }
}

/// Build a permission pattern from a tool call.
/// For bash: returns "bash(first_word)" to allow similar commands.
/// For others: returns the tool name.
pub fn pattern_from_call(call: &ToolCall) -> String {
    if call.name == "bash" {
        let cmd = extract_command_from_args(&call.arguments).unwrap_or_default();
        let first_word = cmd.split_whitespace().next().unwrap_or("");
        if first_word.is_empty() {
            "bash".to_string()
        } else {
            format!("bash({})", first_word)
        }
    } else {
        call.name.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_call(name: &str, args: &str) -> ToolCall {
        ToolCall {
            id: "test".into(),
            name: name.into(),
            arguments: args.into(),
        }
    }

    #[test]
    fn test_exact_tool_match() {
        let call = make_call("read_file", r#"{"file_path": "foo.rs"}"#);
        assert!(matches_pattern("read_file", &call));
        assert!(!matches_pattern("write_file", &call));
    }

    #[test]
    fn test_bash_prefix_match() {
        let call = make_call("bash", r#"{"command": "npm test --coverage"}"#);
        assert!(matches_pattern("bash(npm)", &call));
        assert!(matches_pattern("bash(npm test)", &call));
        assert!(!matches_pattern("bash(cargo)", &call));
    }

    #[test]
    fn test_wildcard_match() {
        let call = make_call("mcp__github__create_issue", r#"{}"#);
        assert!(matches_pattern("mcp__*", &call));
        assert!(matches_pattern("mcp__github__*", &call));
        assert!(!matches_pattern("mcp__slack__*", &call));
    }

    #[test]
    fn test_git_subcommand_match() {
        let call = make_call("git", r#"{"subcommand": "push", "args": []}"#);
        assert!(matches_pattern("git", &call));
        assert!(matches_pattern("git(push)", &call));
        assert!(!matches_pattern("git(pull)", &call));
    }

    #[test]
    fn test_deny_takes_priority() {
        let call = make_call("bash", r#"{"command": "rm -rf /"}"#);
        let allow = vec!["bash".to_string()];
        let deny = vec!["bash(rm)".to_string()];
        assert_eq!(
            check_settings_permission(&allow, &deny, &call),
            SettingsPermission::Deny
        );
    }

    #[test]
    fn test_allow_when_no_deny() {
        let call = make_call("bash", r#"{"command": "npm test"}"#);
        let allow = vec!["bash(npm)".to_string()];
        let deny = vec![];
        assert_eq!(
            check_settings_permission(&allow, &deny, &call),
            SettingsPermission::Allow
        );
    }

    #[test]
    fn test_no_match() {
        let call = make_call("bash", r#"{"command": "python main.py"}"#);
        let allow = vec!["bash(npm)".to_string()];
        let deny = vec![];
        assert_eq!(
            check_settings_permission(&allow, &deny, &call),
            SettingsPermission::NoMatch
        );
    }

    #[test]
    fn test_pattern_from_call_bash() {
        let call = make_call("bash", r#"{"command": "cargo build --release"}"#);
        assert_eq!(pattern_from_call(&call), "bash(cargo)");
    }

    #[test]
    fn test_pattern_from_call_other_tool() {
        let call = make_call("edit_file", r#"{"file_path": "foo.rs"}"#);
        assert_eq!(pattern_from_call(&call), "edit_file");
    }

    #[test]
    fn test_malformed_args_no_panic() {
        let call = make_call("bash", "not json");
        assert!(!matches_pattern("bash(npm)", &call));
    }
}
