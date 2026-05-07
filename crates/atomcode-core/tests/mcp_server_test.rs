//! Integration tests for the MCP server (stdio transport).

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn atomcode_bin() -> PathBuf {
    // Build the atomcode binary first
    let output = Command::new("cargo")
        .args(["build", "-p", "atomcode", "--quiet"])
        .output()
        .expect("cargo build failed to run");
    assert!(
        output.status.success(),
        "cargo build failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    path.pop(); // atomcode-core -> crates
    path.pop(); // crates -> root
    path.push("target/debug/atomcode");
    assert!(path.exists(), "atomcode binary not found at {:?}", path);
    path
}

struct McpServerProcess {
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    child: Child,
}

impl McpServerProcess {
    fn spawn(cwd: &str) -> Self {
        let bin = atomcode_bin();
        let mut child = Command::new(bin)
            .args(["mcp-server", "--cwd", cwd])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn mcp-server failed");
        let stdin = child.stdin.take().expect("take stdin");
        let stdout = BufReader::new(child.stdout.take().expect("take stdout"));
        Self {
            stdin,
            stdout,
            child,
        }
    }

    fn request(&mut self, method: &str, params: Option<serde_json::Value>) -> serde_json::Value {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        let mut req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
        });
        if let Some(p) = params {
            req["params"] = p;
        }
        let line = serde_json::to_string(&req).unwrap();
        writeln!(self.stdin, "{}", line).expect("write stdin");
        self.stdin.flush().expect("flush stdin");

        let mut response_line = String::new();
        self.stdout
            .read_line(&mut response_line)
            .expect("read response line");
        serde_json::from_str(&response_line).unwrap_or_else(|e| {
            panic!("invalid JSON response: {} (line: {:?})", e, response_line)
        })
    }

    fn send_raw(&mut self, raw: &str) -> serde_json::Value {
        writeln!(self.stdin, "{}", raw).expect("write stdin");
        self.stdin.flush().expect("flush stdin");
        let mut line = String::new();
        self.stdout.read_line(&mut line).expect("read line");
        serde_json::from_str(&line)
            .unwrap_or_else(|e| panic!("invalid JSON response: {} (line: {:?})", e, line))
    }

    fn shutdown(mut self) -> std::process::ExitStatus {
        drop(self.stdin); // Close stdin → server exits
        self.child.wait().expect("wait for child")
    }
}

fn init_params() -> serde_json::Value {
    serde_json::json!({
        "protocolVersion": "2024-11-05",
        "capabilities": {},
        "clientInfo": { "name": "test", "version": "0.1" }
    })
}

#[test]
fn test_initialize_handshake() {
    let tmp = tempfile::tempdir().unwrap();
    let mut server = McpServerProcess::spawn(tmp.path().to_str().unwrap());

    let resp = server.request("initialize", Some(init_params()));

    assert_eq!(resp["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(resp["result"]["serverInfo"]["name"], "atomcode");
    assert!(resp["result"]["capabilities"]["tools"].is_object());

    let status = server.shutdown();
    assert!(status.success());
}

#[test]
fn test_tools_list_returns_allowed_tools() {
    let tmp = tempfile::tempdir().unwrap();
    let mut server = McpServerProcess::spawn(tmp.path().to_str().unwrap());

    server.request("initialize", Some(init_params()));
    let resp = server.request("tools/list", None);
    let tools = resp["result"]["tools"]
        .as_array()
        .expect("tools should be array");

    let names: Vec<&str> = tools
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();

    // Must contain registered code-graph tools
    for expected in &[
        "list_symbols",
        "read_symbol",
        "find_references",
        "trace_callers",
        "trace_callees",
        "trace_chain",
        "blast_radius",
        "file_dependencies",
    ] {
        assert!(names.contains(expected), "missing tool: {}", expected);
    }

    // Must NOT contain disallowed tools
    for disallowed in &["bash", "read_file", "write_file", "edit_file", "grep"] {
        assert!(
            !names.contains(disallowed),
            "should not expose: {}",
            disallowed
        );
    }

    server.shutdown();
}

#[test]
fn test_unknown_method_returns_error() {
    let tmp = tempfile::tempdir().unwrap();
    let mut server = McpServerProcess::spawn(tmp.path().to_str().unwrap());

    let resp = server.request("bogus/method", None);
    assert!(resp["error"].is_object(), "should return error: {:?}", resp);
    assert_eq!(resp["error"]["code"], -32601);

    server.shutdown();
}

#[test]
fn test_malformed_json_returns_parse_error_and_server_survives() {
    let tmp = tempfile::tempdir().unwrap();
    let mut server = McpServerProcess::spawn(tmp.path().to_str().unwrap());

    // Send malformed JSON
    let resp1 = server.send_raw("{not valid json");
    assert_eq!(resp1["error"]["code"], -32700);

    // Server should still be alive — send a valid request
    let resp2 = server.request("ping", None);
    // ping returns an empty result object
    assert!(resp2["result"].is_object() || resp2["error"].is_null());

    server.shutdown();
}

#[test]
fn test_tools_call_unknown_tool_returns_error() {
    let tmp = tempfile::tempdir().unwrap();
    let mut server = McpServerProcess::spawn(tmp.path().to_str().unwrap());
    server.request("initialize", Some(init_params()));

    let resp = server.request(
        "tools/call",
        Some(serde_json::json!({
            "name": "bash",
            "arguments": { "command": "echo hello" }
        })),
    );

    // Disallowed tool should result in error (either JSON-RPC error or isError content)
    let is_error =
        resp["error"].is_object() || resp["result"]["isError"] == serde_json::Value::Bool(true);
    assert!(
        is_error,
        "calling disallowed tool 'bash' should fail: {:?}",
        resp
    );

    server.shutdown();
}

#[test]
fn test_tools_call_missing_params_returns_error() {
    let tmp = tempfile::tempdir().unwrap();
    let mut server = McpServerProcess::spawn(tmp.path().to_str().unwrap());
    server.request("initialize", Some(init_params()));

    let resp = server.request("tools/call", None);
    assert!(
        resp["error"].is_object(),
        "missing params should error: {:?}",
        resp
    );
    assert_eq!(resp["error"]["code"], -32602);

    server.shutdown();
}

#[test]
fn test_tools_call_list_symbols_on_rust_file() {
    let tmp = tempfile::tempdir().unwrap();
    let file_path = tmp.path().join("lib.rs");
    std::fs::write(&file_path, "pub fn hello() {}\npub struct Foo;\n").unwrap();

    let mut server = McpServerProcess::spawn(tmp.path().to_str().unwrap());
    server.request("initialize", Some(init_params()));

    let resp = server.request(
        "tools/call",
        Some(serde_json::json!({
            "name": "list_symbols",
            "arguments": { "file_path": file_path.to_str().unwrap() }
        })),
    );

    if let Some(err) = resp.get("error").filter(|e| e.is_object()) {
        panic!("list_symbols failed: {:?}", err);
    }
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string();
    assert!(
        text.contains("hello") || text.contains("Foo"),
        "list_symbols should find hello or Foo, got: {}",
        text
    );

    server.shutdown();
}

#[test]
fn test_server_exits_on_stdin_close() {
    let tmp = tempfile::tempdir().unwrap();
    let server = McpServerProcess::spawn(tmp.path().to_str().unwrap());
    let status = server.shutdown();
    assert!(status.success(), "server should exit cleanly on stdin close");
}
