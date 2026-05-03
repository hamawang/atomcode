//! MCP type definitions.

use serde::{Deserialize, Serialize};

/// JSON-RPC request wrapper.
// Like Java: Lombok @Data + @JsonSerialize — auto-generates Debug (toString) and Serialize (toJson)
#[derive(Debug, Serialize)]
// Like Java: POJO/DTO class for JSON serialization
pub struct JsonRpcRequest {
    pub jsonrpc: &'static str,
    pub id: u64,
    pub method: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    // Like Java: Optional<JsonNode> (absent field, not null — null-safety through type system)
    pub params: Option<serde_json::Value>,
}

/// JSON-RPC response wrapper.
// Like Java: Lombok @Data — auto-generates Debug (toString) and Deserialize (fromJson)
#[derive(Debug, Deserialize)]
// Like Java: POJO/DTO class for JSON deserialization
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: u64,
    #[serde(default)]
    pub result: Option<serde_json::Value>,
    #[serde(default)]
    pub error: Option<JsonRpcError>,
}

/// JSON-RPC error.
// Like Java: Lombok @Data — auto-generates Debug (toString) and Deserialize (fromJson)
#[derive(Debug, Deserialize)]
// Like Java: POJO/error DTO class
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
}

/// MCP initialize result.
// Like Java: Lombok @Data — auto-generates Debug (toString) and Deserialize (fromJson)
#[derive(Debug, Deserialize)]
// Like Java: Jackson @JsonNaming(PropertyNamingStrategies.LowerCamelCaseStrategy.class)
#[serde(rename_all = "camelCase")]
// Like Java: POJO/DTO class
pub struct InitializeResult {
    pub protocol_version: String,
    pub capabilities: ServerCapabilities,
    pub server_info: ServerInfo,
}

/// Server capabilities.
// Like Java: Lombok @Data + @Builder.Default — auto-generates Debug, Deserialize, Default
#[derive(Debug, Deserialize, Default)]
// Like Java: POJO/DTO class
pub struct ServerCapabilities {
    #[serde(default)]
    pub tools: Option<ToolsCapability>,
}

/// Tools capability marker.
#[derive(Debug, Deserialize)]
pub struct ToolsCapability {}

/// Server info.
// Like Java: Lombok @Data — auto-generates Debug (toString) and Deserialize (fromJson)
#[derive(Debug, Deserialize)]
// Like Java: POJO/DTO class
pub struct ServerInfo {
    pub name: String,
    pub version: String,
}

/// Tool definition from MCP server.
// Like Java: Lombok @Data + Clone — auto-generates Debug, Clone, Deserialize
#[derive(Debug, Clone, Deserialize)]
// Like Java: Jackson @JsonNaming(PropertyNamingStrategies.LowerCamelCaseStrategy.class)
#[serde(rename_all = "camelCase")]
// Like Java: POJO/DTO class
pub struct McpToolDefinition {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, rename = "inputSchema")]
    // Like Java: Jackson JsonNode (dynamic, untyped JSON tree node)
    pub input_schema: serde_json::Value,
}

/// List tools result.
// Like Java: Lombok @Data — auto-generates Debug (toString) and Deserialize (fromJson)
#[derive(Debug, Deserialize)]
// Like Java: POJO/DTO class
pub struct ListToolsResult {
    // Like Java: ArrayList<McpToolDefinition> (growable list, heap-allocated)
    pub tools: Vec<McpToolDefinition>,
}

/// Tool call result content.
// Like Java: Lombok @Data — auto-generates Debug (toString) and Deserialize (fromJson)
#[derive(Debug, Deserialize)]
// Like Java: Jackson @JsonTypeInfo(use = Id.NAME, property = "type") — polymorphic deserialization
#[serde(tag = "type")]
// Like Java: sealed class hierarchy (enum with typed variant data — each arm holds its own fields)
pub enum ContentBlock {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "image")]
    Image { data: String, mime_type: String },
    #[serde(rename = "resource")]
    Resource { resource: ResourceContent },
}

/// Resource content in tool result.
#[derive(Debug, Deserialize)]
pub struct ResourceContent {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub blob: Option<String>,
    #[serde(default)]
    pub mime_type: Option<String>,
}

/// Tool call result.
// Like Java: Lombok @Data — auto-generates Debug (toString) and Deserialize (fromJson)
#[derive(Debug, Deserialize)]
// Like Java: POJO/DTO class
pub struct CallToolResult {
    // Like Java: ArrayList<ContentBlock> (growable list, heap-allocated)
    pub content: Vec<ContentBlock>,
    #[serde(default)]
    pub is_error: bool,
}

/// Server status for display.
// Like Java: Lombok @Data + equals/hashCode — auto-generates Debug, Clone, PartialEq
#[derive(Debug, Clone, PartialEq)]
// Like Java: enum with fields (sealed class hierarchy — each variant can carry data)
pub enum ServerStatus {
    Connecting,
    Connected,
    Failed(String),
    Disconnected,
}

// Like Java: @Override toString() — implements Display trait (Java's toString equivalent)
impl std::fmt::Display for ServerStatus {
    // Like Java: this reference (implicit in Java, explicit &self in Rust)
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Like Java: exhaustive switch expression (compiler ensures all variants are covered)
        match self {
            ServerStatus::Connecting => write!(f, "connecting"),
            ServerStatus::Connected => write!(f, "connected"),
            ServerStatus::Failed(e) => write!(f, "failed: {}", e),
            ServerStatus::Disconnected => write!(f, "disconnected"),
        }
    }
}
