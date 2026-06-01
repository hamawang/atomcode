//! atomcode-review — review-time AI pipeline.
//!
//! Houses the Plan → Main → Relocate pipeline used by the daemon's `/review`
//! endpoint. This crate is intentionally separate from `atomcode-core` so the
//! generic agent loop and CLI/TUI paths are not affected by review-specific
//! changes. See `plan.md` in `gitcode-assist-service` for the design rationale.
//!
//! S1 milestone: public types defined; `run_review` is a placeholder that
//! returns a single `Done` event. Real pipeline lands in later S1 steps.

use serde::{Deserialize, Serialize};

/// Request schema for `POST /review`. Mirrors the contract documented in
/// `plan.md` §3. Fields with `serde(default)` are optional from the caller's
/// perspective; their defaults are part of the contract, not implementation
/// details.
#[derive(Debug, Clone, Deserialize)]
pub struct ReviewRequest {
    pub diff: String,
    pub working_dir: String,
    #[serde(default)]
    pub skill_search_dirs: Vec<String>,
    #[serde(default)]
    pub skills: Vec<String>,
    #[serde(default)]
    pub allowed_tools: Vec<String>,
    #[serde(default = "default_phases")]
    pub phases: Vec<String>,
    #[serde(default = "default_per_file_concurrency")]
    pub per_file_concurrency: u32,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
    pub run_id: String,
}

fn default_phases() -> Vec<String> {
    vec!["main".into()]
}

fn default_per_file_concurrency() -> u32 {
    1
}

/// SSE event types emitted by `run_review`. Matches the schema in `plan.md` §3.2.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReviewEvent {
    PhaseStart {
        phase: String,
    },
    PhaseToken {
        delta: String,
    },
    PhaseDone {
        phase: String,
        output: String,
    },
    ReviewFinding {
        file: String,
        line: u32,
        severity: String,
        message: String,
        suggestion: Option<String>,
    },
    Error {
        code: String,
        message: String,
    },
    Done {
        duration_ms: u64,
    },
}

/// S1 skeleton entry point. Returns a single `Done` event so the daemon can
/// stream-serialise it and validate end-to-end wiring. Real Plan/Main/Relocate
/// orchestration replaces this body.
pub async fn run_review(_req: ReviewRequest) -> anyhow::Result<Vec<ReviewEvent>> {
    Ok(vec![ReviewEvent::Done { duration_ms: 0 }])
}
