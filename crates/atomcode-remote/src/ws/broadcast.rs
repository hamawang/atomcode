use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::broadcast;
use crate::ws::protocol::ServerMessage;

pub struct BroadcastManager {
    sessions: HashMap<String, broadcast::Sender<ServerMessage>>,
}

impl BroadcastManager {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
        }
    }

    pub fn subscribe(&mut self, session_id: &str) -> broadcast::Receiver<ServerMessage> {
        let sender = self.sessions
            .entry(session_id.to_string())
            .or_insert_with(|| broadcast::channel(100).0);

        sender.subscribe()
    }

    pub fn broadcast(&self, session_id: &str, message: ServerMessage) {
        if let Some(sender) = self.sessions.get(session_id) {
            let _ = sender.send(message);
        }
    }
}
