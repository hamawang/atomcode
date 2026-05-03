use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum ClientMessage {
    Auth { token: String },
    Subscribe { session_id: String },
    Message { session_id: String, content: String },
    Ping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum ServerMessage {
    AuthSuccess { user_id: String, permissions: Vec<String> },
    AuthError { message: String },
    SubscribeSuccess { session_id: String },
    MessageDelta { session_id: String, message_id: String, delta: String, finished: bool },
    ToolCall { session_id: String, tool_id: String, tool_name: String, status: String },
    ToolResult { session_id: String, tool_id: String, result: String, status: String },
    Status { session_id: String, status: String },
    Error { message: String },
    Pong,
}
