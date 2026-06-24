//! Generic single sub-agent runner — role-agnostic.
//!
//! Unlike `parallel_edit::SubAgentTask::execute` (which is hard-wired for the
//! "edit exactly one file" job: edit-centric system prompt, edit-only tool
//! whitelist, hallucination/budget signals keyed on edits, success == "made an
//! edit"), this runner is driven entirely by a caller-supplied [`SubAgentSpec`]
//! (system prompt + user message + tool whitelist). Completion is the model's
//! textual `Responded` turn (or the turn cap); success is "ran without error".
//!
//! It reuses the parent's verified primitives: the same `TurnRunner`
//! construction, `for_provider` ctx strategy, `BypassAll` auto-permission, and
//! `run_turn_with_retry` (one in-loop retry for stream-timeout-class failures).
//! Used by the `dispatch_agent` tool so the model can spawn explorer/reviewer/
//! planner/coder sub-agents whose conclusions flow back into the main turn.

use std::path::Path;
use std::sync::Arc;

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::conversation::Conversation;
use crate::provider::LlmProvider;
use crate::tool::{ToolContext, ToolRegistry};
use crate::turn::event::{TurnEvent, TurnResult};
use crate::turn::permission::{AutoPermissionDecider, AutoPermissionMode};
use crate::turn::runner::TurnRunner;

use super::parallel_edit::run_turn_with_retry;

/// What to run: prompt, message, tool whitelist, turn budget. Filled by the
/// caller (`dispatch_agent` builds it from the chosen role).
pub struct SubAgentSpec {
    pub system_prompt: String,
    pub user_message: String,
    /// Tool names the sub-agent may use. Empty = inherit the full parent set.
    pub allowed_tools: Vec<String>,
    pub max_turns: usize,
}

/// Result of one sub-agent run.
pub struct SubAgentOutcome {
    /// The model's last textual output (its conclusion). May be empty if the
    /// run hit the turn cap without a final `Responded`.
    pub text: String,
    pub turns_used: usize,
    pub success: bool,
    /// Present when the run ended on a provider error / cancellation.
    pub error: Option<String>,
}

/// Build a child registry containing only `allowed` tools from `parent`.
/// Mirrors `parallel_edit::filter_tools_for_subagent` but keyed on an explicit
/// name list instead of a hard-coded edit whitelist.
async fn select_tools(parent: &ToolRegistry, allowed: &[String]) -> ToolRegistry {
    let filtered = ToolRegistry::new();
    for (name, tool) in parent.iter().await {
        if allowed.iter().any(|a| a == &name) {
            filtered.register_arc(name, tool).await;
        }
    }
    filtered
}

/// Run one isolated sub-agent to completion and return its conclusion.
///
/// `event_tx`: when `Some`, `TurnEvent`s emitted by the runner are forwarded
/// (the caller can surface sub-agent progress in the UI); when `None` they are
/// drained silently. `cancel`: cancelling it stops the loop promptly.
pub async fn run_one(
    spec: SubAgentSpec,
    provider: Arc<dyn LlmProvider>,
    parent_tools: Arc<ToolRegistry>,
    config: &Config,
    working_dir: &Path,
    event_tx: Option<mpsc::UnboundedSender<TurnEvent>>,
    cancel: CancellationToken,
) -> SubAgentOutcome {
    let mut conversation = Conversation::new();
    conversation.add_user_message(&spec.user_message);

    let tool_ctx = ToolContext::new(working_dir.to_path_buf());
    let permission = Box::new(AutoPermissionDecider::new(AutoPermissionMode::BypassAll));

    // Same ctx strategy the parent AgentLoop uses; synthetic 128K fallback when
    // the provider name isn't in the config (matches parallel_edit / AgentLoop).
    let build_ctx = match config.providers.get(&config.default_provider) {
        Some(pc) => crate::ctx::for_provider(pc),
        None => crate::ctx::for_provider(&crate::config::provider::ProviderConfig {
            provider_type: String::new(),
            api_key: None,
            model: String::new(),
            base_url: None,
            system_prompt: None,
            user_agent: None,
            context_window: 128_000,
            max_tokens: None,
            thinking_type: None,
            thinking_keep: None,
            reasoning_history: None,
            reasoning_effort: None,
            thinking_enabled: None,
            thinking_budget: None,
            skip_tls_verify: false,
            ephemeral: true,
        }),
    };

    let tools = if spec.allowed_tools.is_empty() {
        parent_tools
    } else {
        Arc::new(select_tools(&parent_tools, &spec.allowed_tools).await)
    };

    let mut runner = TurnRunner {
        provider,
        tools,
        context: tool_ctx,
        config: config.clone(),
        ctx: build_ctx,
        permission,
        hook_engine: std::sync::Arc::new(crate::hook::HookEngine::new()),
        recently_edited_files: Vec::new(),
        loop_guard: Default::default(),
        current_turn_number: 0,
    };

    let (local_tx, mut local_rx) = mpsc::unbounded_channel::<TurnEvent>();
    let cap = spec.max_turns.max(1);
    let mut last_text = String::new();
    let mut turns_used = 0usize;
    let mut error: Option<String> = None;

    for turn in 0..cap {
        if cancel.is_cancelled() {
            error = Some("cancelled".to_string());
            break;
        }

        let (result, _timeouts) = run_turn_with_retry(
            &mut runner,
            &mut conversation,
            &spec.system_prompt,
            &local_tx,
            cancel.clone(),
            1, // one in-loop retry for stream-timeout class
        )
        .await;
        turns_used = turn + 1;

        // Forward (or drop) any UI events the runner emitted this turn.
        while let Ok(ev) = local_rx.try_recv() {
            if let Some(tx) = &event_tx {
                let _ = tx.send(ev);
            }
        }

        match result {
            // Model produced a final textual answer → done.
            TurnResult::Responded { text, .. } => {
                last_text = text;
                break;
            }
            // Model used tools this turn → keep going.
            TurnResult::UsedTools { text, .. } => {
                if let Some(t) = text {
                    last_text = t;
                }
            }
            TurnResult::Failed(e) => {
                error = Some(e);
                break;
            }
            TurnResult::Cancelled => {
                error = Some("cancelled".to_string());
                break;
            }
        }
    }

    SubAgentOutcome {
        success: error.is_none(),
        text: last_text,
        turns_used,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::{StreamEvent, TokenUsage};
    use anyhow::Result as AnyResult;
    use async_trait::async_trait;
    use futures::{stream, Stream};
    use std::pin::Pin;

    /// Minimal mock provider: one text-only response, then Done.
    struct MockProvider {
        text: String,
    }

    #[async_trait]
    impl crate::provider::LlmProvider for MockProvider {
        fn chat_stream(
            &self,
            _messages: &[crate::conversation::message::Message],
            _tools: Option<&[crate::tool::ToolDef]>,
        ) -> AnyResult<Pin<Box<dyn Stream<Item = AnyResult<StreamEvent>> + Send>>> {
            let events: Vec<AnyResult<StreamEvent>> = vec![
                Ok(StreamEvent::Delta(self.text.clone())),
                Ok(StreamEvent::Usage(TokenUsage {
                    prompt_tokens: 10,
                    completion_tokens: 5,
                    cached_tokens: 0,
                })),
                Ok(StreamEvent::Done { truncated: false }),
            ];
            Ok(Box::pin(stream::iter(events)))
        }

        fn model_name(&self) -> &str {
            "mock-model"
        }
    }

    #[tokio::test]
    async fn run_one_returns_model_conclusion() {
        let provider: Arc<dyn crate::provider::LlmProvider> = Arc::new(MockProvider {
            text: "explorer found: foo in a.rs".to_string(),
        });
        let tools = Arc::new(ToolRegistry::new());
        let config = crate::config::Config::default();
        let tmp = tempfile::tempdir().unwrap();
        let spec = SubAgentSpec {
            system_prompt: "You are explorer.".to_string(),
            user_message: "find foo".to_string(),
            allowed_tools: vec![],
            max_turns: 4,
        };

        let outcome = run_one(
            spec,
            provider,
            tools,
            &config,
            tmp.path(),
            None,
            CancellationToken::new(),
        )
        .await;

        assert!(
            outcome.success,
            "should succeed, error: {:?}",
            outcome.error
        );
        assert!(
            outcome.text.contains("explorer found"),
            "conclusion text: {}",
            outcome.text
        );
        assert_eq!(outcome.turns_used, 1, "single Responded turn");
    }

    #[tokio::test]
    async fn select_tools_keeps_only_allowed() {
        let mut parent = ToolRegistry::new();
        parent.register_sync(Box::new(crate::tool::read::ReadFileTool));
        parent.register_sync(Box::new(crate::tool::bash::BashTool));
        parent.register_sync(Box::new(crate::tool::grep::GrepTool));

        let filtered = select_tools(&parent, &["read_file".to_string(), "grep".to_string()]).await;

        let names: Vec<String> = filtered.iter().await.map(|(n, _)| n).collect();
        assert!(names.contains(&"read_file".to_string()));
        assert!(names.contains(&"grep".to_string()));
        assert!(
            !names.contains(&"bash".to_string()),
            "bash must be filtered out"
        );
    }

    #[tokio::test]
    async fn select_tools_empty_allowed_yields_empty_registry() {
        let mut parent = ToolRegistry::new();
        parent.register_sync(Box::new(crate::tool::read::ReadFileTool));
        let filtered = select_tools(&parent, &[]).await;
        let names: Vec<String> = filtered.iter().await.map(|(n, _)| n).collect();
        // `select_tools` with an empty list keeps nothing; run_one treats the
        // empty-allowed case specially (inherits parent) BEFORE calling this.
        assert!(names.is_empty());
    }
}
