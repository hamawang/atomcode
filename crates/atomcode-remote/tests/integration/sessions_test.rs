use anyhow::Result;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use crate::common;

#[tokio::test]
async fn test_list_sessions_empty() -> Result<()> {
    let app = common::create_test_app().await?;

    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/sessions")
                .body(Body::empty())?,
        )
        .await?;

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    let json: serde_json::Value = serde_json::from_slice(&body)?;

    assert!(json["success"].as_bool().unwrap());
    assert!(json["data"].as_array().unwrap().is_empty());

    Ok(())
}

#[tokio::test]
async fn test_create_session() -> Result<()> {
    let app = common::create_test_app().await?;

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/sessions")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({
                        "name": "Test Session",
                        "working_dir": "/tmp"
                    })
                    .to_string(),
                ))?,
        )
        .await?;

    assert_eq!(response.status(), StatusCode::OK);

    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await?;
    let json: serde_json::Value = serde_json::from_slice(&body)?;

    assert!(json["success"].as_bool().unwrap());
    assert_eq!(json["data"]["name"], "Test Session");
    assert_eq!(json["data"]["status"], "active");

    Ok(())
}

#[tokio::test]
async fn test_get_session_not_found() -> Result<()> {
    let app = common::create_test_app().await?;

    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/sessions/nonexistent")
                .body(Body::empty())?,
        )
        .await?;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    Ok(())
}

#[tokio::test]
async fn test_delete_session_not_found() -> Result<()> {
    let app = common::create_test_app().await?;

    let response = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/sessions/nonexistent")
                .body(Body::empty())?,
        )
        .await?;

    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    Ok(())
}
