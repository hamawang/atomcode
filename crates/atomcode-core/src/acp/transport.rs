//! NDJSON (newline-delimited JSON) transport over stdio.
//!
//! Each JSON-RPC message is serialized as a single line. stdout carries only
//! protocol frames — all logging must go to stderr.
//!
//! The reader/writer are dynamically dispatched so tests can substitute an
//! in-memory duplex stream for stdin/stdout.

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use super::protocol::{AcpError, JsonRpcMessage};

pub struct NdjsonTransport {
    reader: Box<dyn AsyncBufRead + Send + Unpin>,
    writer: Box<dyn AsyncWrite + Send + Unpin>,
    line_buf: String,
}

impl NdjsonTransport {
    /// Construct over real stdin/stdout. The production entry point.
    pub fn new(stdin: tokio::io::Stdin, stdout: tokio::io::Stdout) -> Self {
        Self {
            reader: Box::new(BufReader::new(stdin)),
            writer: Box::new(stdout),
            line_buf: String::with_capacity(4096),
        }
    }

    /// Construct over arbitrary `AsyncRead` + `AsyncWrite`. Used by tests
    /// to drive the server through an in-memory `tokio::io::duplex` pair.
    pub fn from_io<R, W>(reader: R, writer: W) -> Self
    where
        R: AsyncRead + Send + Unpin + 'static,
        W: AsyncWrite + Send + Unpin + 'static,
    {
        Self {
            reader: Box::new(BufReader::new(reader)),
            writer: Box::new(writer),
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
