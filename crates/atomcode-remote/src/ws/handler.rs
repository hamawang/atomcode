use axum::extract::WebSocketUpgrade;
use axum::extract::ws::{Message, WebSocket};
use axum::response::Response;
use futures::{SinkExt, StreamExt};
use std::sync::Arc;

use crate::auth::jwt;
use crate::config::Config;
use crate::ws::protocol::{ClientMessage, ServerMessage};
use crate::ws::broadcast::BroadcastManager;

/// WebSocket connection handler
pub async fn ws_handler(
    ws: WebSocketUpgrade,
    axum::extract::State((_db, config)): axum::extract::State<(Arc<crate::db::DatabasePool>, Arc<Config>)>,
) -> Response {
    ws.on_upgrade(move |socket| handle_socket(socket, config))
}

async fn handle_socket(socket: WebSocket, config: Arc<Config>) {
    let (mut sender, mut receiver) = socket.split();
    let broadcast = Arc::new(BroadcastManager::new());
    let mut session_id: Option<String> = None;
    let mut authenticated = false;

    while let Some(msg) = receiver.next().await {
        let msg = match msg {
            Ok(msg) => msg,
            Err(_) => break,
        };

        match msg {
            Message::Text(text) => {
                let client_msg: ClientMessage = match serde_json::from_str(&text) {
                    Ok(msg) => msg,
                    Err(_) => {
                        let error = ServerMessage::Error {
                            message: "Invalid message format".to_string(),
                        };
                        let _ = sender.send(Message::Text(
                            serde_json::to_string(&error).unwrap()
                        )).await;
                        continue;
                    }
                };

                match client_msg {
                    ClientMessage::Auth { token } => {
                        // Validate token
                        match jwt::validate_token(&token, &config.auth.jwt_secret) {
                            Ok(claims) => {
                                authenticated = true;
                                let response = ServerMessage::AuthSuccess {
                                    user_id: claims.sub,
                                    permissions: vec!["read".to_string(), "write".to_string()],
                                };
                                let _ = sender.send(Message::Text(
                                    serde_json::to_string(&response).unwrap()
                                )).await;
                            }
                            Err(_) => {
                                let response = ServerMessage::AuthError {
                                    message: "Invalid token".to_string(),
                                };
                                let _ = sender.send(Message::Text(
                                    serde_json::to_string(&response).unwrap()
                                )).await;
                            }
                        }
                    }
                    ClientMessage::Subscribe { session_id: sid } => {
                        if !authenticated {
                            let error = ServerMessage::Error {
                                message: "Not authenticated".to_string(),
                            };
                            let _ = sender.send(Message::Text(
                                serde_json::to_string(&error).unwrap()
                            )).await;
                            continue;
                        }
                        session_id = Some(sid.clone());
                        let response = ServerMessage::SubscribeSuccess {
                            session_id: sid,
                        };
                        let _ = sender.send(Message::Text(
                            serde_json::to_string(&response).unwrap()
                        )).await;
                    }
                    ClientMessage::Message { session_id: sid, content } => {
                        if !authenticated {
                            let error = ServerMessage::Error {
                                message: "Not authenticated".to_string(),
                            };
                            let _ = sender.send(Message::Text(
                                serde_json::to_string(&error).unwrap()
                            )).await;
                            continue;
                        }
                        // Echo message back for now
                        let response = ServerMessage::MessageDelta {
                            session_id: sid,
                            message_id: uuid::Uuid::new_v4().to_string(),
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
