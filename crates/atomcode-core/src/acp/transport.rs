//! NDJSON (newline-delimited JSON) transport over stdio.
//!
//! Each JSON-RPC message is serialized as a single line. stdout carries only
//! protocol frames — all logging must go to stderr.

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Stdin, Stdout};

use super::protocol::{AcpError, JsonRpcMessage};

pub struct NdjsonTransport {
    reader: BufReader<Stdin>,
    writer: Stdout,
    line_buf: String,
}

impl NdjsonTransport {
    pub fn new(stdin: Stdin, stdout: Stdout) -> Self {
        Self {
            reader: BufReader::new(stdin),
            writer: stdout,
            line_buf: String::with_capacity(4096),
        }
    }

    /// Read the next JSON-RPC message from stdin.
    ///
    /// Returns `Ok(None)` on EOF. Blank lines are silently skipped.
    pub async fn read_message(&mut self) -> Result<Option<JsonRpcMessage>, AcpError> {
        loop {
            self.line_buf.clear();
            let n = self.reader.read_line(&mut self.line_buf).await?;
            if n == 0 {
                return Ok(None); // EOF
            }
            let trimmed = self.line_buf.trim();
            if trimmed.is_empty() {
                continue; // skip blank lines
            }
            let msg = serde_json::from_str(trimmed)?;
            return Ok(Some(msg));
        }
    }

    /// Serialize a JSON-RPC message and write it as a single NDJSON line to stdout.
    pub async fn write_message(&mut self, msg: &JsonRpcMessage) -> Result<(), AcpError> {
        let mut bytes = serde_json::to_vec(msg)?;
        bytes.push(b'\n');
        self.writer.write_all(&bytes).await?;
        self.writer.flush().await?;
        Ok(())
    }
}
