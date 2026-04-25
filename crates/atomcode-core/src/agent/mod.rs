//! The AgentLoop — a standalone agent that processes user messages,
//! calls LLM providers, executes tools, and communicates with the UI
//! via channels. Decoupled from any TUI concerns.

pub mod git_checkpoint;
// pub mod knowledge; // removed: low-value cross-session memory, see git history
pub mod sub_agent;
pub mod subtask_driver;
// task_classifier removed — replaced by state-based decisions in handle_send_message.
// pub mod task_classifier;

pub mod types;
mod construction;
mod diagnose;
mod discipline;
pub mod execute;
pub(crate) mod helpers;
mod loop_impl;
mod turn_loop;
mod prompt;
mod services;
mod tool_dispatch;
mod verify;

// Re-export public types from submodules for convenience
pub use types::{AgentCommand, AgentEvent, AgentHandle, AgentLoop, AgentPhase, TurnStopReason};
pub(crate) use types::DisciplineState;
pub(crate) use helpers::{
    build_post_compress_state, extract_contract, extract_file_instruction,
    find_build_command, find_file_recursive, is_auth_error, is_context_overflow_error,
    is_rate_limited_error, public_error_message, public_error_reason,
    reload_should_clear_conversation, short_path,
};

use std::path::PathBuf;
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::conversation::Conversation;
use crate::provider::LlmProvider;
use crate::skill::SkillRegistry;
use crate::tool::use_skill::UseSkillTool;
use crate::tool::{PermissionDecision, PermissionStore, ToolCall, ToolContext, ToolRegistry};
use crate::turn::event::{TurnEvent, TurnResult};
use crate::turn::runner::TurnRunner;
