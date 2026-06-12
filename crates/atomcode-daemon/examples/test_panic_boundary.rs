//! Standalone test for panic_boundary module
//!
//! Run with: cargo run --example test_panic_boundary

use futures::future::FutureExt;
use std::panic::AssertUnwindSafe;
use tracing::{warn, debug};

// Copy of the functions from panic_boundary.rs for standalone testing

pub async fn panic_boundary_silent<F>(task_name: &str, future: F)
where
    F: std::future::Future<Output = ()>,
{
    let result = AssertUnwindSafe(future).catch_unwind().await;
    if let Err(panic_info) = result {
        let msg = extract_panic_message(&panic_info);
        warn!("panic in {} (suppressed): {}", task_name, msg);
    }
}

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

fn extract_panic_message(panic_info: &Box<dyn std::any::Any + Send>) -> String {
    match panic_info.downcast_ref::<&str>() {
        Some(s) => s.to_string(),
        None => match panic_info.downcast_ref::<String>() {
            Some(s) => s.clone(),
            None => "unknown panic".to_string(),
        },
    }
}

#[tokio::main]
async fn main() {
    println!("=== Testing panic_boundary_silent ===\n");

    // Test 1: Catch panic
    println!("Test 1: Catching panic...");
    panic_boundary_silent("test-task", async {
        panic!("test panic");
    }).await;
    println!("✓ Panic was caught and suppressed\n");

    // Test 2: Normal completion
    println!("Test 2: Normal completion...");
    let mut completed = false;
    panic_boundary_silent("test-task", async {
        completed = true;
    }).await;
    assert!(completed);
    println!("✓ Normal operation completed\n");

    println!("=== Testing send_event_safe ===\n");

    // Test 3: Success case
    println!("Test 3: Send with active receiver...");
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let result = send_event_safe(&tx, "test".to_string(), "test-context");
    assert!(result);
    assert_eq!(rx.try_recv(), Ok("test".to_string()));
    println!("✓ Event sent successfully\n");

    // Test 4: Failure case
    println!("Test 4: Send with dropped receiver...");
    let (tx2, rx2) = tokio::sync::mpsc::unbounded_channel::<String>();
    drop(rx2);
    let result = send_event_safe(&tx2, "test".to_string(), "test-context");
    assert!(!result);
    println!("✓ Send failed gracefully (receiver dropped)\n");

    // Test 5: Multiple sends
    println!("Test 5: Multiple sends...");
    let (tx3, mut rx3) = tokio::sync::mpsc::unbounded_channel::<usize>();
    for i in 0..100 {
        assert!(send_event_safe(&tx3, i, "stress-test"));
    }
    for i in 0..100 {
        assert_eq!(rx3.try_recv(), Ok(i));
    }
    println!("✓ All 100 events sent and received\n");

    // Test 6: Never panics
    println!("Test 6: Never panics on error...");
    let (tx4, rx4) = tokio::sync::mpsc::unbounded_channel::<i32>();
    drop(rx4);
    // This should not panic
    let _ = send_event_safe(&tx4, 42, "test");
    println!("✓ No panic on error condition\n");

    println!("=== All tests passed! ===");
    println!("\nSummary:");
    println!("✓ panic_boundary_silent catches panics and suppresses them");
    println!("✓ panic_boundary_silent allows normal operations to complete");
    println!("✓ send_event_safe returns true for active receivers");
    println!("✓ send_event_safe returns false for dropped receivers");
    println!("✓ send_event_safe handles high-volume sends");
    println!("✓ send_event_safe never panics");
}
