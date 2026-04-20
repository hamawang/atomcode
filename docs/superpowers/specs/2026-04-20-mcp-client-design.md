# MCP Client Support for AtomCode

Date: 2026-04-20

## Overview

Add MCP (Model Context Protocol) Client support to AtomCode. AtomCode acts as an MCP Host, connecting to external MCP Servers via stdio transport. MCP server tools are wrapped as native `Tool` trait implementations and registered into the existing `ToolRegistry`, requiring zero changes to TurnRunner or AgentLoop.

## Scope

- **In scope:** MCP Client, stdio transport, tools only
- **Out of scope:** MCP Server mode, SSE/HTTP transport, Resources, Prompts, Sampling

## Module Structure

```
atomcode-core/src/mcp/
  mod.rs          # McpManager: manages all MCP server connections
  client.rs       # McpClient: JSON-RPC communication with a single server
  transport.rs    # StdioTransport: subprocess spawn + stdin/stdout I/O
  tool.rs         # McpTool: wraps a remote MCP tool as Tool trait
```

## Configuration

In `~/.atomcode/config.toml`:

```toml
[mcp_servers.github]
command = "npx"
args = ["-y", "@modelcontextprotocol/server-github"]
env = { GITHUB_TOKEN = "ghp_xxx" }

[mcp_servers.sqlite]
command = "uvx"
args = ["mcp-server-sqlite", "--db-path", "/tmp/test.db"]
```

Each server entry has three fields:
- `command` (required): executable to spawn
- `args` (optional): command-line arguments
- `env` (optional): environment variables passed to the subprocess

Config struct addition in `config/mod.rs`:

```rust
#[derive(Debug, Clone, Deserialize, Default)]
pub struct McpServerConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}
```

Add to `Config`:
```rust
#[serde(default)]
pub mcp_servers: HashMap<String, McpServerConfig>,
```

## JSON-RPC Protocol

MCP uses JSON-RPC 2.0 over NDJSON (newline-delimited JSON) on stdin/stdout.

### Messages implemented (Client-side only):

| Method | Direction | Purpose |
|--------|-----------|---------|
| `initialize` | Client → Server | Handshake, exchange capabilities |
| `notifications/initialized` | Client → Server | Notify server init complete |
| `tools/list` | Client → Server | Get available tools |
| `tools/call` | Client → Server | Execute a tool |

### Initialize handshake:

Request:
```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "method": "initialize",
  "params": {
    "protocolVersion": "2024-11-05",
    "capabilities": {},
    "clientInfo": { "name": "atomcode", "version": "4.18.1" }
  }
}
```

Response parsed for `capabilities` and `serverInfo`. Then send notification:
```json
{
  "jsonrpc": "2.0",
  "method": "notifications/initialized"
}
```

### tools/list:

Request:
```json
{ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }
```

Response:
```json
{
  "result": {
    "tools": [
      {
        "name": "create_issue",
        "description": "Create a GitHub issue",
        "inputSchema": { "type": "object", "properties": { ... } }
      }
    ]
  }
}
```

### tools/call:

Request:
```json
{
  "jsonrpc": "2.0",
  "id": 3,
  "method": "tools/call",
  "params": {
    "name": "create_issue",
    "arguments": { "title": "Bug", "body": "..." }
  }
}
```

Response:
```json
{
  "result": {
    "content": [{ "type": "text", "text": "Created issue #42" }],
    "isError": false
  }
}
```

## Component Design

### StdioTransport (`transport.rs`)

Manages a child process with async stdin/stdout.

```rust
pub struct StdioTransport {
    child: tokio::process::Child,
    stdin: tokio::io::BufWriter<tokio::process::ChildStdin>,
    reader: tokio::io::BufReader<tokio::process::ChildStdout>,
}
```

Methods:
- `spawn(command, args, env) -> Result<Self>`: start subprocess
- `send(json_value) -> Result<()>`: write JSON + newline to stdin
- `receive() -> Result<serde_json::Value>`: read one JSON line from stdout
- `shutdown()`: kill child process

### McpClient (`client.rs`)

Handles the JSON-RPC protocol with one MCP server.

```rust
pub struct McpClient {
    transport: StdioTransport,
    next_id: AtomicU64,
    server_name: String,
}
```

Methods:
- `connect(config: &McpServerConfig, server_name: &str) -> Result<Self>`: spawn + initialize + initialized notification
- `list_tools() -> Result<Vec<McpToolDef>>`: call tools/list
- `call_tool(name: &str, arguments: serde_json::Value) -> Result<McpToolResult>`: call tools/call
- `shutdown()`: close transport

### McpTool (`tool.rs`)

Wraps a single MCP tool as a `Tool` trait implementation.

```rust
pub struct McpTool {
    server_name: String,
    tool_name: String,
    description: String,
    input_schema: serde_json::Value,
    client: Arc<Mutex<McpClient>>,
}
```

Tool trait mapping:
- `definition()` → returns `ToolDef` with name `mcp__<server>__<tool>`, description, and inputSchema as parameters
- `approval()` → always `RequireApproval("MCP: <server>/<tool>")` (external tools, safety first)
- `execute()` → calls `client.call_tool()`, returns text content as `ToolResult`

### McpManager (`mod.rs`)

Orchestrates all MCP server connections.

```rust
pub struct McpManager {
    clients: Vec<(String, Arc<Mutex<McpClient>>)>,
}
```

Methods:
- `async fn start(configs: &HashMap<String, McpServerConfig>) -> Self`: connect to all configured servers, collect tools
- `fn register_tools(&self, registry: &mut ToolRegistry)`: wrap each tool as McpTool, register
- `async fn shutdown(&self)`: close all connections

## Tool Naming

MCP tools are registered as `mcp__<server_name>__<tool_name>`, using double underscore as separator. Examples:
- `mcp__github__create_issue`
- `mcp__sqlite__read_query`

This avoids collision with built-in tools and clearly identifies the source.

## Lifecycle

1. **Startup**: In `atomcode-cli/src/main.rs`, after `ToolRegistry::new()`, before `AgentLoop::new()`
2. **Registration**: `McpManager::start()` → `McpManager::register_tools(&mut tool_registry)`
3. **Runtime**: McpTool::execute() sends JSON-RPC calls through the shared McpClient
4. **Shutdown**: McpManager::shutdown() called when CLI exits (via Drop or explicit call)

## Error Handling

| Scenario | Behavior |
|----------|----------|
| Server command not found | Print warning to stderr, skip this server, continue others |
| `initialize` timeout (5s) | Print warning, skip server |
| `tools/list` returns empty | Normal, no tools registered |
| `tools/call` returns error | Return `ToolResult { success: false, output: error_message }` |
| Server process crashes | `execute()` returns error to agent, no panic |
| Malformed JSON-RPC response | Return error to agent |

## Integration Points

### Files to modify:
- `crates/atomcode-core/src/config/mod.rs`: add `McpServerConfig` and `mcp_servers` field
- `crates/atomcode-cli/src/main.rs`: add McpManager startup and tool registration
- `crates/atomcode-core/src/lib.rs`: add `pub mod mcp;`

### Files to create:
- `crates/atomcode-core/src/mcp/mod.rs`
- `crates/atomcode-core/src/mcp/client.rs`
- `crates/atomcode-core/src/mcp/transport.rs`
- `crates/atomcode-core/src/mcp/tool.rs`

### Zero changes to:
- `turn/runner.rs`
- `agent/mod.rs`
- `tool/mod.rs` (Tool trait unchanged)

## Testing

- **Unit tests**: JSON-RPC message serialization/deserialization, config parsing, tool naming
- **Integration test**: Mock MCP server (simple bash script that reads stdin, writes JSON responses to stdout) to test full initialize → tools/list → tools/call flow
