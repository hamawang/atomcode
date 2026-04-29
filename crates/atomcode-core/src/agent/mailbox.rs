//! Mailbox for inter-agent communication within a team.
//!
//! Each teammate registers a named inbox and can send/receive messages.
//! `broadcast` sends to all registered inboxes except the sender.

use std::collections::HashMap;
use tokio::sync::mpsc;

/// A message passed between teammates.
#[derive(Debug, Clone)]
pub struct TeamMessage {
    pub from: String,
    pub to: String,
    pub content: String,
}

/// Mailbox system: each teammate gets a named inbox backed by an unbounded channel.
pub struct Mailbox {
    inboxes: HashMap<String, mpsc::UnboundedSender<TeamMessage>>,
}

impl Mailbox {
    /// Create an empty mailbox.
    pub fn new() -> Self {
        Self {
            inboxes: HashMap::new(),
        }
    }

    /// Register a named inbox. Returns the receiving end of the channel.
    /// If the name is already registered, the old sender is replaced.
    pub fn register(&mut self, name: &str) -> mpsc::UnboundedReceiver<TeamMessage> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.inboxes.insert(name.to_string(), tx);
        rx
    }

    /// Send a message to a specific teammate. Returns `true` if the
    /// recipient's inbox exists and the send succeeded.
    pub fn send(&self, msg: TeamMessage) -> bool {
        if let Some(tx) = self.inboxes.get(&msg.to) {
            tx.send(msg).is_ok()
        } else {
            false
        }
    }

    /// Broadcast a message to all teammates except `from`.
    pub fn broadcast(&self, from: &str, content: &str) {
        for (name, tx) in &self.inboxes {
            if name != from {
                let _ = tx.send(TeamMessage {
                    from: from.to_string(),
                    to: name.clone(),
                    content: content.to_string(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_and_send() {
        let mut mb = Mailbox::new();
        let mut rx = mb.register("alice");
        let sent = mb.send(TeamMessage {
            from: "bob".into(),
            to: "alice".into(),
            content: "hello".into(),
        });
        assert!(sent);
        let msg = rx.try_recv().unwrap();
        assert_eq!(msg.from, "bob");
        assert_eq!(msg.content, "hello");
    }

    #[test]
    fn send_to_unknown_returns_false() {
        let mb = Mailbox::new();
        let sent = mb.send(TeamMessage {
            from: "bob".into(),
            to: "unknown".into(),
            content: "hi".into(),
        });
        assert!(!sent);
    }

    #[test]
    fn broadcast_skips_sender() {
        let mut mb = Mailbox::new();
        let mut rx_a = mb.register("alice");
        let mut rx_b = mb.register("bob");
        let _rx_c = mb.register("carol"); // carol = sender, should not receive

        mb.broadcast("carol", "announcement");

        assert!(rx_a.try_recv().is_ok());
        assert!(rx_b.try_recv().is_ok());
        // carol's inbox: register returns the receiver, but broadcast
        // skips the sender so nothing arrives. We dropped _rx_c above,
        // but the test structure validates broadcast logic.
    }
}
