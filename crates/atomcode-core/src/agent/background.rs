//! Background agent — runs a task in an isolated context.

use std::sync::Arc;

use anyhow::Result;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::conversation::Conversation;
use crate::provider::LlmProvider;
use crate::tool::{ToolContext, ToolRegistry};
use crate::turn::event::TurnResult;
use crate::turn::permission::{AutoPermissionDecider, AutoPermissionMode};
use crate::turn::runner::TurnRunner;

use super::AgentEvent;

/// Maximum turns for a background task.
const MAX_BACKGROUND_TURNS: usize = 10;

/// Run a background task with an independent conversation and turn runner.
pub async fn run_background_task(
    task: &str,
    provider: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    context: ToolContext,
    config: Config,
) -> Result<AgentEvent> {
    let ctx = context.isolate().await;
    let permission = Box::new(AutoPermissionDecider::new(AutoPermissionMode::AcceptEdits));

    let mut runner = TurnRunner {
        provider,
        tools,
        context: ctx,
        config,
        permission,
        recently_edited_files: Vec::new(),
        settings: None,
        recent_calls: Vec::new(),
        file_read_counts: std::collections::HashMap::new(),
    };

    let mut conversation = Conversation::new();
    conversation.add_user_message(task);

    let system_prompt = "You are a background agent. Complete the task autonomously.\n\
         You can read and edit files. You CANNOT run bash commands.\n\
         Be concise. Report what you changed when done.";

    let cancel = CancellationToken::new();
    let (event_tx, _event_rx) = mpsc::unbounded_channel();
    let mut turns = 0usize;
    let mut last_text = String::new();

    for _ in 0..MAX_BACKGROUND_TURNS {
        let result = runner
            .run(&mut conversation, system_prompt, &event_tx, cancel.clone())
            .await;

        turns += 1;

        match result {
            TurnResult::Responded { text, .. } => {
                last_text = text;
                break; // Text only = done
            }
            TurnResult::UsedTools { text, .. } => {
                if let Some(t) = text {
                    last_text = t;
                }
                // Continue to next turn
            }
            TurnResult::Failed(e) => {
                return Ok(AgentEvent::BackgroundComplete {
                    summary: format!("Error: {}", e),
                    files_edited: runner.recently_edited_files.clone(),
                    turns,
                    success: false,
                });
            }
            TurnResult::Cancelled => {
                return Ok(AgentEvent::BackgroundComplete {
                    summary: "Cancelled.".to_string(),
                    files_edited: runner.recently_edited_files.clone(),
                    turns,
                    success: false,
                });
            }
        }
    }

    // Truncate summary safely at char boundary
    let summary = if last_text.len() > 500 {
        let mut boundary = 497;
        while boundary > 0 && !last_text.is_char_boundary(boundary) {
            boundary -= 1;
        }
        format!("{}...", &last_text[..boundary])
    } else if last_text.is_empty() {
        "Task completed (no summary text).".to_string()
    } else {
        last_text
    };

    Ok(AgentEvent::BackgroundComplete {
        summary,
        files_edited: runner.recently_edited_files,
        turns,
        success: true,
    })
}
