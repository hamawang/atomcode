//! Integration tests for panic_boundary module
//!
//! These tests verify the critical error handling paths in the daemon:
//! - send_event_safe: Used in 4 locations for error event reporting
//! - panic_boundary_silent: Used in 3 locations for background task panic handling

use atomcode_daemon::panic_boundary::{send_event_safe, send_event_bounded_safe, panic_boundary_silent};

// ========== send_event_safe integration tests ==========

#[test]
fn test_send_event_safe_critical_path_success() {
    // This tests the primary success path used in:
    // - lib.rs:2067 (chat-stream-error-handler)
    // - lib.rs:2520 (turn-runner-panic-handler)
    // - lib.rs:2507 (turn-runner-failed)
    // - live_api.rs:512 (live-session-failed)

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();

    let result = send_event_safe(&tx, "error-message".to_string(), "critical-error-path");
    assert!(result, "send_event_safe must return true for active receiver");

    assert_eq!(rx.try_recv(), Ok("error-message".to_string()));
}

#[test]
fn test_send_event_safe_critical_path_failure() {
    // This tests the failure path when receiver is dropped
    // Critical for detecting client disconnection in production

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    drop(rx);

    let result = send_event_safe(&tx, "error-message".to_string(), "critical-error-path");
    assert!(!result, "send_event_safe must return false for dropped receiver");
}

#[test]
fn test_send_event_safe_never_panics() {
    // Critical: send_event_safe must NEVER panic, even in error cases
    // If this panics, all daemon error reporting will crash

    let (tx1, rx1) = tokio::sync::mpsc::unbounded_channel::<i32>();
    drop(rx1);

    // Should not panic
    let _ = send_event_safe(&tx1, 42, "test");

    let (tx2, mut rx2) = tokio::sync::mpsc::unbounded_channel::<i32>();
    // Should not panic
    let _ = send_event_safe(&tx2, 42, "test");
    let _ = rx2.try_recv();
}

// ========== panic_boundary_silent integration tests ==========

#[tokio::test]
async fn test_panic_boundary_silent_critical_path_catches_panic() {
    // This tests the panic catching used in:
    // - lib.rs:3123 (idle-timeout-watchdog)
    // - live_api.rs:497 (live-turn-forwarder)
    // - live_api.rs:757 (live-stream-forwarder)

    // If this test completes, panic was caught
    panic_boundary_silent("idle-timeout-watchdog", async {
        panic!("simulated watchdog panic");
    }).await;

    // Success: panic was caught and didn't propagate
}

#[tokio::test]
async fn test_panic_boundary_silent_normal_completion() {
    // Verify normal operations complete successfully

    let mut completed = false;
    panic_boundary_silent("live-turn-forwarder", async {
        completed = true;
    }).await;

    assert!(completed, "Normal operations must complete");
}

#[tokio::test]
async fn test_panic_boundary_silent_never_propagates_panic() {
    // Critical: panic_boundary_silent must NEVER propagate panics
    // If this panics, background tasks will crash the daemon

    panic_boundary_silent("test-task", async {
        panic!("this must be caught");
    }).await;

    // If we reach here, panic was caught
    assert!(true);
}

// ========== send_event_bounded_safe integration tests ==========

#[test]
fn test_send_event_bounded_safe_success() {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(10);

    let result = send_event_bounded_safe(&tx, "test".to_string(), "test-context");
    assert!(result);

    assert_eq!(rx.try_recv(), Ok("test".to_string()));
}

#[test]
fn test_send_event_bounded_safe_channel_full() {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(1);

    // Fill channel
    let result1 = send_event_bounded_safe(&tx, "first".to_string(), "test");
    assert!(result1);

    // Should fail gracefully
    let result2 = send_event_bounded_safe(&tx, "second".to_string(), "test");
    assert!(!result2);

    // Verify only first message sent
    assert_eq!(rx.try_recv(), Ok("first".to_string()));
}

#[test]
fn test_send_event_bounded_safe_closed() {
    let (tx, rx) = tokio::sync::mpsc::channel::<String>(10);
    drop(rx);

    let result = send_event_bounded_safe(&tx, "test".to_string(), "test");
    assert!(!result);
}

// ========== Edge cases and stress tests ==========

#[test]
fn test_send_event_safe_stress_multiple_sends() {
    // Verify behavior under load
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<usize>();

    for i in 0..1000 {
        let result = send_event_safe(&tx, i, "stress-test");
        assert!(result, "Send {} must succeed", i);
    }

    for i in 0..1000 {
        assert_eq!(rx.try_recv(), Ok(i));
    }
}

#[tokio::test]
async fn test_panic_boundary_silent_multiple_panics() {
    // Verify multiple panics are all caught
    for i in 0..10 {
        panic_boundary_silent(&format!("task-{}", i), async move {
            panic!("panic {}", i);
        }).await;
    }

    // All panics should be caught
    assert!(true);
}

#[test]
fn test_send_event_safe_with_complex_types() {
    // Verify works with complex event types used in daemon
    #[derive(Debug, Clone)]
    struct ChatEvent {
        message: String,
        code: i32,
    }

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<ChatEvent>();

    let event = ChatEvent {
        message: "test".to_string(),
        code: 42,
    };

    let result = send_event_safe(&tx, event.clone(), "chat-event");
    assert!(result);

    let received = rx.try_recv().unwrap();
    assert_eq!(received.message, event.message);
    assert_eq!(received.code, event.code);
}
