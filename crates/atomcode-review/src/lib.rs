//! atomcode-review — review-time AI pipeline.
//!
//! Houses the Plan → Main → Relocate pipeline used by the daemon's `/review`
//! endpoint. This crate is intentionally separate from `atomcode-core` so the
//! generic agent loop and CLI/TUI paths are not affected by review-specific
//! changes. See `plan.md` in `gitcode-assist-service` for the design rationale.
//!
//! Current scope: Plan (JSON triage hint), Main (free-form review with
//! optional skill+plan injection), Relocate (extract findings as
//! line-verified JSON). Caller chooses any subset via `phases`; phase
//! order is fixed (Plan → Main → Relocate). Unknown phase names are
//! silently ignored.

use std::path::PathBuf;
use std::pin::Pin;

use atomcode_core::config::Config;
use atomcode_core::conversation::message::{Message, Role};
use atomcode_core::provider::{self, LlmProvider};
use atomcode_core::stream::StreamEvent;
use futures::Stream;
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

/// Plan-phase system prompt. Asks the model to scan the diff and emit a
/// compact JSON list of files with risk levels and focus points — the
/// downstream Main phase then receives this as a hint so it concentrates
/// its budget on the high-risk areas instead of treating every file
/// equally. The prompt is deliberately short (≤ 60 lines of output) so
/// the Plan call stays cheap. See plan.md §3.1 for the rationale and the
/// open-code-review PLAN_TASK precedent.
const PLAN_SYSTEM_PROMPT: &str = r#"You triage a unified diff for code review.

Read the diff and output a JSON object with this shape:
{
  "files": [
    {"path": "<path>", "risk_level": "low|medium|high", "focus_points": ["<short hint>", ...]}
  ]
}

Rules:
- Include every distinct file in the diff.
- focus_points lists 1-3 short topics for that file (security, nil checks, leaks, perf, etc). Empty array is OK for low-risk renames/formatting-only changes.
- risk_level reflects review priority, not severity ceiling.
- Output JSON ONLY — no fences, no prose, no commentary. The single object must be parseable as JSON."#;

/// Relocate-phase system prompt. The model receives the diff plus the Main
/// phase's free-form output and emits one JSON object per line (JSONL). It
/// must verify each line citation against the diff and drop findings it
/// cannot reliably tie to a diff line — better to lose a finding than to
/// post a comment on the wrong line. The strict "JSONL only, no prose"
/// instruction matches the relocator pattern from open-code-review's
/// RE_LOCATION_TASK (see plan.md §3.4 for the original rationale).
const RELOCATE_SYSTEM_PROMPT: &str = r#"You verify the line numbers in a free-form code review and convert it to structured findings.

For every distinct issue mentioned in the review, output ONE JSON object on its own line with these fields:
  - file: string, path of the file (must match a +++ b/<path> entry in the diff)
  - line: integer, 1-based line number IN THE NEW (post-change) file where the issue applies
  - severity: one of "info", "warning", "error"
  - message: short description of the issue (≤ 240 chars)
  - suggestion: optional string with replacement code; omit the field entirely when none

Rules:
- Verify every `line` against the diff's hunk headers (`@@ -a,b +c,d @@`). If a finding cannot be reliably tied to a specific new-file line, OMIT it. Do not guess.
- Output JSONL only: one JSON object per line, separated by `\n`. No prose, no headers, no fences, no commentary.
- Severity guidance: `error` for crashes / data loss / security; `warning` for likely bugs or perf issues; `info` for style / minor.
- Keep findings deduplicated. If the review mentions the same issue twice, emit one finding."#;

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
/// Phase order is fixed (Plan → Main → Relocate); presence in `req.phases`
/// only acts as a gate. Unknown phase names are silently ignored. Plan is
/// not implemented yet (S4) and is skipped if requested.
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

    let want_plan = req.phases.iter().any(|p| p == "plan");
    let want_main = req.phases.iter().any(|p| p == "main");
    let want_relocate = req.phases.iter().any(|p| p == "relocate");

    let mut plan_output = String::new();
    if want_plan {
        plan_output = run_plan_phase(&req, &*llm, &event_tx).await?;
        // Empty plan output means the receiver dropped or the provider
        // surfaced an Error event. Either way we stop; Main without a
        // working channel can't progress.
        if plan_output.is_empty() {
            return Ok(());
        }
    }

    let mut main_output = String::new();
    if want_main {
        main_output =
            run_main_phase(&req, &*llm, &loaded_skills, &plan_output, &event_tx).await?;
        // run_main_phase returns Ok("") when the receiver was dropped or a
        // fatal Error event was already sent; we stop here in either case
        // so we don't try to relocate against an empty string.
        if main_output.is_empty() {
            return Ok(());
        }
    }

    if want_relocate {
        run_relocate_phase(&req, &*llm, &main_output, &event_tx).await?;
    }

    let _ = event_tx.send(ReviewEvent::Done {
        duration_ms: start.elapsed().as_millis() as u64,
    });
    Ok(())
}

/// Run the Plan phase: emit a compact JSON triage of the diff. Tokens are
/// not forwarded to the SSE consumer (the Plan output is not user-facing
/// text); the structured JSON is delivered once on `phase_done` so the
/// Main phase and any caller-side telemetry can consume it together.
async fn run_plan_phase(
    req: &ReviewRequest,
    llm: &dyn LlmProvider,
    event_tx: &mpsc::UnboundedSender<ReviewEvent>,
) -> anyhow::Result<String> {
    let user_prompt = format!(
        "Triage this unified diff for run {}:\n\n```diff\n{}\n```\n\nOutput the JSON object now.",
        req.run_id, req.diff
    );
    let messages = vec![
        Message::new(Role::System, PLAN_SYSTEM_PROMPT),
        Message::new(Role::User, user_prompt),
    ];

    let _ = event_tx.send(ReviewEvent::PhaseStart {
        phase: "plan".into(),
    });

    let stream = llm.chat_stream(&messages, None)?;
    let output = match drain_text_stream(stream, event_tx, /*emit_tokens=*/ false).await {
        DrainResult::Text(s) => s,
        DrainResult::Aborted => return Ok(String::new()),
    };

    let _ = event_tx.send(ReviewEvent::PhaseDone {
        phase: "plan".into(),
        output: output.clone(),
    });
    Ok(output)
}

/// Run the Main phase against the resolved provider. Returns the accumulated
/// review text; an empty return signals the pipeline should stop without
/// emitting further phases (client disconnect or provider error already
/// surfaced via the event channel).
///
/// When `plan_output` is non-empty it is injected ahead of the diff as a
/// triage hint so the model spends its budget on the flagged files. Empty
/// `plan_output` keeps the prompt identical to the pre-Plan behaviour.
async fn run_main_phase(
    req: &ReviewRequest,
    llm: &dyn LlmProvider,
    skills: &[skill_loader::LoadedSkill],
    plan_output: &str,
    event_tx: &mpsc::UnboundedSender<ReviewEvent>,
) -> anyhow::Result<String> {
    let system_prompt = build_system_prompt(skills);
    let user_prompt = if plan_output.trim().is_empty() {
        format!(
            "Review this unified diff for run {}:\n\n```diff\n{}\n```",
            req.run_id, req.diff
        )
    } else {
        format!(
            "Review this unified diff for run {}. A triage pass produced this risk hint — use it to focus your attention, but don't be limited by it:\n\nTRIAGE:\n```json\n{}\n```\n\nDIFF:\n```diff\n{}\n```",
            req.run_id,
            plan_output.trim(),
            req.diff
        )
    };
    let messages = vec![
        Message::new(Role::System, system_prompt),
        Message::new(Role::User, user_prompt),
    ];

    let _ = event_tx.send(ReviewEvent::PhaseStart {
        phase: "main".into(),
    });

    let stream = llm.chat_stream(&messages, None)?;
    let output = match drain_text_stream(stream, event_tx, /*emit_tokens=*/ true).await {
        DrainResult::Text(s) => s,
        DrainResult::Aborted => return Ok(String::new()),
    };

    let _ = event_tx.send(ReviewEvent::PhaseDone {
        phase: "main".into(),
        output: output.clone(),
    });
    Ok(output)
}

/// Run the Relocate phase: take the Main phase's text and the original diff,
/// ask the model to emit one JSON finding per line, parse each line and
/// forward valid ones as `ReviewFinding` events. Invalid JSON lines are
/// silently skipped — the model occasionally wraps output in fences despite
/// the prompt, and we'd rather lose one finding than abort the whole phase.
async fn run_relocate_phase(
    req: &ReviewRequest,
    llm: &dyn LlmProvider,
    main_output: &str,
    event_tx: &mpsc::UnboundedSender<ReviewEvent>,
) -> anyhow::Result<()> {
    let user_prompt = format!(
        "DIFF:\n```diff\n{}\n```\n\nREVIEW:\n{}\n\nEmit JSONL findings now.",
        req.diff, main_output
    );
    let messages = vec![
        Message::new(Role::System, RELOCATE_SYSTEM_PROMPT),
        Message::new(Role::User, user_prompt),
    ];

    let _ = event_tx.send(ReviewEvent::PhaseStart {
        phase: "relocate".into(),
    });

    let stream = llm.chat_stream(&messages, None)?;
    // Relocate output is not user-facing text; suppress per-token forwarding
    // so the SSE consumer doesn't see partial JSON fragments. The structured
    // findings come out via ReviewFinding events after parsing.
    let raw = match drain_text_stream(stream, event_tx, /*emit_tokens=*/ false).await {
        DrainResult::Text(s) => s,
        DrainResult::Aborted => return Ok(()),
    };

    let mut findings = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(ev) = parse_finding_line(trimmed) {
            if event_tx.send(ev).is_err() {
                return Ok(());
            }
            findings += 1;
        }
    }

    let _ = event_tx.send(ReviewEvent::PhaseDone {
        phase: "relocate".into(),
        output: format!("{} findings", findings),
    });
    Ok(())
}

enum DrainResult {
    Text(String),
    Aborted,
}

/// Consume an LLM chat stream into a single string. When `emit_tokens` is
/// true, every text delta is also forwarded to the caller as a
/// `PhaseToken` event so the SSE consumer sees the response stream live.
/// A provider error becomes a forwarded `Error` event and an `Aborted`
/// return; a receiver drop also returns `Aborted` so the caller can stop
/// the pipeline cleanly.
async fn drain_text_stream(
    mut stream: Pin<Box<dyn Stream<Item = anyhow::Result<StreamEvent>> + Send>>,
    event_tx: &mpsc::UnboundedSender<ReviewEvent>,
    emit_tokens: bool,
) -> DrainResult {
    let mut accumulated = String::new();
    while let Some(event) = stream.next().await {
        match event {
            Ok(StreamEvent::Delta(s)) => {
                accumulated.push_str(&s);
                if emit_tokens {
                    if event_tx
                        .send(ReviewEvent::PhaseToken { delta: s })
                        .is_err()
                    {
                        return DrainResult::Aborted;
                    }
                }
            }
            Ok(StreamEvent::Done { .. }) => break,
            Ok(StreamEvent::Error(msg)) => {
                let _ = event_tx.send(ReviewEvent::Error {
                    code: "provider".into(),
                    message: msg,
                });
                return DrainResult::Aborted;
            }
            // Reasoning / ThinkingBlock / ToolCall* / Usage / Warning are
            // ignored. We surface only the final text. Reasoning-only
            // providers will still produce a Delta stream because the
            // runner promotes Reasoning → Delta when content is empty
            // (see provider/mod.rs notes on REASONING_PLACEHOLDER).
            Ok(_) => {}
            Err(e) => {
                let _ = event_tx.send(ReviewEvent::Error {
                    code: "stream".into(),
                    message: e.to_string(),
                });
                return DrainResult::Aborted;
            }
        }
    }
    DrainResult::Text(accumulated)
}

/// Parse one line of relocate output into a `ReviewFinding` event. The
/// model is instructed to emit pure JSONL but occasionally wraps blocks in
/// ```json fences; we tolerate that by stripping a leading fence and code
/// fence-only lines. Anything that doesn't deserialise is dropped.
fn parse_finding_line(line: &str) -> Option<ReviewEvent> {
    let trimmed = line.trim();
    // Drop common fence noise.
    if trimmed.starts_with("```") || trimmed == "json" {
        return None;
    }
    let parsed: ParsedFinding = serde_json::from_str(trimmed).ok()?;
    if parsed.file.is_empty() || parsed.line == 0 {
        return None;
    }
    Some(ReviewEvent::ReviewFinding {
        file: parsed.file,
        line: parsed.line,
        severity: parsed.severity.unwrap_or_else(|| "info".into()),
        message: parsed.message.unwrap_or_default(),
        suggestion: parsed.suggestion,
    })
}

/// Mirrors the JSON shape the relocate prompt asks the model to emit. Each
/// field stays `Option` (except file/line which are required) so a missing
/// optional doesn't fail the whole line.
#[derive(Debug, Deserialize)]
struct ParsedFinding {
    file: String,
    line: u32,
    severity: Option<String>,
    message: Option<String>,
    suggestion: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_finding_line_happy() {
        let line = r#"{"file":"svc.go","line":12,"severity":"error","message":"nil deref","suggestion":"if err != nil {...}"}"#;
        let ev = parse_finding_line(line).expect("must parse");
        match ev {
            ReviewEvent::ReviewFinding {
                file,
                line,
                severity,
                message,
                suggestion,
            } => {
                assert_eq!(file, "svc.go");
                assert_eq!(line, 12);
                assert_eq!(severity, "error");
                assert_eq!(message, "nil deref");
                assert_eq!(suggestion.as_deref(), Some("if err != nil {...}"));
            }
            _ => panic!("wrong variant"),
        }
    }

    #[test]
    fn parse_finding_line_minimal_fields() {
        let line = r#"{"file":"a.go","line":1}"#;
        let ev = parse_finding_line(line).expect("must parse");
        match ev {
            ReviewEvent::ReviewFinding {
                severity,
                suggestion,
                ..
            } => {
                assert_eq!(severity, "info");
                assert!(suggestion.is_none());
            }
            _ => panic!(),
        }
    }

    #[test]
    fn parse_finding_line_rejects_zero_line() {
        let line = r#"{"file":"a.go","line":0,"severity":"info"}"#;
        assert!(parse_finding_line(line).is_none());
    }

    #[test]
    fn parse_finding_line_rejects_empty_file() {
        let line = r#"{"file":"","line":3}"#;
        assert!(parse_finding_line(line).is_none());
    }

    #[test]
    fn parse_finding_line_ignores_code_fence() {
        assert!(parse_finding_line("```json").is_none());
        assert!(parse_finding_line("```").is_none());
        assert!(parse_finding_line("json").is_none());
    }
}
