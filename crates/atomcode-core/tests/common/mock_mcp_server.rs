//! Lightweight axum-based MCP server for integration tests.
//!
//! Why axum (not wiremock): wiremock is a stub-style mock, perfect for
//! single-shot JSON responses, but cannot stream `text/event-stream` bodies
//! or hold long-lived connections. PR-1 needs both for Streamable HTTP SSE
//! responses.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::Response,
    routing::post,
    Router,
};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// What the mock server should reply to a POST.
#[derive(Clone)]
pub enum MockResponse {
    /// Reply with `application/json` and a single JSON body.
    Json(String),
    /// Reply with `text/event-stream` and the given raw event-stream body.
    Sse(String),
    /// Reply with given status and arbitrary content-type/body.
    Custom {
        status: StatusCode,
        content_type: &'static str,
        body: String,
    },
}

/// A test mock server. Drop the handle to shut down.
pub struct MockMcpServer {
    pub addr: SocketAddr,
    pub url: String,
    /// Stores the most recent inbound request headers for assertions.
    pub last_headers: Arc<std::sync::Mutex<Option<HeaderMap>>>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    handle: Option<JoinHandle<()>>,
}

impl MockMcpServer {
    /// Start a mock server that always replies with `response`. Endpoint is `/mcp`.
    pub async fn start(response: MockResponse) -> Self {
        Self::start_with(response, None).await
    }

    /// Start with an optional `Mcp-Session-Id` header to set on the response.
    pub async fn start_with(response: MockResponse, session_id: Option<&'static str>) -> Self {
        let last_headers = Arc::new(std::sync::Mutex::new(None));
        let state = AppState {
            response,
            session_id,
            last_headers: last_headers.clone(),
        };

        let app = Router::new()
            .route("/mcp", post(handle_post))
            .with_state(state);

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind 127.0.0.1:0");
        let addr = listener.local_addr().expect("local_addr");
        let url = format!("http://{}/mcp", addr);

        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        });

        Self {
            addr,
            url,
            last_headers,
            shutdown_tx: Some(shutdown_tx),
            handle: Some(handle),
        }
    }

    pub fn last_request_headers(&self) -> Option<HeaderMap> {
        self.last_headers.lock().unwrap().clone()
    }
}

impl Drop for MockMcpServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(h) = self.handle.take() {
            h.abort();
        }
    }
}

#[derive(Clone)]
struct AppState {
    response: MockResponse,
    session_id: Option<&'static str>,
    last_headers: Arc<std::sync::Mutex<Option<HeaderMap>>>,
}

async fn handle_post(State(state): State<AppState>, headers: HeaderMap) -> Response {
    *state.last_headers.lock().unwrap() = Some(headers);

    let mut builder = Response::builder().status(StatusCode::OK);
    if let Some(sid) = state.session_id {
        builder = builder.header("Mcp-Session-Id", HeaderValue::from_static(sid));
    }

    match state.response {
        MockResponse::Json(ref body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.clone()))
            .unwrap(),
        MockResponse::Sse(ref body) => builder
            .header(header::CONTENT_TYPE, "text/event-stream")
            .body(Body::from(body.clone()))
            .unwrap(),
        MockResponse::Custom {
            status,
            content_type,
            ref body,
        } => Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, content_type)
            .body(Body::from(body.clone()))
            .unwrap(),
    }
}
