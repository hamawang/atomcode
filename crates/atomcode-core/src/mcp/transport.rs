//! MCP transports — stdio (child process) and HTTP (Streamable HTTP).

use std::collections::{HashMap, VecDeque};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, BufWriter};
use tokio::process::{Child, ChildStdin, ChildStdout};


pub struct StdioTransport {
    child: Child,
    writer: BufWriter<ChildStdin>,
    reader: BufReader<ChildStdout>,
}

impl StdioTransport {
    /// Spawn a subprocess and capture its stdin/stdout for JSON-RPC.
    /// stderr is piped and forwarded with prefix to prevent uncontrolled output.
    pub fn spawn(
        command: &str,
        args: &[String],
        env: &HashMap<String, String>,
    ) -> Result<Self> {
        let mut cmd = tokio::process::Command::new(command);
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        for (k, v) in env {
            cmd.env(k, v);
        }

        let mut child = cmd
            .spawn()
            .with_context(|| format!("Failed to spawn MCP server: {}", command))?;

        let stdin = child.stdin.take().context("Failed to capture stdin")?;
        let stdout = child.stdout.take().context("Failed to capture stdout")?;

        // Silently drain stderr to prevent child process from blocking on full pipe.
        // No output to terminal — MCP stderr corrupts TUI raw mode display.
        if let Some(stderr) = child.stderr.take() {
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr);
                let mut buf = [0u8; 4096];
                loop {
                    match tokio::io::AsyncReadExt::read(&mut reader, &mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {} // discard
                    }
                }
            });
        }

        Ok(Self {
            child,
            writer: BufWriter::new(stdin),
            reader: BufReader::new(stdout),
        })
    }

    /// Send a JSON-RPC message (write JSON + newline to stdin).
    pub async fn send(&mut self, value: &serde_json::Value) -> Result<()> {
        let line = serde_json::to_string(value)?;
        self.writer.write_all(line.as_bytes()).await?;
        self.writer.write_all(b"\n").await?;
        self.writer.flush().await?;
        Ok(())
    }

    /// Receive a JSON-RPC message (read one line from stdout, parse as JSON).
    /// Skips empty lines and non-JSON lines (some servers emit log messages).
    /// Gives up after 1000 skipped lines to prevent infinite loops.
    pub async fn receive(&mut self) -> Result<serde_json::Value> {
        let mut skip_count = 0u32;
        loop {
            let mut line = String::new();
            let bytes_read = self.reader.read_line(&mut line).await?;
            if bytes_read == 0 {
                anyhow::bail!("MCP server closed stdout (EOF)");
            }
            let trimmed = line.trim();
            if trimmed.is_empty() || !trimmed.starts_with('{') {
                skip_count += 1;
                if skip_count > 1000 {
                    anyhow::bail!("Too many non-JSON lines from MCP server");
                }
                continue;
            }
            return serde_json::from_str(trimmed)
                .with_context(|| format!("Invalid JSON from MCP server: {}", trimmed));
        }
    }

    /// Receive with a timeout.
    pub async fn receive_timeout(
        &mut self,
        duration: std::time::Duration,
    ) -> Result<serde_json::Value> {
        tokio::time::timeout(duration, self.receive())
            .await
            .context("MCP server response timeout")?
    }

    /// Kill the child process.
    pub async fn shutdown(&mut self) {
        let _ = self.child.kill().await;
    }
}

/// Best-effort cleanup: kill the child process when transport is dropped.
impl Drop for StdioTransport {
    fn drop(&mut self) {
        // start_kill is non-blocking (sends SIGKILL on unix). Can't await
        // in Drop, but the OS reaps the child when our process exits.
        // Ignoring the error is safe — the only failure case is "already exited".
        let _ = self.child.start_kill();
    }
}

// ---------------------------------------------------------------------------
// HttpTransport — Streamable HTTP (POST JSON-RPC, receive JSON or SSE)
// ---------------------------------------------------------------------------

pub struct HttpTransport {
    client: reqwest::Client,
    url: String,
    session_id: Option<String>,
    pending: VecDeque<serde_json::Value>,
}

impl HttpTransport {
    pub fn new(url: &str) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .expect("failed to build HTTP client");
        Self {
            client,
            url: url.to_string(),
            session_id: None,
            pending: VecDeque::new(),
        }
    }

    pub async fn send(&mut self, value: &serde_json::Value) -> Result<()> {
        let is_notification = value.get("id").is_none();

        let mut builder = self.client.post(&self.url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream");

        if let Some(ref sid) = self.session_id {
            builder = builder.header("Mcp-Session-Id", sid);
        }

        let resp = builder.json(value).send().await
            .context("HTTP MCP transport: request failed")?;

        if let Some(sid) = resp.headers().get("mcp-session-id") {
            if let Ok(s) = sid.to_str() {
                self.session_id = Some(s.to_string());
            }
        }

        if is_notification {
            return Ok(());
        }

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("HTTP MCP transport: {} {}", status, body);
        }

        let content_type = resp.headers().get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();

        if content_type.contains("text/event-stream") {
            let text = resp.text().await?;
            for line in text.lines() {
                if let Some(data) = line.strip_prefix("data: ") {
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(data) {
                        self.pending.push_back(json);
                    }
                }
            }
        } else {
            let json: serde_json::Value = resp.json().await?;
            self.pending.push_back(json);
        }

        Ok(())
    }

    pub async fn receive(&mut self) -> Result<serde_json::Value> {
        self.pending.pop_front()
            .ok_or_else(|| anyhow::anyhow!("no pending HTTP response"))
    }

    pub async fn receive_timeout(&mut self, _duration: Duration) -> Result<serde_json::Value> {
        self.receive().await
    }

    pub async fn shutdown(&mut self) {
        // HTTP transport has no child process to kill.
    }
}

// ---------------------------------------------------------------------------
// Transport enum — unified interface for McpClient
// ---------------------------------------------------------------------------

pub enum Transport {
    Stdio(StdioTransport),
    Http(HttpTransport),
}

impl Transport {
    pub async fn send(&mut self, value: &serde_json::Value) -> Result<()> {
        match self {
            Transport::Stdio(t) => t.send(value).await,
            Transport::Http(t) => t.send(value).await,
        }
    }

    pub async fn receive_timeout(&mut self, duration: Duration) -> Result<serde_json::Value> {
        match self {
            Transport::Stdio(t) => t.receive_timeout(duration).await,
            Transport::Http(t) => t.receive_timeout(duration).await,
        }
    }

    pub async fn shutdown(&mut self) {
        match self {
            Transport::Stdio(t) => t.shutdown().await,
            Transport::Http(t) => t.shutdown().await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_spawn_nonexistent_command() {
        let result = StdioTransport::spawn(
            "nonexistent_command_xyz_12345",
            &[],
            &HashMap::new(),
        );
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_spawn_echo_and_read() {
        let mut transport = StdioTransport::spawn(
            "echo",
            &[r#"{"jsonrpc":"2.0","id":1,"result":{}}"#.to_string()],
            &HashMap::new(),
        )
        .unwrap();

        let msg = transport.receive_timeout(std::time::Duration::from_secs(2)).await;
        assert!(msg.is_ok(), "Should read JSON from echo: {:?}", msg);
        let val = msg.unwrap();
        assert_eq!(val["jsonrpc"], "2.0");
    }
}
