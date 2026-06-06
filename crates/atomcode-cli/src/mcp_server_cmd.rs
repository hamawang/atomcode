//! `atomcode mcp-server` subcommand: runs AtomCode as an MCP server.
//!
//! Two transports share the same [`Dispatcher`]:
//! - `stdio` (default): newline-delimited JSON-RPC over stdin/stdout.
//! - `http`: Streamable HTTP on `host:port` (see [`crate::mcp_server_http`]).

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use tokio::sync::Mutex;

use atomcode_core::mcp::server::{stdio, Dispatcher};
use atomcode_core::tool::{ToolContext, ToolRegistry};

use atomcode_core::tool::blast_radius::BlastRadiusTool;
use atomcode_core::tool::diagnostics::DiagnosticsTool;
use atomcode_core::tool::file_deps::FileDependenciesTool;
use atomcode_core::tool::find_references::FindReferencesTool;
use atomcode_core::tool::list_symbols::ListSymbolsTool;
use atomcode_core::tool::read_symbol::ReadSymbolTool;
use atomcode_core::tool::trace_callees::TraceCalleesTool;
use atomcode_core::tool::trace_callers::TraceCallersTool;
use atomcode_core::tool::trace_chain::TraceChainTool;

/// Build the read-only code-graph tool registry exposed by the MCP server.
/// Must stay in sync with `mcp::server::handlers::ALLOWED_TOOLS` (9 tools).
fn build_registry() -> ToolRegistry {
    let mut r = ToolRegistry::new();
    r.register_sync(Box::new(ListSymbolsTool));
    r.register_sync(Box::new(ReadSymbolTool));
    r.register_sync(Box::new(FindReferencesTool));
    r.register_sync(Box::new(TraceCallersTool));
    r.register_sync(Box::new(TraceCalleesTool));
    r.register_sync(Box::new(TraceChainTool));
    r.register_sync(Box::new(BlastRadiusTool));
    r.register_sync(Box::new(FileDependenciesTool));
    r.register_sync(Box::new(DiagnosticsTool));
    r
}

/// Whether `host` resolves to a loopback address (no auth required).
fn is_loopback(host: &str) -> bool {
    if host == "localhost" {
        return true;
    }
    host.parse::<std::net::IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

pub async fn run(
    cwd: PathBuf,
    transport: String,
    host: String,
    port: u16,
    token: Option<String>,
) -> Result<()> {
    std::env::set_current_dir(&cwd)
        .with_context(|| format!("cwd not accessible: {}", cwd.display()))?;

    let registry = Arc::new(build_registry());
    let context = Arc::new(Mutex::new(ToolContext::new(cwd)));

    match transport.as_str() {
        "stdio" => {
            eprintln!("[mcp-server] AtomCode MCP server started (stdio mode)");
            stdio::run_stdio(registry, context).await;
            Ok(())
        }
        "http" => {
            if !is_loopback(&host) && token.is_none() {
                bail!(
                    "--token is required when binding a non-loopback host ({host}); \
                     refusing to expose the MCP server over HTTP without auth"
                );
            }
            let dispatcher = Arc::new(Dispatcher::new(registry, context));
            crate::mcp_server_http::serve(dispatcher, host, port, token).await
        }
        other => bail!("unknown --transport '{other}'; expected 'stdio' or 'http'"),
    }
}

#[cfg(test)]
mod tests {
    use super::is_loopback;

    #[test]
    fn loopback_detection() {
        assert!(is_loopback("127.0.0.1"));
        assert!(is_loopback("localhost"));
        assert!(is_loopback("::1"));
        assert!(!is_loopback("0.0.0.0"));
        assert!(!is_loopback("192.168.1.5"));
    }
}
