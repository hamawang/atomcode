//! Panic boundaries for critical daemon tasks.
//!
//! Provides utilities to isolate panics in spawned tasks and convert them
//! to error events, preventing cascade failures in the daemon process.

use futures::future::{self, FutureExt};
use std::future::Future;
use std::panic::AssertUnwindSafe;
use tracing::{warn, debug};

/// Send an event to a channel with proper error handling.
/// Returns true if send was successful, false if receiver was dropped.
///
/// # Example
/// ```ignore
/// if !send_event_safe(&tx, ChatEvent::Error { message: "test" }, "chat-stream") {
///     // Receiver dropped, cleanup if needed
/// }
/// ```
pub fn send_event_safe<T>(tx: &tokio::sync::mpsc::UnboundedSender<T>, event: T, context: &str) -> bool
where
    T: std::fmt::Debug,
{
    match tx.send(event) {
        Ok(_) => true,
        Err(e) => {
            debug!(
                context = context,
                event_type = std::any::type_name::<T>(),
                "Event send failed: receiver dropped, event lost: {:?}",
                e.0
            );
            false
        }
    }
}

/// Send an event to a bounded channel with proper error handling.
/// Returns true if send was successful, false if receiver was dropped or channel full.
pub fn send_event_bounded_safe<T>(
    tx: &tokio::sync::mpsc::Sender<T>,
    event: T,
    context: &str,
) -> bool
where
    T: std::fmt::Debug,
{
    match tx.try_send(event) {
        Ok(_) => true,
        Err(tokio::sync::mpsc::error::TrySendError::Full(e)) => {
            warn!(
                context = context,
                event_type = std::any::type_name::<T>(),
                "Event send failed: channel full, event lost: {:?}",
                e
            );
            false
        }
        Err(tokio::sync::mpsc::error::TrySendError::Closed(e)) => {
            debug!(
                context = context,
                event_type = std::any::type_name::<T>(),
                "Event send failed: receiver dropped, event lost: {:?}",
                e
            );
            false
        }
    }
}

/// Helper macro for sending events with better error handling.
/// Logs a warning if the send fails (receiver dropped) but doesn't panic.
///
/// # Example
/// ```ignore
/// send_event!(tx, ChatEvent::Error { message: "test" });
/// ```
#[macro_export]
macro_rules! send_event {
    ($tx:expr, $event:expr) => {
        if let Err(_) = $tx.send($event) {
            tracing::debug!("Event send failed: receiver dropped");
        }
    };
}

/// Helper macro for sending events with context.
/// Includes the event type in the log message for debugging.
///
/// # Example
/// ```ignore
/// send_event_with_context!(tx, ChatEvent::Error { message: "test" }, "chat-stream");
/// ```
#[macro_export]
macro_rules! send_event_with_context {
    ($tx:expr, $event:expr, $context:expr) => {
        if let Err(_) = $tx.send($event) {
            tracing::debug!("Event send failed in {}: receiver dropped", $context);
        }
    };
}

/// Wraps an async future with a panic boundary that catches panics and
/// converts them to error messages.
///
/// This is designed for use with `tokio::spawn` to prevent panics in
/// spawned tasks from crashing the entire daemon.
///
/// # Example
/// ```ignore
/// tokio::spawn(async move {
///     if let Err(e) = panic_boundary("chat-task", async {
///         process_chat_request(...).await
///     }).await {
///         warn!("Chat task failed: {}", e);
///         let _ = tx.send(ChatEvent::Error { message: e });
///     }
/// });
/// ```
pub async fn panic_boundary<F, T, E>(
    task_name: &str,
    future: F,
) -> Result<T, String>
where
    F: Future<Output = Result<T, E>>,
    E: std::fmt::Display,
{
    match AssertUnwindSafe(future).catch_unwind().await {
        Ok(result) => result.map_err(|e| e.to_string()),
        Err(panic_info) => {
            let msg = extract_panic_message(&panic_info);
            let error_msg = format!("panic in {}: {}", task_name, msg);
            warn!("{}", error_msg);
            Err(error_msg)
        }
    }
}

/// Wraps an async future that returns () with a panic boundary.
/// Logs the panic but doesn't propagate an error.
///
/// Use for background tasks where failure should be logged but not
/// propagated (e.g., event forwarders, watchdogs).
pub async fn panic_boundary_silent<F>(task_name: &str, future: F)
where
    F: Future<Output = ()>,
{
    let result = AssertUnwindSafe(future).catch_unwind().await;
    if let Err(panic_info) = result {
        let msg = extract_panic_message(&panic_info);
        warn!("panic in {} (suppressed): {}", task_name, msg);
    }
}

/// Extract a human-readable message from a panic payload.
fn extract_panic_message(panic_info: &Box<dyn std::any::Any + Send>) -> String {
    match panic_info.downcast_ref::<&str>() {
        Some(s) => s.to_string(),
        None => match panic_info.downcast_ref::<String>() {
            Some(s) => s.clone(),
            None => "unknown panic".to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::test;

    // ========== panic_boundary tests ==========

    #[test]
    async fn panic_boundary_catches_panic() {
        let result = panic_boundary::<_, (), String>("test-task", async {
            panic!("test panic");
        }).await;

        assert!(result.is_err());
        assert!(result.unwrap_err().contains("test panic"));
    }

    #[test]
    async fn panic_boundary_passes_success() {
        let result = panic_boundary("test-task", async {
            Ok::<_, String>(42)
        }).await;

        assert_eq!(result.unwrap(), 42);
    }

    #[test]
    async fn panic_boundary_passes_error() {
        let result = panic_boundary("test-task", async {
            Err::<i32, String>("test error".to_string())
        }).await;

        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "test error");
    }

    // ========== panic_boundary_silent tests ==========

    #[test]
    async fn panic_boundary_silent_catches_panic_and_logs() {
        // This test verifies that panic_boundary_silent catches a panic
        // and doesn't propagate it (the test would fail if panic propagated)
        panic_boundary_silent("test-silent-task", async {
            panic!("test silent panic");
        }).await;

        // If we reach here, the panic was successfully caught
        assert!(true);
    }

    #[test]
    async fn panic_boundary_silent_completes_normally() {
        let mut completed = false;
        panic_boundary_silent("test-silent-task", async {
            completed = true;
        }).await;

        assert!(completed, "Future should have completed normally");
    }

    #[test]
    async fn panic_boundary_silent_handles_multiple_operations() {
        let mut counter = 0;
        panic_boundary_silent("test-silent-task", async {
            counter += 1;
            counter += 1;
            counter += 1;
        }).await;

        assert_eq!(counter, 3, "All operations should complete");
    }

    // ========== send_event_safe tests ==========

    #[test]
    fn send_event_safe_succeeds_when_receiver_active() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<i32>();

        let result = send_event_safe(&tx, 42, "test-context");
        assert!(result, "send_event_safe should return true when receiver is active");

        // Verify the event was actually sent
        assert_eq!(rx.try_recv(), Ok(42));
    }

    #[test]
    fn send_event_safe_fails_when_receiver_dropped() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<i32>();
        drop(rx); // Drop the receiver

        let result = send_event_safe(&tx, 42, "test-context");
        assert!(!result, "send_event_safe should return false when receiver is dropped");
    }

    #[test]
    fn send_event_safe_handles_complex_event() {
        #[derive(Debug, Clone, PartialEq)]
        struct ComplexEvent {
            id: u64,
            message: String,
        }

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ComplexEvent>();
        let event = ComplexEvent {
            id: 123,
            message: "test message".to_string(),
        };

        let result = send_event_safe(&tx, event.clone(), "test-context");
        assert!(result);

        let received = rx.try_recv().unwrap();
        assert_eq!(received, event);
    }

    #[test]
    fn send_event_safe_multiple_sends() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<i32>();

        for i in 0..10 {
            let result = send_event_safe(&tx, i, "test-context");
            assert!(result, "Send {} should succeed", i);
        }

        for i in 0..10 {
            assert_eq!(rx.try_recv(), Ok(i));
        }
    }

    #[test]
    fn send_event_safe_fails_gracefully_on_closed_channel() {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        drop(rx);

        // Multiple sends to closed channel should all fail gracefully
        for i in 0..5 {
            let result = send_event_safe(&tx, format!("message-{}", i), "test-context");
            assert!(!result, "Send {} should fail", i);
        }
    }

    // ========== send_event_bounded_safe tests ==========

    #[test]
    fn send_event_bounded_safe_succeeds_when_channel_has_capacity() {
        let (tx, mut rx) = tokio::sync::mpsc::channel::<i32>(10);

        let result = send_event_bounded_safe(&tx, 42, "test-context");
        assert!(result, "send_event_bounded_safe should succeed with capacity");

        // Verify the event was sent
        assert_eq!(rx.try_recv(), Ok(42));
    }

    #[test]
    fn send_event_bounded_safe_fails_when_channel_full() {
        let (tx, mut rx) = tokio::sync::mpsc::channel::<i32>(1);

        // Fill the channel
        let result1 = send_event_bounded_safe(&tx, 1, "test-context");
        assert!(result1, "First send should succeed");

        // Second send should fail due to full channel
        let result2 = send_event_bounded_safe(&tx, 2, "test-context");
        assert!(!result2, "Second send should fail when channel is full");

        // Drain to verify only one message was sent
        assert_eq!(rx.try_recv(), Ok(1));
        assert!(rx.try_recv().is_err(), "Channel should be empty");
    }

    #[test]
    fn send_event_bounded_safe_fails_when_receiver_dropped() {
        let (tx, rx) = tokio::sync::mpsc::channel::<i32>(10);
        drop(rx);

        let result = send_event_bounded_safe(&tx, 42, "test-context");
        assert!(!result, "send_event_bounded_safe should fail when receiver is dropped");
    }

    #[test]
    fn send_event_bounded_safe_handles_bounded_capacity() {
        let (tx, mut rx) = tokio::sync::mpsc::channel::<i32>(3);

        // Fill exactly to capacity
        for i in 0..3 {
            let result = send_event_bounded_safe(&tx, i, "test-context");
            assert!(result, "Send {} should succeed", i);
        }

        // Next send should fail
        let result = send_event_bounded_safe(&tx, 99, "test-context");
        assert!(!result, "Send beyond capacity should fail");

        // Drain and verify
        for i in 0..3 {
            assert_eq!(rx.try_recv(), Ok(i));
        }
    }
}
