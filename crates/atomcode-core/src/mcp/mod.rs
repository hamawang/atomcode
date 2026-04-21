//! MCP (Model Context Protocol) Client support.
//!
//! AtomCode acts as an MCP Host, connecting to external MCP Servers via stdio.
//! Each server's tools are wrapped as native `Tool` trait implementations and
//! registered into the existing `ToolRegistry`.

pub mod client;
pub mod tool;
pub mod transport;

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::Mutex;

use crate::config::McpServerConfig;
use crate::tool::ToolRegistry;

use client::McpClient;
use tool::McpTool;

/// Manages connections to all configured MCP servers.
pub struct McpManager {
    clients: Vec<Arc<Mutex<McpClient>>>,
}

impl McpManager {
    /// Connect to all configured MCP servers. Servers that fail to start
    /// are skipped with a warning printed to stderr.
    pub async fn start(configs: &HashMap<String, McpServerConfig>) -> Self {
        let mut clients = Vec::new();

        for (name, config) in configs {
            // Validate command is not empty
            if config.command.trim().is_empty() {
                eprintln!("[mcp] warning: server '{}' has empty command, skipping", name);
                continue;
            }

            // Warn about potentially dangerous env vars
            for key in config.env.keys() {
                if matches!(key.as_str(), "LD_PRELOAD" | "DYLD_INSERT_LIBRARIES" | "PATH") {
                    eprintln!("[mcp] warning: server '{}' sets sensitive env var '{}'", name, key);
                }
            }

            match McpClient::connect(config, name).await {
                Ok(client) => {
                    eprintln!("[mcp] connected to server: {}", name);
                    clients.push(Arc::new(Mutex::new(client)));
                }
                Err(e) => {
                    eprintln!("[mcp] warning: failed to start server '{}': {}", name, e);
                }
            }
        }

        Self { clients }
    }

    /// List tools from all connected servers and register them into the registry.
    pub async fn register_tools(&self, registry: &mut ToolRegistry) {
        for client_arc in &self.clients {
            let mut client = client_arc.lock().await;
            let server_name = client.server_name.clone();

            match client.list_tools().await {
                Ok(tools) => {
                    let count = tools.len();
                    for tool_def in tools {
                        let mcp_tool = McpTool::new(
                            &server_name,
                            &tool_def.name,
                            &tool_def.description,
                            tool_def.input_schema,
                            Arc::clone(client_arc),
                        );
                        registry.register(Box::new(mcp_tool));
                    }
                    if count > 0 {
                        eprintln!("[mcp] registered {} tools from '{}'", count, server_name);
                    }
                }
                Err(e) => {
                    eprintln!(
                        "[mcp] warning: failed to list tools from '{}': {}",
                        server_name, e
                    );
                }
            }
        }
    }

    /// Shutdown all MCP server connections.
    pub async fn shutdown(&self) {
        for client_arc in &self.clients {
            let mut client = client_arc.lock().await;
            eprintln!("[mcp] shutting down server: {}", client.server_name);
            client.shutdown().await;
        }
    }
}

/// Best-effort cleanup: kill all MCP server child processes on drop.
/// StdioTransport's own Drop also kills children, so this is defense-in-depth.
impl Drop for McpManager {
    fn drop(&mut self) {
        // Can't await in Drop, but StdioTransport::Drop calls start_kill()
        // which is synchronous. This ensures cleanup even without explicit shutdown().
    }
}
