use atomcode_core::acp::adapter::*;
use atomcode_core::acp::protocol::*;

#[test]
fn text_delta_maps_to_agent_message_chunk() {
    let update = map_text_delta("hello world");
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "agent_message_chunk");
    assert_eq!(json["content"]["type"], "text");
    assert_eq!(json["content"]["text"], "hello world");
}

#[test]
fn reasoning_delta_maps_to_thought_chunk() {
    let update = map_reasoning_delta("thinking...");
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "agent_thought_chunk");
    assert_eq!(json["content"]["type"], "text");
    assert_eq!(json["content"]["text"], "thinking...");
}

#[test]
fn tool_started_maps_to_tool_call() {
    let update = map_tool_started("call_1", "bash", r#"{"command":"ls"}"#);
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "tool_call");
    assert_eq!(json["toolCallId"], "call_1");
    assert_eq!(json["title"], "Run: ls");
    assert_eq!(json["kind"], "execute");
    assert_eq!(json["status"], "in_progress");
    // rawInput should be parsed JSON
    assert_eq!(json["rawInput"]["command"], "ls");
    assert_eq!(json["content"][0]["type"], "content");
    assert!(json["content"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("$ ls"));
}

#[test]
fn tool_started_with_invalid_json_uses_raw_string() {
    let update = map_tool_started("call_2", "bash", "not json");
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "tool_call");
    assert_eq!(json["rawInput"], "not json");
    assert_eq!(json["content"][0]["type"], "content");
    assert!(json["content"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("not json"));
}

#[test]
fn tool_started_mcp_tool() {
    let update = map_tool_started("call_3", "mcp__server__tool", "{}");
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["kind"], "other");
}

#[test]
fn tool_started_edit_includes_diff_content() {
    let update = map_tool_started(
        "call_4",
        "edit_file",
        r#"{"file_path":"src/lib.rs","old_string":"old","new_string":"new"}"#,
    );
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["kind"], "edit");
    assert_eq!(json["content"][0]["type"], "diff");
    assert_eq!(json["content"][0]["path"], "src/lib.rs");
    assert_eq!(json["content"][0]["oldText"], "old");
    assert_eq!(json["content"][0]["newText"], "new");
}

#[test]
fn tool_output_chunk_maps_to_update() {
    let update = map_tool_output_chunk("call_1", "partial output", None);
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "tool_call_update");
    assert_eq!(json["toolCallId"], "call_1");
    assert_eq!(json["status"], "in_progress");
    // Content should be an array with one content block
    assert_eq!(json["content"][0]["type"], "content");
    assert_eq!(json["content"][0]["content"]["text"], "partial output");
}

#[test]
fn tool_result_success_maps_to_completed() {
    let update = map_tool_result("call_1", "output text", true, None);
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "tool_call_update");
    assert_eq!(json["toolCallId"], "call_1");
    assert_eq!(json["status"], "completed");
    assert_eq!(json["content"][0]["type"], "content");
    assert_eq!(json["content"][0]["content"]["text"], "output text");
}

#[test]
fn tool_result_failure_maps_to_failed() {
    let update = map_tool_result("call_1", "error msg", false, None);
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "tool_call_update");
    assert_eq!(json["status"], "failed");
    assert_eq!(json["content"][0]["type"], "content");
    assert_eq!(json["content"][0]["content"]["text"], "error msg");
}

#[test]
fn infer_tool_kind_read_tools() {
    assert_eq!(infer_tool_kind("read_file"), ToolKind::Read);
    assert_eq!(infer_tool_kind("glob"), ToolKind::Read);
    assert_eq!(infer_tool_kind("grep"), ToolKind::Read);
    assert_eq!(infer_tool_kind("list_directory"), ToolKind::Read);
    assert_eq!(infer_tool_kind("read_tool_output"), ToolKind::Read);
    assert_eq!(infer_tool_kind("file_dependencies"), ToolKind::Read);
}

#[test]
fn infer_tool_kind_edit_tools() {
    assert_eq!(infer_tool_kind("edit_file"), ToolKind::Edit);
    assert_eq!(infer_tool_kind("create_file"), ToolKind::Edit);
    assert_eq!(infer_tool_kind("write_file"), ToolKind::Edit);
    assert_eq!(infer_tool_kind("search_replace"), ToolKind::Edit);
}

#[test]
fn infer_tool_kind_execute_tools() {
    assert_eq!(infer_tool_kind("bash"), ToolKind::Execute);
}

#[test]
fn infer_tool_kind_fetch_tools() {
    assert_eq!(infer_tool_kind("web_fetch"), ToolKind::Fetch);
    assert_eq!(infer_tool_kind("web_search"), ToolKind::Fetch);
}

#[test]
fn infer_tool_kind_mcp_tools() {
    assert_eq!(infer_tool_kind("mcp__server__tool"), ToolKind::Other);
    assert_eq!(
        infer_tool_kind("mcp__chrome-devtools__click"),
        ToolKind::Other
    );
}

#[test]
fn infer_tool_kind_unknown_falls_to_other() {
    assert_eq!(infer_tool_kind("unknown_tool"), ToolKind::Other);
}

#[test]
fn build_permission_options_has_three() {
    let opts = build_permission_options();
    assert_eq!(opts.len(), 3);
    assert_eq!(opts[0].kind, PermissionOptionKind::AllowOnce);
    assert_eq!(opts[0].option_id, "allow_once");
    assert_eq!(opts[1].kind, PermissionOptionKind::AllowAlways);
    assert_eq!(opts[1].option_id, "allow_always");
    assert_eq!(opts[2].kind, PermissionOptionKind::RejectOnce);
    assert_eq!(opts[2].option_id, "reject_once");
}

#[test]
fn parse_permission_outcome_selected() {
    let val = serde_json::json!({
        "outcome": { "outcome": "selected", "optionId": "allow_once" }
    });
    assert_eq!(
        parse_permission_outcome(&Some(val)),
        Some(PermissionOutcome::Selected {
            option_id: "allow_once".into()
        })
    );
}

#[test]
fn parse_permission_outcome_selected_always() {
    let val = serde_json::json!({
        "outcome": { "outcome": "selected", "optionId": "allow_always" }
    });
    assert_eq!(
        parse_permission_outcome(&Some(val)),
        Some(PermissionOutcome::Selected {
            option_id: "allow_always".into()
        })
    );
}

#[test]
fn parse_permission_outcome_cancelled() {
    let val = serde_json::json!({
        "outcome": { "outcome": "cancelled" }
    });
    assert_eq!(
        parse_permission_outcome(&Some(val)),
        Some(PermissionOutcome::Cancelled)
    );
}

#[test]
fn parse_permission_outcome_none() {
    assert_eq!(parse_permission_outcome(&None), None);
}

#[test]
fn parse_permission_outcome_invalid() {
    let val = serde_json::json!({ "outcome": "garbage" });
    assert_eq!(parse_permission_outcome(&Some(val)), None);
}

#[test]
fn todo_add_updates_plan_snapshot() {
    let mut entries = Vec::new();
    let mut next_id = 1;
    let update = map_todo_args_to_plan(
        r#"{"action":"add","content":"Write compatibility tests"}"#,
        &mut entries,
        &mut next_id,
    )
    .unwrap();
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "plan");
    let id = json["entries"][0]["id"].as_str().unwrap();
    // ID format: hash prefix + insertion counter, ending in `-1`.
    assert!(id.ends_with("-1"), "expected counter suffix, got {id}");
    assert!(id.starts_with('p'), "expected hash prefix, got {id}");
    assert_eq!(json["entries"][0]["content"], "Write compatibility tests");
    assert_eq!(json["entries"][0]["status"], "pending");
}

#[test]
fn todo_add_yields_stable_id_for_same_content() {
    let mut entries = Vec::new();
    let mut next_id = 1;
    map_todo_args_to_plan(
        r#"{"action":"add","content":"Task A"}"#,
        &mut entries,
        &mut next_id,
    );
    let first_id = entries[0].id.clone();

    // Reset and re-add the same content at the same counter.
    let mut entries2 = Vec::new();
    let mut next_id2 = 1;
    map_todo_args_to_plan(
        r#"{"action":"add","content":"Task A"}"#,
        &mut entries2,
        &mut next_id2,
    );
    assert_eq!(entries2[0].id, first_id, "same content + counter must yield same id");
}

#[test]
fn todo_update_changes_existing_plan_entry_status() {
    let mut entries = Vec::new();
    let mut next_id = 1;
    map_todo_args_to_plan(
        r#"{"action":"add","content":"Patch ACP"}"#,
        &mut entries,
        &mut next_id,
    );
    let update = map_todo_args_to_plan(
        r#"{"action":"update","id":1,"status":"completed"}"#,
        &mut entries,
        &mut next_id,
    )
    .unwrap();
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["entries"][0]["status"], "completed");
}

// ── locations tests ──────────────────────────────────────────────────────

#[test]
fn extract_locations_read_file() {
    use atomcode_core::acp::adapter::extract_locations;
    let input = serde_json::json!({"file_path": "src/main.rs", "offset": 10});
    let locs = extract_locations("read_file", &input).unwrap();
    assert_eq!(locs.len(), 1);
    assert_eq!(locs[0].path, "src/main.rs");
    assert_eq!(locs[0].line, Some(10));
}

#[test]
fn extract_locations_edit_file() {
    use atomcode_core::acp::adapter::extract_locations;
    let input = serde_json::json!({"file_path": "lib.rs", "old_string": "a", "new_string": "b"});
    let locs = extract_locations("edit_file", &input).unwrap();
    assert_eq!(locs[0].path, "lib.rs");
    assert_eq!(locs[0].line, None);
}

#[test]
fn extract_locations_grep() {
    use atomcode_core::acp::adapter::extract_locations;
    let input = serde_json::json!({"pattern": "TODO", "path": "src/"});
    let locs = extract_locations("grep", &input).unwrap();
    assert_eq!(locs[0].path, "src/");
}

#[test]
fn extract_locations_bash_returns_none() {
    use atomcode_core::acp::adapter::extract_locations;
    let input = serde_json::json!({"command": "ls"});
    assert!(extract_locations("bash", &input).is_none());
}

#[test]
fn extract_locations_empty_path_returns_none() {
    use atomcode_core::acp::adapter::extract_locations;
    let input = serde_json::json!({"file_path": ""});
    assert!(extract_locations("read_file", &input).is_none());
}

#[test]
fn tool_started_includes_locations_for_read_file() {
    let update = map_tool_started("c1", "read_file", r#"{"file_path":"src/lib.rs","offset":42}"#);
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["locations"][0]["path"], "src/lib.rs");
    assert_eq!(json["locations"][0]["line"], 42);
}

#[test]
fn tool_started_no_locations_for_bash() {
    let update = map_tool_started("c1", "bash", r#"{"command":"ls"}"#);
    let json = serde_json::to_value(&update).unwrap();
    assert!(json.get("locations").is_none() || json["locations"].is_null());
}

// ── terminal tests ───────────────────────────────────────────────────────

#[test]
fn tool_started_bash_includes_terminal_content() {
    let update = map_tool_started("call_99", "bash", r#"{"command":"ls -la"}"#);
    let json = serde_json::to_value(&update).unwrap();
    let content = json["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert_eq!(content[0]["type"], "content");
    assert!(content[0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("$ ls -la"));
    assert_eq!(content[1]["type"], "terminal");
    assert_eq!(content[1]["terminalId"], "term-call_99");
}

#[test]
fn tool_started_read_file_no_terminal() {
    let update = map_tool_started("c1", "read_file", r#"{"file_path":"a.rs"}"#);
    let json = serde_json::to_value(&update).unwrap();
    let content = json["content"].as_array().unwrap();
    assert_eq!(content.len(), 1);
    assert_eq!(content[0]["type"], "content");
}
