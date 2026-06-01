//! `/review` and `/review/stop` HTTP handlers.
//!
//! Thin wrappers around `atomcode_review::run_review`. Mirrors `api_codingplan.rs`
//! in style. Intentionally separate from `/chat` (`chat_stream` in main.rs) so
//! the generic agent loop remains untouched.

use axum::{
    response::sse::{Event, KeepAlive, Sse},
    response::IntoResponse,
    Json,
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tokio_stream::wrappers::UnboundedReceiverStream;
use tokio_stream::StreamExt;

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
///
/// The pipeline runs on a spawned task; events flow back through an unbounded
/// mpsc channel that is bridged to the SSE response stream. The pipeline
/// detects channel-receiver drop (client disconnect) and stops emitting,
/// matching `chat_stream`'s shutdown behaviour.
pub(crate) async fn review_stream(Json(req): Json<ReviewRequest>) -> impl IntoResponse {
    let (tx, rx) = mpsc::unbounded_channel::<ReviewEvent>();

    let tx_for_error = tx.clone();
    tokio::spawn(async move {
        if let Err(e) = run_review(req, tx).await {
            let _ = tx_for_error.send(ReviewEvent::Error {
                code: "internal".into(),
                message: e.to_string(),
            });
        }
    });

    let sse_events = UnboundedReceiverStream::new(rx).map(|ev| {
        let json = serde_json::to_string(&ev).unwrap_or_default();
        Ok::<_, std::convert::Infallible>(Event::default().data(json))
    });

    Sse::new(sse_events).keep_alive(KeepAlive::new().text("ping"))
}

/// POST /review/stop — cancel an in-flight review. Returns OK unconditionally
/// for now; real cancel-token tracking lands when we wire up session-id-based
/// task registry (matches `chat_tasks` in main.rs).
pub(crate) async fn stop(Json(req): Json<ReviewStopRequest>) -> impl IntoResponse {
    Json(ReviewStopResponse {
        success: true,
        message: format!(
            "Review session {} stop accepted (cancel-token wiring is pending)",
            req.session_id
        ),
    })
}
