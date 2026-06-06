//! `atomcode mcp-server` subcommand: runs AtomCode as an MCP server over stdio.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use tokio::sync::Mutex;

use atomcode_core::mcp::server::stdio;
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

pub async fn run(cwd: PathBuf) -> Result<()> {
    std::env::set_current_dir(&cwd)
        .with_context(|| format!("cwd not accessible: {}", cwd.display()))?;

    let mut tool_registry = ToolRegistry::new();

    // Register the code-graph tools exposed by the MCP server.
    tool_registry.register_sync(Box::new(ListSymbolsTool));
    tool_registry.register_sync(Box::new(ReadSymbolTool));
    tool_registry.register_sync(Box::new(FindReferencesTool));
    tool_registry.register_sync(Box::new(TraceCallersTool));
    tool_registry.register_sync(Box::new(TraceCalleesTool));
    tool_registry.register_sync(Box::new(TraceChainTool));
    tool_registry.register_sync(Box::new(BlastRadiusTool));
    tool_registry.register_sync(Box::new(FileDependenciesTool));
    tool_registry.register_sync(Box::new(DiagnosticsTool));

    let tool_context = ToolContext::new(cwd);

    eprintln!("[mcp-server] AtomCode MCP server started (stdio mode)");
    stdio::run_stdio(
        Arc::new(tool_registry),
        Arc::new(Mutex::new(tool_context)),
    )
    .await;

    Ok(())
}
