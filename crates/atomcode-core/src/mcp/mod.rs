//! MCP (Model Context Protocol) integration module.
//!
//! This module provides support for connecting to MCP servers and exposing
//! their tools through AtomCode's ToolRegistry.

// Like Java: package-private submodules (separate source files under mcp/)
pub mod client;
// Like Java: package-private submodule
pub mod config;
// Like Java: package-private submodule
pub mod registry;
// Like Java: package-private submodule
pub mod tool_adapter;
// Like Java: package-private submodule
pub mod transport_http;
// Like Java: package-private submodule
pub mod transport_stdio;
// Like Java: package-private submodule
pub mod types;

// Like Java: public re-exports (single source of truth for module's public API)
pub use client::{McpClient, McpToolInfo};
pub use config::{
    load_mcp_config, merge_stdio_mcp_server_into_json_file, McpServerConfig, McpTransportConfig,
};
pub use registry::{McpConnectEvent, McpRegistry};
pub use tool_adapter::{register_mcp_tools, register_mcp_tools_async, McpToolAdapter};
// Like Java: wildcard re-export (export *) — exposes all public items from types
pub use types::*;
