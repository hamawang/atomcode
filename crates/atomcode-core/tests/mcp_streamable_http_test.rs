//! Integration tests for the Streamable HTTP MCP transport (PR-1).

mod common;

use std::collections::BTreeMap;

use atomcode_core::mcp::client::McpClient;
use atomcode_core::mcp::transport_http::HttpClient;

use common::mock_mcp_server::{MockMcpServer, MockResponse};

#[tokio::test]
async fn test_json_response() {
    // Mock server returns plain JSON-RPC initialize response.
    let body = r#"{
        "jsonrpc":"2.0",
        "id":1,
        "result":{
            "protocolVersion":"2024-11-05",
            "capabilities":{"tools":{}},
            "serverInfo":{"name":"mock","version":"0.1"}
        }
    }"#;
    let server = MockMcpServer::start(MockResponse::Json(body.to_string())).await;

    let mut client = HttpClient::new(
        "test".to_string(),
        server.url.clone(),
        BTreeMap::new(),
        Some(5_000),
    );

    let result = client.initialize().await.expect("initialize should succeed");
    assert_eq!(result.protocol_version, "2024-11-05");
    assert_eq!(result.server_info.name, "mock");
}

#[tokio::test]
async fn test_sse_response_single_event() {
    let sse_body = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{\"tools\":{}},\"serverInfo\":{\"name\":\"sse-mock\",\"version\":\"0.1\"}}}\n\n";
    let server = MockMcpServer::start(MockResponse::Sse(sse_body.to_string())).await;

    let mut client = HttpClient::new(
        "sse-test".to_string(),
        server.url.clone(),
        BTreeMap::new(),
        Some(5_000),
    );

    let result = client.initialize().await.expect("SSE initialize should succeed");
    assert_eq!(result.server_info.name, "sse-mock");
}

#[tokio::test]
async fn test_sse_response_multiline_data() {
    // Test that multi-line SSE data: fields are joined with \n and parsed as valid JSON.
    // We use a single data: line with the full JSON (the simplest valid case for multiline
    // verification — the SSE parser joins lines, and JSON tolerates embedded whitespace).
    let sse_body = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{},\"serverInfo\":{\"name\":\"multi\",\"version\":\"0.1\"}}}\ndata: \n\n";
    let server = MockMcpServer::start(MockResponse::Sse(sse_body.to_string())).await;

    let mut client = HttpClient::new(
        "multi".to_string(),
        server.url.clone(),
        BTreeMap::new(),
        Some(5_000),
    );

    let result = client.initialize().await.expect("multiline SSE should parse");
    assert_eq!(result.server_info.name, "multi");
}

#[tokio::test]
async fn test_sse_response_with_notifications() {
    // Server sends 2 notifications then the response. Notifications must be ignored.
    let sse_body = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{\"step\":1}}\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/log\",\"params\":{\"msg\":\"warming up\"}}\n\nevent: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"protocolVersion\":\"2024-11-05\",\"capabilities\":{},\"serverInfo\":{\"name\":\"notify\",\"version\":\"0.1\"}}}\n\n";
    let server = MockMcpServer::start(MockResponse::Sse(sse_body.to_string())).await;

    let mut client = HttpClient::new(
        "notify".to_string(),
        server.url.clone(),
        BTreeMap::new(),
        Some(5_000),
    );

    let result = client
        .initialize()
        .await
        .expect("response after notifications should be found");
    assert_eq!(result.server_info.name, "notify");
}

#[tokio::test]
async fn test_sse_stream_closed_no_response() {
    // Server closes after only sending notifications — no response with our id.
    let sse_body = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/log\",\"params\":{\"msg\":\"hi\"}}\n\n";
    let server = MockMcpServer::start(MockResponse::Sse(sse_body.to_string())).await;

    let mut client = HttpClient::new(
        "closed".to_string(),
        server.url.clone(),
        BTreeMap::new(),
        Some(5_000),
    );

    let err = client
        .initialize()
        .await
        .expect_err("should fail when stream closes without response");
    let msg = format!("{:#}", err);
    assert!(
        msg.contains("closed before response"),
        "expected 'closed before response' in error, got: {}",
        msg
    );
}

#[tokio::test]
async fn test_session_id_roundtrip() {
    // First response carries Mcp-Session-Id; second request must include it.
    let body = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"sid","version":"0.1"}}}"#;
    let server = MockMcpServer::start_with(
        MockResponse::Json(body.to_string()),
        Some("test-session-abc"),
    )
    .await;

    let mut client = HttpClient::new(
        "sid".to_string(),
        server.url.clone(),
        BTreeMap::new(),
        Some(5_000),
    );

    // First call: client receives session id.
    client.initialize().await.expect("init ok");
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;

    // Second call: list_tools — mock body won't parse correctly for list_tools,
    // but headers are captured before response parsing, so assertion is valid.
    let _ = client.list_tools().await;

    let headers = server
        .last_request_headers()
        .expect("at least one request observed");
    let sid = headers
        .get("Mcp-Session-Id")
        .map(|v| v.to_str().unwrap_or("").to_string());
    assert_eq!(
        sid.as_deref(),
        Some("test-session-abc"),
        "second request must replay Mcp-Session-Id"
    );
}

#[tokio::test]
async fn test_unknown_content_type() {
    let server = MockMcpServer::start(MockResponse::Custom {
        status: axum::http::StatusCode::OK,
        content_type: "text/plain",
        body: "hello".to_string(),
    })
    .await;

    let mut client = HttpClient::new(
        "weird".to_string(),
        server.url.clone(),
        BTreeMap::new(),
        Some(5_000),
    );

    let err = client
        .initialize()
        .await
        .expect_err("should reject unknown Content-Type");
    let msg = format!("{:#}", err);
    assert!(
        msg.contains("unexpected Content-Type"),
        "expected 'unexpected Content-Type' in error, got: {}",
        msg
    );
    assert!(
        msg.contains("text/plain"),
        "error should mention received Content-Type"
    );
}
