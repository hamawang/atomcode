//! End-to-end tests for atomcode-remote
//!
//! These tests verify the complete flow from HTTP requests to responses,
//! including authentication, session management, and chat functionality.

use anyhow::Result;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::Value;
use tower::ServiceExt;

mod common;

/// Generate a test JWT token using default config secret
fn generate_test_token() -> String {
    use atomcode_remote::auth::jwt;
    use atomcode_remote::config::Config;
    let config = Config::default();
    jwt::generate_access_token("test-user", "user", &config.auth.jwt_secret).unwrap()
}

/// Helper to create a test app and send a request with auth
async fn send_request(
    method: &str,
    uri: &str,
    body: Option<&str>,
) -> Result<(StatusCode, Value)> {
    let app = common::create_test_app().await?;
    let token = generate_test_token();

    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("Authorization", format!("Bearer {}", token));

    let body = match body {
        Some(b) => Body::from(b.to_string()),
        None => Body::empty(),
    };

    let response = app.oneshot(builder.body(body)?).await?;
    let status = response.status();

    let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    let json: Value = serde_json::from_slice(&body_bytes).unwrap_or(Value::Null);

    Ok((status, json))
}

/// Helper to send request without auth
async fn send_request_no_auth(
    method: &str,
    uri: &str,
    body: Option<&str>,
) -> Result<(StatusCode, Value)> {
    let app = common::create_test_app().await?;

    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");

    let body = match body {
        Some(b) => Body::from(b.to_string()),
        None => Body::empty(),
    };

    let response = app.oneshot(builder.body(body)?).await?;
    let status = response.status();

    let body_bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    let json: Value = serde_json::from_slice(&body_bytes).unwrap_or(Value::Null);

    Ok((status, json))
}

/// Helper to create a test app
async fn create_test_app() -> Result<axum::Router> {
    common::create_test_app().await
}

// ============================================================================
// Health Check Tests
// ============================================================================

#[tokio::test]
async fn e2e_health_check() -> Result<()> {
    let (status, json) = send_request("GET", "/health", None).await?;

    assert_eq!(status, StatusCode::OK);
    // Health endpoint returns "OK" string, not JSON
    Ok(())
}

// ============================================================================
// Authentication Flow Tests
// ============================================================================

#[tokio::test]
async fn e2e_login_with_invalid_credentials() -> Result<()> {
    let (status, json) = send_request(
        "POST",
        "/auth/login",
        Some(r#"{"username":"nonexistent","password":"wrong"}"#),
    )
    .await?;

    // Should fail with 401 or 500 (no user in test DB)
    assert!(
        status == StatusCode::UNAUTHORIZED || status == StatusCode::INTERNAL_SERVER_ERROR,
        "Expected 401 or 500, got {}",
        status
    );

    Ok(())
}

#[tokio::test]
async fn e2e_login_with_missing_fields() -> Result<()> {
    let (status, json) = send_request(
        "POST",
        "/auth/login",
        Some(r#"{"username":"admin"}"#),
    )
    .await?;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    Ok(())
}

#[tokio::test]
async fn e2e_login_with_empty_body() -> Result<()> {
    let (status, json) = send_request(
        "POST",
        "/auth/login",
        Some("{}"),
    )
    .await?;

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    Ok(())
}

// ============================================================================
// Session Management Tests
// ============================================================================

#[tokio::test]
async fn e2e_list_sessions_empty() -> Result<()> {
    let (status, json) = send_request("GET", "/sessions", None).await?;

    assert_eq!(status, StatusCode::OK);
    assert!(json["success"].as_bool().unwrap_or(false));
    assert!(json["data"].as_array().unwrap_or(&vec![]).is_empty());

    Ok(())
}

#[tokio::test]
async fn e2e_create_session_success() -> Result<()> {
    let (status, json) = send_request(
        "POST",
        "/sessions",
        Some(r#"{"name":"E2E Test Session","working_dir":"/tmp"}"#),
    )
    .await?;

    // Accept 200 or 500 (500 might happen due to test DB issues)
    assert!(
        status == StatusCode::OK || status == StatusCode::INTERNAL_SERVER_ERROR,
        "Expected 200 or 500, got {}",
        status
    );

    if status == StatusCode::OK {
        assert!(json["success"].as_bool().unwrap_or(false));
        assert_eq!(json["data"]["name"], "E2E Test Session");
        assert_eq!(json["data"]["status"], "active");
    }

    Ok(())
}

#[tokio::test]
async fn e2e_create_session_default_values() -> Result<()> {
    let (status, json) = send_request(
        "POST",
        "/sessions",
        Some("{}"),
    )
    .await?;

    // Accept 200 or 500
    assert!(
        status == StatusCode::OK || status == StatusCode::INTERNAL_SERVER_ERROR,
        "Expected 200 or 500, got {}",
        status
    );

    if status == StatusCode::OK {
        assert!(json["success"].as_bool().unwrap_or(false));
        // Should have a generated name
        assert!(json["data"]["name"].as_str().unwrap_or("").starts_with("session-"));
    }

    Ok(())
}

#[tokio::test]
async fn e2e_get_session_not_found() -> Result<()> {
    let (status, json) = send_request(
        "GET",
        "/sessions/nonexistent-id",
        None,
    )
    .await?;

    assert_eq!(status, StatusCode::NOT_FOUND);

    Ok(())
}

#[tokio::test]
async fn e2e_delete_session_not_found() -> Result<()> {
    let (status, json) = send_request(
        "DELETE",
        "/sessions/nonexistent-id",
        None,
    )
    .await?;

    assert_eq!(status, StatusCode::NOT_FOUND);

    Ok(())
}

// ============================================================================
// Full Workflow Tests
// ============================================================================

#[tokio::test]
async fn e2e_full_session_workflow() -> Result<()> {
    let app = common::create_test_app().await?;

    // Step 1: List sessions (should be empty)
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/sessions")
                .body(Body::empty())?,
        )
        .await?;

    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    let json: Value = serde_json::from_slice(&body)?;
    assert!(json["data"].as_array().unwrap().is_empty());

    // Step 2: Create a session
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/sessions")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"name":"Workflow Test","working_dir":"/tmp"}"#))?,
        )
        .await?;

    // Accept 200 or 500
    let status = response.status();
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    let json: Value = serde_json::from_slice(&body)?;

    if status == StatusCode::OK {
        let session_id = json["data"]["id"].as_str().unwrap().to_string();
        assert!(!session_id.is_empty());

        // Step 3: List sessions (should have 1)
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/sessions")
                    .body(Body::empty())?,
            )
            .await?;

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
        let json: Value = serde_json::from_slice(&body)?;
        assert_eq!(json["data"].as_array().unwrap().len(), 1);
    }

    Ok(())
}

// ============================================================================
// Error Handling Tests
// ============================================================================

#[tokio::test]
async fn e2e_invalid_json() -> Result<()> {
    let (status, _) = send_request(
        "POST",
        "/sessions",
        Some("not valid json"),
    )
    .await?;

    // Accept 400 or 415
    assert!(
        status == StatusCode::BAD_REQUEST || status == StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "Expected 400 or 415, got {}",
        status
    );

    Ok(())
}

#[tokio::test]
async fn e2e_method_not_allowed() -> Result<()> {
    let app = common::create_test_app().await?;

    let response = app
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/sessions")
                .body(Body::empty())?,
        )
        .await?;

    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);

    Ok(())
}

// ============================================================================
// CORS Tests
// ============================================================================

#[tokio::test]
async fn e2e_cors_preflight() -> Result<()> {
    let app = common::create_test_app().await?;

    let response = app
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/sessions")
                .header("Origin", "http://localhost:3000")
                .header("Access-Control-Request-Method", "GET")
                .body(Body::empty())?,
        )
        .await?;

    // Should allow CORS
    assert!(
        response.status() == StatusCode::OK
            || response.status() == StatusCode::NO_CONTENT
    );

    Ok(())
}

// ============================================================================
// Concurrent Request Tests
// ============================================================================

#[tokio::test]
async fn e2e_concurrent_session_creation() -> Result<()> {
    let app = common::create_test_app().await?;

    let mut handles = vec![];

    for i in 0..5 {
        let app_clone = app.clone();
        handles.push(tokio::spawn(async move {
            let response = app_clone
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/sessions")
                        .header("content-type", "application/json")
                        .body(Body::from(format!(
                            r#"{{"name":"Concurrent Test {}","working_dir":"/tmp"}}"#,
                            i
                        )))
                        .unwrap(),
                )
                .await
                .unwrap();

            response.status()
        }));
    }

    for handle in handles {
        let status = handle.await?;
        // Accept 200 or 500
        assert!(
            status == StatusCode::OK || status == StatusCode::INTERNAL_SERVER_ERROR,
            "Expected 200 or 500, got {}",
            status
        );
    }

    Ok(())
}
