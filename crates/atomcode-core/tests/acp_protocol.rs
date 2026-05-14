//! ACP protocol type serde tests.

use atomcode_core::acp::protocol::*;
use serde_json::json;

#[test]
fn parse_jsonrpc_request() {
    let raw = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "clientInfo": { "name": "happy", "version": "1.0.0" } }
    });
    let msg: JsonRpcMessage = serde_json::from_value(raw).unwrap();
    match msg {
        JsonRpcMessage::Request { id, method, params, .. } => {
            assert_eq!(id, json!(1));
            assert_eq!(method, "initialize");
            assert!(params.is_some());
        }
        other => panic!("expected Request, got {:?}", other),
    }
}

#[test]
fn parse_jsonrpc_notification() {
    let raw = json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": { "sessionUpdate": "agent_message_chunk", "text": "hello" }
    });
    let msg: JsonRpcMessage = serde_json::from_value(raw).unwrap();
    match msg {
        JsonRpcMessage::Notification { method, params, .. } => {
            assert_eq!(method, "session/update");
            assert!(params.is_some());
        }
        other => panic!("expected Notification, got {:?}", other),
    }
}

#[test]
fn parse_jsonrpc_response() {
    let raw = json!({
        "jsonrpc": "2.0",
        "id": 42,
        "result": { "sessionId": "abc-123" }
    });
    let msg: JsonRpcMessage = serde_json::from_value(raw).unwrap();
    match msg {
        JsonRpcMessage::Response { id, result, error, .. } => {
            assert_eq!(id, json!(42));
            assert!(result.is_some());
            assert!(error.is_none());
        }
        other => panic!("expected Response, got {:?}", other),
    }
}

#[test]
fn serialize_session_update_text() {
    let update = SessionUpdate::AgentMessageChunk {
        content: vec![ContentBlock::Text { text: "hello world".into() }],
    };
    let v = serde_json::to_value(&update).unwrap();
    assert_eq!(v["sessionUpdate"], "agent_message_chunk");
    assert_eq!(v["content"][0]["type"], "text");
    assert_eq!(v["content"][0]["text"], "hello world");
}

#[test]
fn serialize_session_update_tool_call() {
    let update = SessionUpdate::ToolCall {
        tool_call_id: "tc-1".into(),
        tool_name: "read_file".into(),
        tool_kind: ToolKind::Native,
        status: ToolStatus::Running,
        input: json!({"path": "/tmp/test.rs"}),
        output: None,
        error: None,
    };
    let v = serde_json::to_value(&update).unwrap();
    assert_eq!(v["sessionUpdate"], "tool_call");
    assert_eq!(v["toolCallId"], "tc-1");
    assert_eq!(v["toolName"], "read_file");
    assert_eq!(v["toolKind"], "native");
    assert_eq!(v["status"], "running");
    assert_eq!(v["input"]["path"], "/tmp/test.rs");
    // skip_serializing_if: output and error should be absent
    assert!(v.get("output").is_none());
    assert!(v.get("error").is_none());
}

#[test]
fn serialize_permission_request() {
    let params = RequestPermissionParams {
        tool_call_info: ToolCallInfo {
            tool_call_id: "tc-2".into(),
            tool_name: "bash".into(),
            tool_input: json!({"command": "ls"}),
            description: Some("List files".into()),
        },
        options: vec![
            PermissionOption {
                kind: PermissionOptionKind::Allow,
                label: "Allow once".into(),
                description: None,
            },
            PermissionOption {
                kind: PermissionOptionKind::Deny,
                label: "Deny".into(),
                description: Some("Block this tool".into()),
            },
        ],
    };
    let v = serde_json::to_value(&params).unwrap();
    assert_eq!(v["toolCallInfo"]["toolCallId"], "tc-2");
    assert_eq!(v["toolCallInfo"]["toolName"], "bash");
    assert_eq!(v["toolCallInfo"]["description"], "List files");
    assert_eq!(v["options"][0]["kind"], "allow");
    assert_eq!(v["options"][0]["label"], "Allow once");
    assert!(v["options"][0].get("description").is_none());
    assert_eq!(v["options"][1]["kind"], "deny");
    assert_eq!(v["options"][1]["description"], "Block this tool");
}

#[test]
fn roundtrip_all_tool_kinds() {
    let kinds = vec![
        ToolKind::Native,
        ToolKind::Mcp,
        ToolKind::Skill,
        ToolKind::Computer,
    ];
    for kind in kinds {
        let serialized = serde_json::to_string(&kind).unwrap();
        let deserialized: ToolKind = serde_json::from_str(&serialized).unwrap();
        assert_eq!(kind, deserialized);
    }
}
