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

use std::path::PathBuf;

use atomcode_core::config::Config;
use atomcode_core::conversation::message::{Message, Role};
use atomcode_core::provider::{self};
use atomcode_core::stream::StreamEvent;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

pub mod skill_loader;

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

/// Minimal Main-phase baseline system prompt. Intentionally short and
/// language-agnostic. Per-language and per-rule customisation arrives via
/// review skills (S2) and is appended below this baseline by
/// [`build_system_prompt`]; tweaks here should remain neutral defaults
/// that work without any caller-provided context.
const MAIN_SYSTEM_PROMPT: &str = "You are an experienced code reviewer. Review the following unified diff and call out issues: bugs, security risks, performance problems, maintainability concerns. Be concise and concrete. Cite file:line where applicable. Skip cosmetic nits.";

/// Compose the Main-phase system prompt by appending any project-supplied
/// review-skill templates after the baseline. Skills are joined with a
/// labelled separator so the model can tell where the project rules begin
/// and which skill produced which block; when no skills apply the prompt
/// is byte-identical to [`MAIN_SYSTEM_PROMPT`].
fn build_system_prompt(skills: &[skill_loader::LoadedSkill]) -> String {
    if skills.is_empty() {
        return MAIN_SYSTEM_PROMPT.to_string();
    }
    let mut out = String::with_capacity(MAIN_SYSTEM_PROMPT.len() + 256);
    out.push_str(MAIN_SYSTEM_PROMPT);
    out.push_str("\n\n== Project review rules ==\n");
    for sk in skills {
        out.push_str(&format!("\n--- skill: {} ---\n", sk.name));
        out.push_str(sk.template.trim_end());
        out.push('\n');
    }
    out
}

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

    // Resolve project-supplied review skills (S2). `skill_search_dirs` is
    // empty when the caller opts out; in that case `load_review_skills`
    // returns an empty vec and the system prompt is the bare baseline.
    let skill_dirs: Vec<PathBuf> = req
        .skill_search_dirs
        .iter()
        .map(PathBuf::from)
        .collect();
    let changed_files = skill_loader::extract_changed_files(&req.diff);
    let session_id_str = req.session_id.as_deref().unwrap_or("");
    let loaded_skills = skill_loader::load_review_skills(
        &skill_dirs,
        &req.skills,
        &changed_files,
        session_id_str,
    );

    let system_prompt = build_system_prompt(&loaded_skills);
    let user_prompt = format!(
        "Review this unified diff for run {}:\n\n```diff\n{}\n```",
        req.run_id, req.diff
    );
    let messages = vec![
        Message::new(Role::System, system_prompt),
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
