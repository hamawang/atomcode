//! End-to-end integration test for the MCP server HTTP transport.
//!
//! Spawns the real `atomcode mcp-server --transport http` binary on a real TCP
//! port and drives it with a blocking reqwest client through the full
//! initialize → tools/list → tools/call handshake. Complements the unit tests
//! in `mcp_server_http.rs` (which drive the router via `tower::oneshot`).

use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Grab an OS-assigned free port, then release it for the child to bind.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Kills the spawned server when the test ends (success or panic).
struct ServerGuard(Child);
impl Drop for ServerGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_ready(client: &reqwest::blocking::Client, base: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let ok = client
            .get(format!("{base}/healthz"))
            .timeout(Duration::from_millis(500))
            .send()
            .map(|r| r.status().is_success())
            .unwrap_or(false);
        if ok {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "mcp http server never became ready on {base}"
        );
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn post_mcp(
    client: &reqwest::blocking::Client,
    base: &str,
    body: &str,
) -> (reqwest::StatusCode, Option<String>, serde_json::Value) {
    let resp = client
        .post(format!("{base}/mcp"))
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .expect("post /mcp");
    let status = resp.status();
    let session = resp
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(String::from);
    let json = resp
        .json::<serde_json::Value>()
        .unwrap_or(serde_json::Value::Null);
    (status, session, json)
}

#[test]
fn http_e2e_initialize_list_call() {
    let tmp = tempfile::tempdir().unwrap();
    let file_path = tmp.path().join("lib.rs");
    std::fs::write(&file_path, "pub fn hello() {}\npub struct Foo;\n").unwrap();

    let port = free_port();
    let child = Command::new(env!("CARGO_BIN_EXE_atomcode"))
        .args([
            "mcp-server",
            "--transport",
            "http",
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            "--cwd",
            tmp.path().to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn mcp-server http");
    let _guard = ServerGuard(child);

    let base = format!("http://127.0.0.1:{port}");
    let client = reqwest::blocking::Client::new();
    wait_ready(&client, &base);

    // initialize → 200 + Mcp-Session-Id + protocol/serverInfo
    let (st, session, json) = post_mcp(
        &client,
        &base,
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#,
    );
    assert_eq!(st, 200, "initialize status, body={json:?}");
    assert!(session.is_some(), "expected Mcp-Session-Id header");
    assert_eq!(json["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(json["result"]["serverInfo"]["name"], "atomcode");

    // tools/list → exactly 9 whitelisted tools
    let (st, _, json) = post_mcp(
        &client,
        &base,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
    );
    assert_eq!(st, 200);
    let tools = json["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 9, "expected 9 tools, got {}", tools.len());

    // tools/call list_symbols on the real rust file
    let call = serde_json::json!({
        "jsonrpc": "2.0", "id": 3, "method": "tools/call",
        "params": { "name": "list_symbols", "arguments": { "file_path": file_path.to_str().unwrap() } }
    })
    .to_string();
    let (st, _, json) = post_mcp(&client, &base, &call);
    assert_eq!(st, 200);
    let text = json["result"]["content"][0]["text"].as_str().unwrap_or("");
    assert!(
        text.contains("hello") || text.contains("Foo"),
        "list_symbols should find hello/Foo, got: {text}"
    );
}

#[test]
fn http_e2e_non_loopback_requires_token() {
    // Binding a non-loopback host without --token must refuse to start.
    let port = free_port();
    let out = Command::new(env!("CARGO_BIN_EXE_atomcode"))
        .args([
            "mcp-server",
            "--transport",
            "http",
            "--host",
            "0.0.0.0",
            "--port",
            &port.to_string(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .expect("run mcp-server");
    assert!(
        !out.status.success(),
        "non-loopback host without token must fail to start"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("token is required"),
        "stderr should explain the token requirement, got: {stderr}"
    );
}
