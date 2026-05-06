//! Stdio transport for the MCP server.
//!
//! Reads JSON-RPC messages line-by-line from stdin, dispatches them through
//! the [`Dispatcher`], and writes responses to stdout.  All diagnostic
//! output goes to stderr so it never corrupts the JSON-RPC stream.
//!
//! Uses `std::io` directly (wrapped in `spawn_blocking` for stdin reads)
//! instead of `tokio::io::stdin()`/`stdout()` which require the `io-std`
//! tokio feature that is not enabled in this crate.

use std::io::{BufRead, Write};
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::tool::{ToolContext, ToolRegistry};

use super::Dispatcher;

/// Run the stdio transport loop.
///
/// This function blocks until stdin is closed (EOF) or a write to stdout
/// fails.  It is designed to be spawned as a tokio task or called from
/// `main()`.
pub async fn run_stdio(
    tool_registry: Arc<ToolRegistry>,
    tool_context: Arc<Mutex<ToolContext>>,
) {
    let dispatcher = Dispatcher::new(tool_registry, tool_context);

    // Channel: blocking stdin reader → async dispatch loop.
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();

    // Spawn a blocking thread for stdin reads.
    tokio::task::spawn_blocking(move || {
        let stdin = std::io::stdin();
        let reader = stdin.lock();
        for line_result in reader.lines() {
            match line_result {
                Ok(line) => {
                    if tx.send(line).is_err() {
                        // Receiver dropped — main loop exited.
                        break;
                    }
                }
                Err(e) => {
                    eprintln!("[mcp-server] stdin read error: {}", e);
                    break;
                }
            }
        }
        eprintln!("[mcp-server] stdin closed");
    });

    eprintln!("[mcp-server] stdio transport started");

    while let Some(line) = rx.recv().await {
        // Skip empty lines.
        if line.trim().is_empty() {
            continue;
        }

        let response = dispatcher.dispatch(&line).await;

        // Notifications return None — nothing to write.
        let response = match response {
            Some(r) => r,
            None => continue,
        };

        let payload = match serde_json::to_string(&response) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("[mcp-server] failed to serialize response: {}", e);
                continue;
            }
        };

        // Write to stdout synchronously — MCP messages are small.
        let write_result = {
            let mut out = std::io::stdout().lock();
            out.write_all(payload.as_bytes())
                .and_then(|_| out.write_all(b"\n"))
                .and_then(|_| out.flush())
        };

        if let Err(e) = write_result {
            eprintln!("[mcp-server] stdout write error: {}", e);
            break;
        }
    }

    eprintln!("[mcp-server] stdio transport stopped");
}
