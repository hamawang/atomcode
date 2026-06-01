//! atomcode-review — review-time AI pipeline.
//!
//! Houses the Plan → Main → Relocate pipeline used by the daemon's `/review`
//! endpoint. This crate is intentionally separate from `atomcode-core` so the
//! generic agent loop and CLI/TUI paths are not affected by review-specific
//! changes. See `plan.md` in `gitcode-assist-service` for the design rationale.
//!
//! Current scope: the **Main** phase runs against the caller's default LLM
//! provider with a minimal review prompt. Plan / Relocate / skill / tool
//! integration land in later steps (S2, S3, S4).

use atomcode_core::config::Config;
use atomcode_core::conversation::message::{Message, Role};
use atomcode_core::provider::{self};
use atomcode_core::stream::StreamEvent;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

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

/// Minimal Main-phase system prompt. Intentionally short and language-agnostic.
/// Per-language and per-rule customisation arrives via skills in S2, not by
/// growing this string. Tweaks here should remain neutral defaults that work
/// without any caller-provided context.
const MAIN_SYSTEM_PROMPT: &str = "You are an experienced code reviewer. Review the following unified diff and call out issues: bugs, security risks, performance problems, maintainability concerns. Be concise and concrete. Cite file:line where applicable. Skip cosmetic nits.";

/// Run the review pipeline and emit events on `event_tx`. Returns when the
/// pipeline finishes (success or fatal error already reported via `Error`
/// event). The caller is responsible for forwarding events to the SSE stream
/// and detecting receiver disconnection.
///
/// Current behaviour: a single Main phase that streams the LLM's free-form
/// review text. Phases other than `main` in `req.phases` are silently ignored
/// — they will be implemented in S3 (relocate) and S4 (plan).
pub async fn run_review(
    req: ReviewRequest,
    event_tx: mpsc::UnboundedSender<ReviewEvent>,
) -> anyhow::Result<()> {
    let start = std::time::Instant::now();

    let config_path = Config::default_path();
    let config = Config::load(&config_path)?;
    let provider_name = req
        .provider
        .clone()
        .unwrap_or_else(|| config.default_provider.clone());
    let provider_config = config
        .providers
        .get(&provider_name)
        .ok_or_else(|| anyhow::anyhow!("Provider '{}' not found", provider_name))?;
    let llm = provider::create_provider(provider_config)?;

    let user_prompt = format!(
        "Review this unified diff for run {}:\n\n```diff\n{}\n```",
        req.run_id, req.diff
    );
    let messages = vec![
        Message::new(Role::System, MAIN_SYSTEM_PROMPT),
        Message::new(Role::User, user_prompt),
    ];

    let _ = event_tx.send(ReviewEvent::PhaseStart {
        phase: "main".into(),
    });

    let mut accumulated = String::new();
    let mut stream = llm.chat_stream(&messages, None)?;
    while let Some(event) = stream.next().await {
        match event {
            Ok(StreamEvent::Delta(s)) => {
                accumulated.push_str(&s);
                if event_tx
                    .send(ReviewEvent::PhaseToken { delta: s })
                    .is_err()
                {
                    // Receiver dropped (client disconnected). Bail without
                    // trying to emit further events.
                    return Ok(());
                }
            }
            Ok(StreamEvent::Done { .. }) => break,
            Ok(StreamEvent::Error(msg)) => {
                let _ = event_tx.send(ReviewEvent::Error {
                    code: "provider".into(),
                    message: msg,
                });
                return Ok(());
            }
            // Reasoning / ThinkingBlock / ToolCall* / Usage / Warning are
            // ignored in S1. We surface only the final text. Reasoning-only
            // providers will still produce a Delta stream because the runner
            // promotes Reasoning → Delta when content is empty (see
            // provider/mod.rs notes on REASONING_PLACEHOLDER).
            Ok(_) => {}
            Err(e) => {
                let _ = event_tx.send(ReviewEvent::Error {
                    code: "stream".into(),
                    message: e.to_string(),
                });
                return Ok(());
            }
        }
    }

    let _ = event_tx.send(ReviewEvent::PhaseDone {
        phase: "main".into(),
        output: accumulated,
    });
    let _ = event_tx.send(ReviewEvent::Done {
        duration_ms: start.elapsed().as_millis() as u64,
    });
    Ok(())
}
