//! MCP (Model Context Protocol) Client support.
//!
//! AtomCode acts as an MCP Host, connecting to external MCP Servers via stdio.
//! Each server's tools are wrapped as native `Tool` trait implementations and
//! registered into the existing `ToolRegistry`.

pub mod client;
pub mod tool;
pub mod transport;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use tokio::sync::Mutex;

/// Global MCP status snapshot, set once after startup.
static MCP_STATUSES: OnceLock<Vec<McpServerStatus>> = OnceLock::new();

/// Get the MCP server statuses from anywhere (set during startup).
pub fn get_statuses() -> &'static [McpServerStatus] {
    MCP_STATUSES.get().map(|v| v.as_slice()).unwrap_or(&[])
}

use crate::config::McpServerConfig;
use crate::tool::ToolRegistry;

use client::McpClient;
use tool::McpTool;

/// Status of a single MCP server connection.
#[derive(Debug, Clone)]
pub struct McpServerStatus {
    pub name: String,
    pub connected: bool,
    pub tool_count: usize,
    pub error: Option<String>,
}

/// Manages connections to all configured MCP servers.
pub struct McpManager {
    clients: Vec<Arc<Mutex<McpClient>>>,
    statuses: Vec<McpServerStatus>,
}

impl McpManager {
    /// Connect to all configured MCP servers. Servers that fail to start
    /// are skipped with a warning printed to stderr.
    pub async fn start(configs: &HashMap<String, McpServerConfig>) -> Self {
        let mut clients = Vec::new();
        let mut statuses = Vec::new();

        for (name, config) in configs {
            if config.command.trim().is_empty() {
                eprintln!("[mcp] warning: server '{}' has empty command, skipping", name);
                statuses.push(McpServerStatus {
                    name: name.clone(),
                    connected: false,
                    tool_count: 0,
                    error: Some("empty command".to_string()),
                });
                continue;
            }

            // Warn on sensitive env vars but don't block — MCP servers are user-configured
            // and some legitimately need PATH overrides (e.g. nvm/pyenv shims). Blocking
            // would break valid setups. The warning alerts users to review their config.
            // StdioTransport::spawn uses Command::new() (not shell), limiting injection risk.
            for key in config.env.keys() {
                if matches!(key.as_str(), "LD_PRELOAD" | "DYLD_INSERT_LIBRARIES" | "PATH") {
                    eprintln!("[mcp] warning: server '{}' sets sensitive env var '{}'", name, key);
                }
            }

            match McpClient::connect(config, name).await {
                Ok(client) => {
                    eprintln!("[mcp] connected to server: {}", name);
                    clients.push(Arc::new(Mutex::new(client)));
                    statuses.push(McpServerStatus {
                        name: name.clone(),
                        connected: true,
                        tool_count: 0, // updated after register_tools
                        error: None,
                    });
                }
                Err(e) => {
                    eprintln!("[mcp] warning: failed to start server '{}': {}", name, e);
                    statuses.push(McpServerStatus {
                        name: name.clone(),
                        connected: false,
                        tool_count: 0,
                        error: Some(format!("{}", e)),
                    });
                }
            }
        }

        Self { clients, statuses }
    }

    /// List tools from all connected servers and register them into the registry.
    pub async fn register_tools(&mut self, registry: &mut ToolRegistry) {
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
                    // Update status with tool count
                    if let Some(s) = self.statuses.iter_mut().find(|s| s.name == server_name) {
                        s.tool_count = count;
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

    /// Get the status of all configured MCP servers.
    pub fn statuses(&self) -> &[McpServerStatus] {
        &self.statuses
    }

    /// Publish statuses to the global snapshot so /mcp can read them.
    pub fn publish_statuses(&self) {
        let _ = MCP_STATUSES.set(self.statuses.clone());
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

// Note: McpManager does NOT impl Drop — cleanup is handled by
// StdioTransport::Drop which calls start_kill() on each child process.
