use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::conversation::Conversation;
use crate::provider::LlmProvider;
use crate::skill::SkillRegistry;
use crate::tool::{PermissionDecision, PermissionStore, ToolCall, ToolRegistry};
use crate::turn::datalog::DatalogWriter;
use crate::turn::runner::TurnRunner;

use super::subtask_driver::SubtaskDriver;

#[derive(Debug)]
pub enum AgentCommand {
    SendMessage(String),
    Cancel,
    ApproveTool,
    ApproveToolAlways,
    DenyTool,
    ReloadConfig(crate::config::Config),
    ChangeDir(String),
    AppendInput(String),
    ClearConversation,
    SetMessages(Vec<crate::conversation::message::Message>),
    SetPlanMode(bool),
    Compact { prompt: Option<String> },
    Background { task: String },
    RefreshContextStats,
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnStopReason {
    Natural,
    TurnLimit,
    StepLimit,
    Cancelled,
    Error,
}

impl TurnStopReason {
    pub fn as_tag(&self) -> &'static str {
        match self {
            TurnStopReason::Natural => "natural",
            TurnStopReason::TurnLimit => "turn_limit",
            TurnStopReason::StepLimit => "step_limit",
            TurnStopReason::Cancelled => "cancelled",
            TurnStopReason::Error => "error",
        }
    }
}

#[derive(Debug, Clone)]
pub enum AgentEvent {
    TextDelta(String),
    ToolCallStreaming { name: String, hint: String },
    ToolCallStarted {
        id: String,
        name: String,
        arguments: String,
    },
    ToolCallResult {
        call_id: String,
        name: String,
        output: String,
        success: bool,
        duration: Duration,
    },
    ApprovalNeeded {
        tool_name: String,
        reason: String,
        call: ToolCall,
    },
    TokenUsage(crate::stream::TokenUsage),
    PhaseChange(AgentPhase),
    TurnComplete {
        duration: Duration,
        total_tokens: usize,
        turn_count: usize,
        tool_call_count: usize,
        stop_reason: TurnStopReason,
        messages: Vec<crate::conversation::message::Message>,
    },
    TurnCancelled {
        messages: Vec<crate::conversation::message::Message>,
    },
    Error(String),
    SubAgentProgress { file: String, status: String },
    BackgroundComplete {
        summary: String,
        files_edited: Vec<String>,
        turns: usize,
        success: bool,
    },
    WorkingDirChanged(PathBuf),
    ContextStats {
        system_tokens: usize,
        sent_tokens: usize,
        dropped_tokens: usize,
        working_set_tokens: usize,
        total_messages: usize,
        tool_defs_tokens: usize,
        cold_zone_tokens: usize,
        ctx_window: usize,
        ctx_name: String,
        system_prompt: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum AgentPhase {
    Idle,
    Thinking,
    CallingTool(String),
    WaitingApproval,
}

#[derive(Default)]
pub(crate) struct DisciplineState {
    pub consecutive_reads: usize,
    pub stagnant_turns: usize,
    pub last_known_files: usize,
    pub targeted_read_count: usize,
    pub last_targeted_reads: usize,
    pub verify_injected: bool,
    pub model_produced_text: bool,
    pub silent_tool_rounds: usize,
    pub is_negative_feedback: bool,
    pub recent_calls: Vec<(String, u64)>,
    pub build_fail_count: usize,
    pub file_read_counts: std::collections::HashMap<(String, u64), usize>,
    pub last_reflection_at_tool_count: usize,
    pub scouting_count: usize,
    pub api_confirmed_working: bool,
    pub consecutive_edits_file: Option<String>,
    pub consecutive_edits_count: usize,
    pub sleep_count: usize,
    pub consecutive_verify_count: usize,
    pub recent_errors: Vec<String>,
    pub executed_cmds: std::collections::HashMap<String, usize>,
    pub category_fail_streak: std::collections::HashMap<String, usize>,
    pub last_bash_cmd: String,
    pub last_diagnosed_error: String,
}

pub struct AgentLoop {
    pub conversation: Conversation,
    pub tool_registry: std::sync::Arc<ToolRegistry>,
    pub turn_runner: TurnRunner,
    pub permission_store: std::sync::Arc<std::sync::RwLock<PermissionStore>>,
    pub config: Config,
    pub ctx: std::sync::Arc<dyn crate::ctx::CtxBuilder>,
    pub env_snapshot: crate::ctx::EnvSnapshot,

    pub phase: AgentPhase,
    pub turn_tokens: usize,
    pub total_tokens: usize,
    pub turn_start: Option<Instant>,

    pub(crate) tool_call_count: usize,
    pub(crate) turn_count: usize,
    pub(crate) max_turns: Option<usize>,
    pub(crate) retry_count: usize,

    pub(crate) approval_req_rx: mpsc::UnboundedReceiver<crate::turn::permission::ApprovalRequest>,
    pub(crate) approval_resp_tx: mpsc::UnboundedSender<PermissionDecision>,
    pub(crate) last_approval_request: Option<crate::turn::permission::ApprovalRequest>,

    pub(crate) cancel_token: CancellationToken,
    pub(crate) indexer_cancel: CancellationToken,
    pub(crate) background_running: std::sync::Arc<AtomicBool>,
    pub(crate) discipline_state: DisciplineState,

    pub(crate) files_read_this_turn: Vec<String>,
    pub(crate) files_edited_this_turn: Vec<String>,
    pub(crate) current_task: String,
    pub(crate) current_tool_name: String,

    pub last_checkpoint: Option<String>,
    pub(crate) active_file: Option<PathBuf>,
    pub(crate) pending_input: Option<String>,
    pub(crate) session_files: std::collections::HashMap<String, PathBuf>,
    pub(crate) planning_phase: bool,
    pub(crate) diagnosis_read_only_turns: usize,
    pub plan_mode: bool,
    pub(crate) subtask_driver: SubtaskDriver,
    pub(crate) plan_text: Option<String>,

    #[allow(dead_code)]
    pub(crate) completion_grace: bool,
    #[allow(dead_code)]
    pub(crate) last_turn_tools_all_success: bool,

    pub(crate) skill_registry: std::sync::Arc<std::sync::RwLock<SkillRegistry>>,
    pub(crate) reindex_tx: Option<mpsc::UnboundedSender<PathBuf>>,
    pub(crate) datalog: DatalogWriter,

    pub(crate) cmd_rx: mpsc::UnboundedReceiver<AgentCommand>,
    pub(crate) event_tx: mpsc::UnboundedSender<AgentEvent>,
}

pub struct AgentHandle {
    pub cmd_tx: mpsc::UnboundedSender<AgentCommand>,
    pub event_rx: mpsc::UnboundedReceiver<AgentEvent>,
    pub tool_registry: std::sync::Arc<ToolRegistry>,
}
