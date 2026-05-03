use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use crate::ws::protocol::ServerMessage;

/// Manages WebSocket message broadcasting across sessions
pub struct BroadcastManager {
    sessions: Arc<RwLock<HashMap<String, broadcast::Sender<ServerMessage>>>>,
}

impl BroadcastManager {
    pub fn new() -> Self {
        Self {
            sessions: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Subscribe to a session's message stream
    pub async fn subscribe(&self, session_id: &str) -> broadcast::Receiver<ServerMessage> {
        let mut sessions = self.sessions.write().await;
        let sender = sessions
            .entry(session_id.to_string())
            .or_insert_with(|| broadcast::channel(100).0);
        sender.subscribe()
    }

    /// Broadcast a message to all subscribers of a session
    pub async fn broadcast(&self, session_id: &str, message: ServerMessage) {
        let sessions = self.sessions.read().await;
        if let Some(sender) = sessions.get(session_id) {
            // Ignore send errors (no receivers)
            let _ = sender.send(message);
        }
    }

    /// Remove a session's broadcast channel
    pub async fn remove_session(&self, session_id: &str) {
        let mut sessions = self.sessions.write().await;
        sessions.remove(session_id);
    }

    /// Get the number of active sessions
    pub async fn session_count(&self) -> usize {
        let sessions = self.sessions.read().await;
        sessions.len()
    }
}

impl Clone for BroadcastManager {
    fn clone(&self) -> Self {
        Self {
            sessions: Arc::clone(&self.sessions),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_broadcast_basic() {
        let manager = BroadcastManager::new();
        let mut receiver = manager.subscribe("session1").await;

        let message = ServerMessage::Pong;
        manager.broadcast("session1", message.clone()).await;

        let received = receiver.recv().await.unwrap();
        assert!(matches!(received, ServerMessage::Pong));
    }

    #[tokio::test]
    async fn test_broadcast_multiple_subscribers() {
        let manager = BroadcastManager::new();
        let mut receiver1 = manager.subscribe("session1").await;
        let mut receiver2 = manager.subscribe("session1").await;

        let message = ServerMessage::Pong;
        manager.broadcast("session1", message.clone()).await;

        assert!(receiver1.recv().await.is_ok());
        assert!(receiver2.recv().await.is_ok());
    }

    #[tokio::test]
    async fn test_remove_session() {
        let manager = BroadcastManager::new();
        let _receiver = manager.subscribe("session1").await;

        assert_eq!(manager.session_count().await, 1);

        manager.remove_session("session1").await;
        assert_eq!(manager.session_count().await, 0);
    }
}
