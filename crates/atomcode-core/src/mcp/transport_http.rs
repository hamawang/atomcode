//! HTTP transport for MCP servers.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use tokio::sync::Mutex;
use tokio::time::timeout;

use super::client::McpClient;
use super::types::{CallToolResult, InitializeResult, ListToolsResult, ServerStatus};

/// Default timeout for HTTP operations (30 seconds).
const DEFAULT_TIMEOUT_MS: u64 = 30_000;

/// Streamable HTTP / SSE-style MCP endpoints (e.g. Playwright) reject requests unless
/// `Accept` advertises both JSON and event-stream; see MCP HTTP transport guidance.
const MCP_HTTP_ACCEPT: &str = "application/json, text/event-stream";

/// HTTP-based MCP client.
pub struct HttpClient {
    server_name: String,
    url: String,
    headers: BTreeMap<String, String>,
    timeout_ms: u64,
    status: Arc<Mutex<ServerStatus>>,
    next_id: AtomicU64,
    client: reqwest::Client,
    /// Server-assigned `Mcp-Session-Id`, captured from the first response that
    /// carries it and replayed in subsequent requests. None until first reply.
    session_id: Arc<Mutex<Option<String>>>,
}

impl HttpClient {
    /// Create a new HTTP client.
    pub fn new(
        server_name: String,
        url: String,
        headers: BTreeMap<String, String>,
        timeout_ms: Option<u64>,
    ) -> Self {
        let timeout = Duration::from_millis(timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS));

        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        Self {
            server_name,
            url,
            headers,
            timeout_ms: timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS),
            status: Arc::new(Mutex::new(ServerStatus::Disconnected)),
            next_id: AtomicU64::new(1),
            client,
            session_id: Arc::new(Mutex::new(None)),
        }
    }

    /// Send a request and wait for response.
    async fn send_request(
        &self,
        method: &str,
        params: Option<serde_json::Value>,
    ) -> Result<serde_json::Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);

        // IMPORTANT: omit `params` when it's None.
        //
        // Some MCP servers (notably JS SDK-based) can hang when they receive `"params": null`
        // for methods where params should be absent (e.g. tools/list).
        let mut request = serde_json::Map::new();
        request.insert("jsonrpc".to_string(), serde_json::Value::String("2.0".to_string()));
        request.insert("id".to_string(), serde_json::Value::Number(id.into()));
        request.insert("method".to_string(), serde_json::Value::String(method.to_string()));
        if let Some(p) = params {
            request.insert("params".to_string(), p);
        }
        let request = serde_json::Value::Object(request);

        let mut req = self.client.post(&self.url).json(&request);

        let user_has_accept = self
            .headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("accept"));
        if !user_has_accept {
            req = req.header("Accept", MCP_HTTP_ACCEPT);
        }

        // Replay session id if server assigned one earlier.
        if let Some(sid) = self.session_id.lock().await.clone() {
            req = req.header("Mcp-Session-Id", sid);
        }

        for (key, value) in &self.headers {
            req = req.header(key, value);
        }

        let timeout_duration = Duration::from_millis(self.timeout_ms);
        let response = timeout(timeout_duration, req.send())
            .await
            .with_context(|| {
                format!(
                    "HTTP request to MCP server {} timed out after {}ms",
                    self.server_name, self.timeout_ms
                )
            })?
            .with_context(|| format!("HTTP request to MCP server {} failed", self.server_name))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            bail!(
                "MCP server {} returned HTTP {}: {}",
                self.server_name,
                status,
                body
            );
        }

        // Capture and persist Mcp-Session-Id (server may assign on any response).
        if let Some(sid) = response
            .headers()
            .get("Mcp-Session-Id")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
        {
            *self.session_id.lock().await = Some(sid);
        }

        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_lowercase();

        if content_type.starts_with("application/json") {
            // Legacy JSON path — unchanged behavior.
            let parsed: super::types::JsonRpcResponse = response
                .json()
                .await
                .context("Failed to parse MCP HTTP JSON response")?;

            if let Some(error) = parsed.error {
                bail!(
                    "MCP error {} (code {}): {}",
                    error.message,
                    error.code,
                    ""
                );
            }

            parsed
                .result
                .ok_or_else(|| anyhow::anyhow!("MCP response missing result"))
        } else if content_type.starts_with("text/event-stream") {
            // SSE response path: read events until we see the response with our id.
            use futures::StreamExt;
            let mut events = Box::pin(super::sse_parser::parse_sse_stream(
                response.bytes_stream(),
            ));

            while let Some(event) = events.next().await {
                let event = event.context("Failed reading SSE stream")?;
                if event.event != "message" && !event.event.is_empty() {
                    continue;
                }
                let msg: super::types::JsonRpcMessage = match serde_json::from_str(&event.data) {
                    Ok(m) => m,
                    Err(e) => {
                        eprintln!(
                            "[mcp] {} ignoring malformed SSE event: {}",
                            self.server_name, e
                        );
                        continue;
                    }
                };
                match msg {
                    super::types::JsonRpcMessage::Response(parsed) => {
                        if parsed.id != id {
                            continue;
                        }
                        if let Some(err) = parsed.error {
                            bail!(
                                "MCP error {} (code {}): {}",
                                err.message,
                                err.code,
                                ""
                            );
                        }
                        return parsed
                            .result
                            .ok_or_else(|| anyhow::anyhow!("MCP response missing result"));
                    }
                    super::types::JsonRpcMessage::Notification(_) => {
                        continue;
                    }
                }
            }

            bail!(
                "MCP SSE stream from {} closed before response for id={}",
                self.server_name,
                id
            )
        } else {
            bail!(
                "MCP server {} returned unexpected Content-Type: {}",
                self.server_name,
                if content_type.is_empty() { "(missing)" } else { &content_type }
            )
        }
    }
}

#[async_trait]
impl McpClient for HttpClient {
    async fn initialize(&mut self) -> Result<InitializeResult> {
        let mut status = self.status.lock().await;
        *status = ServerStatus::Connecting;
        drop(status);

        let params = serde_json::json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {
                "tools": {}
            },
            "clientInfo": {
                "name": "atomcode",
                "version": env!("CARGO_PKG_VERSION")
            }
        });

        let result = self.send_request("initialize", Some(params)).await?;

        let init_result: InitializeResult = serde_json::from_value(result)
            .context("Failed to parse initialize result")?;

        let mut status = self.status.lock().await;
        *status = ServerStatus::Connected;

        Ok(init_result)
    }

    async fn list_tools(&self) -> Result<ListToolsResult> {
        let result = self.send_request("tools/list", None).await?;
        serde_json::from_value(result).context("Failed to parse tools/list result")
    }

    async fn call_tool(&self, tool_name: &str, arguments: serde_json::Value) -> Result<CallToolResult> {
        let params = serde_json::json!({
            "name": tool_name,
            "arguments": arguments
        });

        let result = self.send_request("tools/call", Some(params)).await?;
        serde_json::from_value(result).context("Failed to parse tools/call result")
    }

    fn server_name(&self) -> &str {
        &self.server_name
    }

    fn status(&self) -> ServerStatus {
        self.status
            .try_lock()
            .map(|s| s.clone())
            .unwrap_or(ServerStatus::Disconnected)
    }
}
