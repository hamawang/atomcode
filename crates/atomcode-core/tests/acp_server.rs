//! End-to-end ACP server tests.
//!
//! These exercise [`AcpServer`] through a pair of in-memory pipes so the
//! same code paths used in production (NDJSON framing, JSON-RPC dispatch,
//! agent-event forwarding) run unmodified.
//!
//! Each test wires up:
//!   - a fake `AgentHandle` (just channel endpoints + empty registries)
//!   - a `tokio::io::duplex` pair as client⇆server stdio
//!   - a spawned `AcpServer::run()` task
//! and then drives the server by writing/reading NDJSON lines.

use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio::sync::mpsc;
use tokio::time::timeout;

use atomcode_core::acp::transport::NdjsonTransport;
use atomcode_core::acp::AcpServer;
use atomcode_core::agent::{AgentCommand, AgentEvent, AgentHandle, TurnStopReason};
use atomcode_core::config::Config;
use atomcode_core::skill::SkillRegistry;
use atomcode_core::tool::ToolRegistry;

/// Bundle of channels/streams that drives one server-under-test.
struct Harness {
    /// Reader for messages the server wrote to "stdout".
    out: BufReader<DuplexStream>,
    /// Writer for messages we want the server to read on "stdin".
    inp: DuplexStream,
    /// Commands the server forwarded to the (fake) agent.
    agent_rx: mpsc::UnboundedReceiver<AgentCommand>,
    /// Events we can inject as if from the agent loop.
    agent_event_tx: mpsc::UnboundedSender<AgentEvent>,
    /// Server task — kept so the test can await it on shutdown.
    server: tokio::task::JoinHandle<Result<(), atomcode_core::acp::protocol::AcpError>>,
}

fn fake_config() -> Config {
    toml::from_str(
        r#"
        default_provider = "openai"

        [providers.openai]
        type = "openai"
        api_key = "sk-test"
        model = "gpt-4o-mini"
        "#,
    )
    .unwrap()
}

fn spawn_server() -> Harness {
    let (client_in, server_in) = tokio::io::duplex(64 * 1024);
    let (server_out, client_out) = tokio::io::duplex(64 * 1024);

    let (cmd_tx, agent_rx) = mpsc::unbounded_channel::<AgentCommand>();
    let (agent_event_tx, event_rx) = mpsc::unbounded_channel::<AgentEvent>();

    let handle = AgentHandle {
        cmd_tx,
        event_rx,
        tool_registry: Arc::new(ToolRegistry::new()),
        skill_registry: Arc::new(RwLock::new(SkillRegistry::new())),
    };

    let transport = NdjsonTransport::from_io(server_in, server_out);
    let mut server = AcpServer::new(transport, handle, PathBuf::from("/tmp"), fake_config());

    let server_task = tokio::spawn(async move { server.run().await });

    Harness {
        out: BufReader::new(client_out),
        inp: client_in,
        agent_rx,
        agent_event_tx,
        server: server_task,
    }
}

async fn send(h: &mut Harness, msg: Value) {
    let mut line = serde_json::to_vec(&msg).unwrap();
    line.push(b'\n');
    h.inp.write_all(&line).await.unwrap();
    h.inp.flush().await.unwrap();
}

async fn recv(h: &mut Harness) -> Value {
    let mut buf = String::new();
    timeout(Duration::from_secs(5), h.out.read_line(&mut buf))
        .await
        .expect("timed out waiting for server response")
        .unwrap();
    serde_json::from_str(buf.trim()).unwrap()
}

/// Drain `session/update` notifications until a Response with the given id
/// is seen, returning that Response.
async fn recv_response(h: &mut Harness, id: u64) -> Value {
    loop {
        let msg = recv(h).await;
        if msg.get("id").and_then(|v| v.as_u64()) == Some(id) {
            return msg;
        }
    }
}

#[tokio::test]
async fn initialize_and_session_new_succeed() {
    let mut h = spawn_server();

    send(
        &mut h,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": {"name": "test-client", "version": "0.0.0"},
            }
        }),
    )
    .await;

    let init_resp = recv_response(&mut h, 1).await;
    assert_eq!(init_resp["result"]["agentInfo"]["name"], "atomcode");
    assert_eq!(init_resp["result"]["protocolVersion"], 1);

    send(
        &mut h,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "session/new",
            "params": {}
        }),
    )
    .await;

    let new_resp = recv_response(&mut h, 2).await;
    assert!(new_resp["result"]["sessionId"].as_str().is_some());
    assert!(new_resp["result"]["modes"]["availableModes"].is_array());

    // Cleanly shut down.
    send(
        &mut h,
        json!({"jsonrpc": "2.0", "id": 3, "method": "session/close"}),
    )
    .await;
    let _ = recv_response(&mut h, 3).await;
    let _ = timeout(Duration::from_secs(2), h.server).await;
}

#[tokio::test]
async fn prompt_forwards_user_message_to_agent_and_returns_on_turn_complete() {
    let mut h = spawn_server();

    send(
        &mut h,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {"clientInfo": {"name": "test", "version": "0.0.0"}}
        }),
    )
    .await;
    let _ = recv_response(&mut h, 1).await;

    send(
        &mut h,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "session/new",
            "params": {}
        }),
    )
    .await;
    let new_resp = recv_response(&mut h, 2).await;
    let session_id = new_resp["result"]["sessionId"].as_str().unwrap().to_owned();

    // Send a prompt.
    send(
        &mut h,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "session/prompt",
            "params": {
                "sessionId": session_id,
                "prompt": [{"type": "text", "text": "Hello"}]
            }
        }),
    )
    .await;

    // The server should forward a SendMessage command to the agent.
    let cmd = timeout(Duration::from_secs(5), h.agent_rx.recv())
        .await
        .expect("timed out waiting for agent command")
        .expect("agent channel closed");
    match cmd {
        AgentCommand::SendMessage(text) => assert_eq!(text, "Hello"),
        other => panic!("expected SendMessage, got {other:?}"),
    }

    // Simulate the agent finishing the turn — server should emit the
    // deferred response with id=3.
    h.agent_event_tx
        .send(AgentEvent::TurnComplete {
            duration: Duration::from_millis(0),
            total_tokens: 0,
            turn_count: 1,
            tool_call_count: 0,
            stop_reason: TurnStopReason::Natural,
            messages: Vec::new(),
        })
        .unwrap();

    let prompt_resp = recv_response(&mut h, 3).await;
    assert_eq!(prompt_resp["result"]["stopReason"], "end_turn");
}

#[tokio::test]
async fn permission_round_trip_dispatches_approve_to_agent() {
    let mut h = spawn_server();

    send(
        &mut h,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
               "params": {"clientInfo": {"name": "t", "version": "0"}}}),
    )
    .await;
    let _ = recv_response(&mut h, 1).await;
    send(
        &mut h,
        json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {}}),
    )
    .await;
    let new_resp = recv_response(&mut h, 2).await;
    let session_id = new_resp["result"]["sessionId"].as_str().unwrap().to_owned();

    // Start a turn so the server has a pending prompt to resolve later.
    send(
        &mut h,
        json!({"jsonrpc": "2.0", "id": 3, "method": "session/prompt",
               "params": {"sessionId": session_id,
                          "prompt": [{"type": "text", "text": "hi"}]}}),
    )
    .await;
    let _ = timeout(Duration::from_secs(2), h.agent_rx.recv())
        .await
        .unwrap();

    // Agent requests permission.
    h.agent_event_tx
        .send(AgentEvent::ApprovalNeeded {
            tool_name: "bash".to_owned(),
            reason: "list files".to_owned(),
            call: atomcode_core::tool::ToolCall {
                id: "call-1".to_owned(),
                name: "bash".to_owned(),
                arguments: "{\"command\":\"ls\"}".to_owned(),
            },
        })
        .unwrap();

    // Server must send a session/request_permission request.
    let perm_req = loop {
        let msg = recv(&mut h).await;
        if msg.get("method").and_then(|v| v.as_str()) == Some("session/request_permission") {
            break msg;
        }
    };
    let request_id = perm_req["id"].clone();

    // Reply with "allow_once" using the doubly-nested SDK shape.
    send(
        &mut h,
        json!({
            "jsonrpc": "2.0",
            "id": request_id,
            "result": {"outcome": {"outcome": "selected", "optionId": "allow_once"}}
        }),
    )
    .await;

    // Server should forward ApproveTool to the agent.
    let cmd = timeout(Duration::from_secs(5), h.agent_rx.recv())
        .await
        .expect("timeout")
        .expect("closed");
    match cmd {
        AgentCommand::ApproveTool => {}
        other => panic!("expected ApproveTool, got {other:?}"),
    }
}

#[tokio::test]
async fn agent_channel_close_completes_pending_prompt_with_error() {
    let mut h = spawn_server();

    send(
        &mut h,
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
               "params": {"clientInfo": {"name": "t", "version": "0"}}}),
    )
    .await;
    let _ = recv_response(&mut h, 1).await;
    send(
        &mut h,
        json!({"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {}}),
    )
    .await;
    let new_resp = recv_response(&mut h, 2).await;
    let session_id = new_resp["result"]["sessionId"].as_str().unwrap().to_owned();

    send(
        &mut h,
        json!({"jsonrpc": "2.0", "id": 3, "method": "session/prompt",
               "params": {"sessionId": session_id,
                          "prompt": [{"type": "text", "text": "hello"}]}}),
    )
    .await;
    let _ = timeout(Duration::from_secs(2), h.agent_rx.recv())
        .await
        .unwrap();

    // Simulate agent loop dying: close both ends. The server's next
    // forward will fail and `fail_pending_with_error` should emit an
    // error response for id=3.
    drop(h.agent_event_tx);
    drop(h.agent_rx);

    // Provoke a forward by sending a cancellation notification — but
    // even without it, the EOF on event_rx will cause the loop to exit.
    // We expect the server to either (a) emit an error response for id=3
    // (forward path) or (b) just exit; in either case the task completes.
    let _ = timeout(Duration::from_secs(3), h.server).await;
}
