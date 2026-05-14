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
    assert_eq!(json["toolName"], "bash");
    assert_eq!(json["toolKind"], "native");
    assert_eq!(json["status"], "running");
    // input should be parsed JSON
    assert_eq!(json["input"]["command"], "ls");
}

#[test]
fn tool_started_with_invalid_json_uses_raw_string() {
    let update = map_tool_started("call_2", "bash", "not json");
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "tool_call");
    assert_eq!(json["input"], "not json");
}

#[test]
fn tool_started_mcp_tool() {
    let update = map_tool_started("call_3", "mcp__server__tool", "{}");
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["toolKind"], "mcp");
}

#[test]
fn tool_output_chunk_maps_to_update() {
    let update = map_tool_output_chunk("call_1", "partial output");
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "tool_call_update");
    assert_eq!(json["toolCallId"], "call_1");
    assert_eq!(json["status"], "running");
    assert_eq!(json["output"], "partial output");
}

#[test]
fn tool_result_success_maps_to_completed() {
    let update = map_tool_result("call_1", "output text", true);
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "tool_call_update");
    assert_eq!(json["toolCallId"], "call_1");
    assert_eq!(json["status"], "completed");
    assert_eq!(json["output"], "output text");
    assert!(json["error"].is_null());
}

#[test]
fn tool_result_failure_maps_to_failed() {
    let update = map_tool_result("call_1", "error msg", false);
    let json = serde_json::to_value(&update).unwrap();
    assert_eq!(json["sessionUpdate"], "tool_call_update");
    assert_eq!(json["status"], "failed");
    assert_eq!(json["error"], "error msg");
    assert!(json["output"].is_null());
}

#[test]
fn infer_tool_kind_native_tools() {
    // All built-in tools should be Native
    assert_eq!(infer_tool_kind("read_file"), ToolKind::Native);
    assert_eq!(infer_tool_kind("edit_file"), ToolKind::Native);
    assert_eq!(infer_tool_kind("bash"), ToolKind::Native);
    assert_eq!(infer_tool_kind("glob"), ToolKind::Native);
    assert_eq!(infer_tool_kind("grep"), ToolKind::Native);
    assert_eq!(infer_tool_kind("create_file"), ToolKind::Native);
    assert_eq!(infer_tool_kind("write_file"), ToolKind::Native);
    assert_eq!(infer_tool_kind("search_replace"), ToolKind::Native);
    assert_eq!(infer_tool_kind("list_directory"), ToolKind::Native);
    assert_eq!(infer_tool_kind("web_fetch"), ToolKind::Native);
    assert_eq!(infer_tool_kind("web_search"), ToolKind::Native);
    assert_eq!(infer_tool_kind("read_tool_output"), ToolKind::Native);
    assert_eq!(infer_tool_kind("file_dependencies"), ToolKind::Native);
}

#[test]
fn infer_tool_kind_mcp_tools() {
    assert_eq!(infer_tool_kind("mcp__server__tool"), ToolKind::Mcp);
    assert_eq!(infer_tool_kind("mcp__chrome-devtools__click"), ToolKind::Mcp);
}

#[test]
fn infer_tool_kind_skill_tools() {
    // skill__ prefix
    assert_eq!(infer_tool_kind("skill__my_skill"), ToolKind::Skill);
}

#[test]
fn infer_tool_kind_unknown_falls_to_native() {
    // Unknown tools default to Native (built-in is the safe default)
    assert_eq!(infer_tool_kind("unknown_tool"), ToolKind::Native);
}

#[test]
fn build_permission_options_has_three() {
    let opts = build_permission_options();
    assert_eq!(opts.len(), 3);
    assert_eq!(opts[0].kind, PermissionOptionKind::Allow);
    assert_eq!(opts[1].kind, PermissionOptionKind::AllowAlways);
    assert_eq!(opts[2].kind, PermissionOptionKind::Deny);
}

#[test]
fn parse_permission_outcome_allow() {
    let val = serde_json::json!({ "outcome": "allowed" });
    assert_eq!(
        parse_permission_outcome(&Some(val)),
        Some(PermissionOutcome::Allowed)
    );
}

#[test]
fn parse_permission_outcome_deny() {
    let val = serde_json::json!({ "outcome": "denied" });
    assert_eq!(
        parse_permission_outcome(&Some(val)),
        Some(PermissionOutcome::Denied)
    );
}

#[test]
fn parse_permission_outcome_always() {
    let val = serde_json::json!({ "outcome": "allowed_always" });
    assert_eq!(
        parse_permission_outcome(&Some(val)),
        Some(PermissionOutcome::AllowedAlways)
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
