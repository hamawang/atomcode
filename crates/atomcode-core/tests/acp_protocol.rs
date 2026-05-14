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
        JsonRpcMessage::Request {
            id, method, params, ..
        } => {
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
        JsonRpcMessage::Response {
            id, result, error, ..
        } => {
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
        content: ContentBlock::Text {
            text: "hello world".into(),
        },
        message_id: None,
    };
    let v = serde_json::to_value(&update).unwrap();
    assert_eq!(v["sessionUpdate"], "agent_message_chunk");
    assert_eq!(v["content"]["type"], "text");
    assert_eq!(v["content"]["text"], "hello world");
    // message_id is None → should be absent
    assert!(v.get("messageId").is_none());
}

#[test]
fn serialize_session_update_tool_call() {
    let update = SessionUpdate::ToolCall {
        tool_call_id: "tc-1".into(),
        title: "read_file".into(),
        kind: Some(ToolKind::Read),
        status: Some(ToolCallStatus::InProgress),
        content: None,
        locations: None,
        raw_input: Some(json!({"path": "/tmp/test.rs"})),
        raw_output: None,
    };
    let v = serde_json::to_value(&update).unwrap();
    assert_eq!(v["sessionUpdate"], "tool_call");
    assert_eq!(v["toolCallId"], "tc-1");
    assert_eq!(v["title"], "read_file");
    assert_eq!(v["kind"], "read");
    assert_eq!(v["status"], "in_progress");
    assert_eq!(v["rawInput"]["path"], "/tmp/test.rs");
    // Optional None fields should be absent
    assert!(v.get("content").is_none());
    assert!(v.get("locations").is_none());
    assert!(v.get("rawOutput").is_none());
}

#[test]
fn serialize_config_option_update_sends_full_options_snapshot() {
    let update = SessionUpdate::ConfigOptionUpdate {
        config_options: vec![ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            option_type: "select".into(),
            category: Some("model".into()),
            options: Some(vec![ConfigSelectOption {
                value: "openai/gpt-4o".into(),
                name: "gpt-4o".into(),
                description: None,
            }]),
            current_value: "openai/gpt-4o".into(),
        }],
    };
    let v = serde_json::to_value(&update).unwrap();
    assert_eq!(v["sessionUpdate"], "config_option_update");
    assert!(v["configOptions"].is_array());
    assert_eq!(v["configOptions"][0]["id"], "model");
    assert_eq!(v["configOptions"][0]["currentValue"], "openai/gpt-4o");
    assert!(v.get("configId").is_none());
    assert!(v.get("currentValue").is_none());
}

#[test]
fn serialize_permission_request() {
    let params = RequestPermissionParams {
        session_id: "sess-1".into(),
        tool_call: PermissionToolCall {
            tool_call_id: "tc-2".into(),
            title: Some("bash: List files".into()),
            kind: Some(ToolKind::Execute),
            status: Some(ToolCallStatus::Pending),
            content: None,
            locations: None,
            raw_input: Some(json!({"command": "ls"})),
            raw_output: None,
        },
        options: vec![
            PermissionOption {
                option_id: "allow_once".into(),
                name: "Allow once".into(),
                kind: PermissionOptionKind::AllowOnce,
            },
            PermissionOption {
                option_id: "reject_once".into(),
                name: "Reject".into(),
                kind: PermissionOptionKind::RejectOnce,
            },
        ],
    };
    let v = serde_json::to_value(&params).unwrap();
    assert_eq!(v["sessionId"], "sess-1");
    assert_eq!(v["toolCall"]["toolCallId"], "tc-2");
    assert_eq!(v["toolCall"]["title"], "bash: List files");
    assert_eq!(v["toolCall"]["kind"], "execute");
    assert_eq!(v["toolCall"]["status"], "pending");
    assert_eq!(v["options"][0]["optionId"], "allow_once");
    assert_eq!(v["options"][0]["name"], "Allow once");
    assert_eq!(v["options"][0]["kind"], "allow_once");
    assert_eq!(v["options"][1]["optionId"], "reject_once");
    assert_eq!(v["options"][1]["kind"], "reject_once");
}

#[test]
fn roundtrip_all_tool_kinds() {
    let kinds = vec![
        ToolKind::Read,
        ToolKind::Edit,
        ToolKind::Delete,
        ToolKind::Move,
        ToolKind::Search,
        ToolKind::Execute,
        ToolKind::Think,
        ToolKind::Fetch,
        ToolKind::Other,
    ];
    for kind in kinds {
        let serialized = serde_json::to_string(&kind).unwrap();
        let deserialized: ToolKind = serde_json::from_str(&serialized).unwrap();
        assert_eq!(kind, deserialized);
    }
}

#[test]
fn roundtrip_all_tool_call_statuses() {
    let statuses = vec![
        ToolCallStatus::Pending,
        ToolCallStatus::InProgress,
        ToolCallStatus::Completed,
        ToolCallStatus::Failed,
    ];
    for status in statuses {
        let serialized = serde_json::to_string(&status).unwrap();
        let deserialized: ToolCallStatus = serde_json::from_str(&serialized).unwrap();
        assert_eq!(status, deserialized);
    }
}

#[test]
fn serialize_permission_outcome_selected() {
    let outcome = PermissionOutcome::Selected {
        option_id: "allow_once".into(),
    };
    let v = serde_json::to_value(&outcome).unwrap();
    assert_eq!(v["outcome"], "selected");
    assert_eq!(v["optionId"], "allow_once");
}

#[test]
fn serialize_permission_outcome_cancelled() {
    let outcome = PermissionOutcome::Cancelled;
    let v = serde_json::to_value(&outcome).unwrap();
    assert_eq!(v["outcome"], "cancelled");
    assert!(v.get("optionId").is_none());
}

#[test]
fn deserialize_permission_outcome_selected() {
    let raw = json!({"outcome": "selected", "optionId": "allow_always"});
    let outcome: PermissionOutcome = serde_json::from_value(raw).unwrap();
    assert_eq!(
        outcome,
        PermissionOutcome::Selected {
            option_id: "allow_always".into()
        }
    );
}

#[test]
fn deserialize_permission_outcome_cancelled() {
    let raw = json!({"outcome": "cancelled"});
    let outcome: PermissionOutcome = serde_json::from_value(raw).unwrap();
    assert_eq!(outcome, PermissionOutcome::Cancelled);
}

#[test]
fn serialize_tool_call_content_variants() {
    // Content variant
    let content = ToolCallContent::Content {
        content: ContentBlock::Text {
            text: "hello".into(),
        },
    };
    let v = serde_json::to_value(&content).unwrap();
    assert_eq!(v["type"], "content");
    assert_eq!(v["content"]["type"], "text");
    assert_eq!(v["content"]["text"], "hello");

    // Terminal variant
    let terminal = ToolCallContent::Terminal {
        terminal_id: "term-1".into(),
    };
    let v = serde_json::to_value(&terminal).unwrap();
    assert_eq!(v["type"], "terminal");
    assert_eq!(v["terminalId"], "term-1");
}

#[test]
fn serialize_tool_call_location() {
    let loc = ToolCallLocation {
        path: "/src/main.rs".into(),
        line: Some(42),
    };
    let v = serde_json::to_value(&loc).unwrap();
    assert_eq!(v["path"], "/src/main.rs");
    assert_eq!(v["line"], 42);

    // Without line
    let loc_no_line = ToolCallLocation {
        path: "/src/lib.rs".into(),
        line: None,
    };
    let v = serde_json::to_value(&loc_no_line).unwrap();
    assert_eq!(v["path"], "/src/lib.rs");
    assert!(v.get("line").is_none());
}
