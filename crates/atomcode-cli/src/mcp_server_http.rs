//! Streamable HTTP transport for the MCP server.
//!
//! Exposes the same [`Dispatcher`] as the stdio transport over a single
//! `POST /mcp` endpoint. The response is `application/json` by default, or a
//! single-frame `text/event-stream` when the client sends
//! `Accept: text/event-stream` (Streamable HTTP, the MUST subset of the
//! 2025-03 MCP spec). Each `initialize` response carries an `Mcp-Session-Id`
//! header.
//!
//! Auth: when `token` is `Some`, every request must carry
//! `Authorization: Bearer <token>` (parsed via daemon's `token_from_header`).
//! Loopback callers run with `token == None` (set by the caller).

use std::sync::Arc;

use anyhow::{Context, Result};
use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};

use atomcode_core::mcp::server::Dispatcher;

#[derive(Clone)]
struct HttpState {
    dispatcher: Arc<Dispatcher>,
    /// `Some` → every request must present this bearer token. `None` → no auth
    /// (loopback only; enforced by the caller).
    token: Option<String>,
    /// One session id per server process; echoed back on every response.
    session_id: String,
}

/// Build the axum router. Separated from [`serve`] so tests can drive it via
/// `tower::ServiceExt::oneshot` without binding a port.
fn build_router(state: HttpState) -> Router {
    Router::new()
        .route("/mcp", post(handle_mcp))
        .route("/healthz", get(|| async { "ok" }))
        .with_state(state)
}

/// Bind `host:port` and serve the MCP HTTP transport until the process exits.
pub async fn serve(
    dispatcher: Arc<Dispatcher>,
    host: String,
    port: u16,
    token: Option<String>,
) -> Result<()> {
    let session_id = uuid::Uuid::new_v4().to_string();
    let app = build_router(HttpState {
        dispatcher,
        token,
        session_id,
    });

    let addr = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;
    eprintln!("[mcp-server] HTTP transport listening on http://{addr}/mcp");
    axum::serve(listener, app)
        .await
        .context("mcp http server error")?;
    Ok(())
}

/// Handle one `POST /mcp` request: auth → dispatch → JSON or SSE response.
async fn handle_mcp(State(state): State<HttpState>, headers: HeaderMap, body: Bytes) -> Response {
    // 1. Auth (only when a token is configured).
    if let Some(expected) = &state.token {
        let provided = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok());
        let ok = atomcode_daemon::auth_token::token_from_header(provided)
            .map(|t| &t == expected)
            .unwrap_or(false);
        if !ok {
            return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
        }
    }

    // 2. Body → str.
    let raw = match std::str::from_utf8(&body) {
        Ok(s) => s,
        Err(_) => return (StatusCode::BAD_REQUEST, "invalid utf-8 body").into_response(),
    };

    // 3. Dispatch through the shared Dispatcher.
    let response = state.dispatcher.dispatch(raw).await;

    // 4. Notifications (no id) → 202 with empty body.
    let response = match response {
        Some(r) => r,
        None => return StatusCode::ACCEPTED.into_response(),
    };

    let payload = match serde_json::to_string(&response) {
        Ok(s) => s,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("serialize error: {e}"),
            )
                .into_response()
        }
    };

    // 5. JSON (default) or single-frame SSE (Accept: text/event-stream).
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let mut resp = if accept.contains("text/event-stream") {
        let frame = format!("event: message\ndata: {payload}\n\n");
        ([(header::CONTENT_TYPE, "text/event-stream")], frame).into_response()
    } else {
        ([(header::CONTENT_TYPE, "application/json")], payload).into_response()
    };

    if let Ok(v) = HeaderValue::from_str(&state.session_id) {
        resp.headers_mut()
            .insert(HeaderName::from_static("mcp-session-id"), v);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use atomcode_core::tool::{ToolContext, ToolRegistry};
    use axum::body::Body;
    use axum::http::Request;
    use tokio::sync::Mutex;
    use tower::ServiceExt; // oneshot

    fn test_state(token: Option<String>) -> HttpState {
        let reg = Arc::new(ToolRegistry::new());
        let ctx = Arc::new(Mutex::new(ToolContext::new(std::env::temp_dir())));
        HttpState {
            dispatcher: Arc::new(Dispatcher::new(reg, ctx)),
            token,
            session_id: "test-session".to_string(),
        }
    }

    fn req(accept: &str, auth: Option<&str>, body: &str) -> Request<Body> {
        let mut b = Request::post("/mcp").header("content-type", "application/json");
        if !accept.is_empty() {
            b = b.header("accept", accept);
        }
        if let Some(a) = auth {
            b = b.header("authorization", a);
        }
        b.body(Body::from(body.to_string())).unwrap()
    }

    #[tokio::test]
    async fn initialize_returns_200_and_session_header() {
        let app = build_router(test_state(None));
        let r = app
            .oneshot(req(
                "",
                None,
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers().get("mcp-session-id").unwrap(), "test-session");
    }

    #[tokio::test]
    async fn localhost_no_token_allows() {
        let app = build_router(test_state(None));
        let r = app
            .oneshot(req("", None, r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn token_required_rejects_missing_auth() {
        let app = build_router(test_state(Some("secret".into())));
        let r = app
            .oneshot(req("", None, r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn token_bad_rejected() {
        let app = build_router(test_state(Some("secret".into())));
        let r = app
            .oneshot(req(
                "",
                Some("Bearer wrong"),
                r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn token_correct_allows() {
        let app = build_router(test_state(Some("secret".into())));
        let r = app
            .oneshot(req(
                "",
                Some("Bearer secret"),
                r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn accept_sse_returns_event_stream() {
        let app = build_router(test_state(None));
        let r = app
            .oneshot(req(
                "text/event-stream",
                None,
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        let ct = r.headers().get("content-type").unwrap().to_str().unwrap();
        assert!(ct.contains("text/event-stream"), "content-type was {ct}");
        let body = axum::body::to_bytes(r.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8(body.to_vec()).unwrap();
        assert!(
            text.starts_with("event: message\ndata: "),
            "frame was {text}"
        );
    }

    #[tokio::test]
    async fn tools_list_over_json_empty_registry() {
        let app = build_router(test_state(None));
        let r = app
            .oneshot(req(
                "",
                None,
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK);
        let ct = r.headers().get("content-type").unwrap().to_str().unwrap();
        assert!(ct.contains("application/json"), "content-type was {ct}");
    }

    #[tokio::test]
    async fn notification_returns_202() {
        let app = build_router(test_state(None));
        let r = app
            .oneshot(req(
                "",
                None,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::ACCEPTED);
    }
}
