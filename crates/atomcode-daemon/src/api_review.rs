//! `/review` and `/review/stop` HTTP handlers.
//!
//! Thin wrappers around `atomcode_review::run_review`. Mirrors `api_codingplan.rs`
//! in style. Intentionally separate from `/chat` (`chat_stream` in main.rs) so
//! the generic agent loop remains untouched.
//!
//! S1 milestone: the underlying pipeline is a placeholder; this handler
//! serialises whatever `run_review` returns into the SSE stream verbatim so we
//! can validate end-to-end wiring before iterating on the pipeline itself.

use axum::{
    response::sse::{Event, KeepAlive, Sse},
    response::IntoResponse,
    Json,
};
use futures::stream;
use serde::{Deserialize, Serialize};

use atomcode_review::{run_review, ReviewEvent, ReviewRequest};

#[derive(Debug, Deserialize)]
pub(crate) struct ReviewStopRequest {
    pub session_id: String,
}

#[derive(Debug, Serialize)]
struct ReviewStopResponse {
    success: bool,
    message: String,
}

/// POST /review — run the review pipeline and stream events as SSE.
pub(crate) async fn review_stream(Json(req): Json<ReviewRequest>) -> impl IntoResponse {
    let events = run_review(req).await.unwrap_or_else(|e| {
        vec![ReviewEvent::Error {
            code: "internal".into(),
            message: e.to_string(),
        }]
    });
    let sse_events = stream::iter(events.into_iter().map(|ev| {
        let json = serde_json::to_string(&ev).unwrap_or_default();
        Ok::<_, std::convert::Infallible>(Event::default().data(json))
    }));
    Sse::new(sse_events).keep_alive(KeepAlive::new().text("ping"))
}

/// POST /review/stop — cancel an in-flight review. S1 returns OK unconditionally;
/// real cancel-token lookup lands when the streaming pipeline does.
pub(crate) async fn stop(Json(req): Json<ReviewStopRequest>) -> impl IntoResponse {
    Json(ReviewStopResponse {
        success: true,
        message: format!(
            "Review session {} stop accepted (S1 skeleton — no active session tracking yet)",
            req.session_id
        ),
    })
}
