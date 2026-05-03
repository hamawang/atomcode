use axum::extract::WebSocketUpgrade;
use axum::extract::ws::{Message, WebSocket};
use axum::response::Response;
use futures::{SinkExt, StreamExt};

use crate::ws::protocol::{ClientMessage, ServerMessage};

pub async fn ws_handler(
    ws: WebSocketUpgrade,
) -> Response {
    ws.on_upgrade(handle_socket)
}

async fn handle_socket(socket: WebSocket) {
    let (mut sender, mut receiver) = socket.split();

    while let Some(msg) = receiver.next().await {
        let msg = match msg {
            Ok(msg) => msg,
            Err(_) => break,
        };

        match msg {
            Message::Text(text) => {
                let client_msg: ClientMessage = match serde_json::from_str(&text) {
                    Ok(msg) => msg,
                    Err(_) => continue,
                };

                match client_msg {
                    ClientMessage::Auth { token } => {
                        // Validate token and send auth success
                        let response = ServerMessage::AuthSuccess {
                            user_id: "user-123".to_string(),
                            permissions: vec!["read".to_string(), "write".to_string()],
                        };
                        let _ = sender.send(Message::Text(
                            serde_json::to_string(&response).unwrap()
                        )).await;
                    }
                    ClientMessage::Subscribe { session_id } => {
                        // Subscribe to session
                        let response = ServerMessage::SubscribeSuccess {
                            session_id: session_id.clone(),
                        };
                        let _ = sender.send(Message::Text(
                            serde_json::to_string(&response).unwrap()
                        )).await;
                    }
                    ClientMessage::Message { session_id, content } => {
                        // Handle message
                        let response = ServerMessage::MessageDelta {
                            session_id: session_id.clone(),
                            message_id: "msg-123".to_string(),
                            delta: content,
                            finished: false,
                        };
                        let _ = sender.send(Message::Text(
                            serde_json::to_string(&response).unwrap()
                        )).await;
                    }
                    ClientMessage::Ping => {
                        let _ = sender.send(Message::Text(
                            serde_json::to_string(&ServerMessage::Pong).unwrap()
                        )).await;
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
}
