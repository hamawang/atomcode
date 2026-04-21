//! StdioTransport — manages a child process for MCP JSON-RPC communication.

use std::collections::HashMap;
use std::process::Stdio;

use anyhow::{Context, Result};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, BufWriter};
use tokio::process::{Child, ChildStdin, ChildStdout};

/// Maximum stderr lines to forward from an MCP server during startup.
/// After this many lines, stderr is silently discarded to avoid polluting raw-mode TUI.
const MAX_STDERR_LINES: usize = 20;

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
        let server_label = command.rsplit('/').next().unwrap_or(command).to_string();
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

        // Drain stderr in background to prevent child process from blocking.
        // Only forward first N lines during startup (before TUI raw mode).
        // After that, silently discard to avoid corrupting the TUI display.
        if let Some(stderr) = child.stderr.take() {
            let label = server_label.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr);
                let mut line = String::new();
                let mut count = 0usize;
                loop {
                    line.clear();
                    match reader.read_line(&mut line).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            count += 1;
                            // Only print during startup phase (first few lines).
                            // Once TUI enters raw mode, further output would corrupt display.
                            if count <= MAX_STDERR_LINES {
                                eprint!("[mcp:{}] {}", label, line);
                            }
                            // After limit: silently drain to prevent child blocking on full pipe
                        }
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
        let _ = self.child.start_kill();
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
