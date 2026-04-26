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

#[allow(dead_code)]
fn reload_should_clear_conversation(
    old_name: &str,
    old_type: Option<&str>,
    new_name: &str,
    new_type: Option<&str>,
) -> bool {
    match (old_type, new_type) {
        (Some(a), Some(b)) => a != b,
        _ => old_name != new_name,
    }
}

#[allow(dead_code)]
fn is_context_overflow_error(e: &str) -> bool {
    e.contains("context length")
        || e.contains("context_length_exceeded")
        || e.contains("maximum context")
        || e.contains("prompt is too long")
        || e.contains("reduce the length")
}

#[allow(dead_code)]
fn is_rate_limited_error(e: &str) -> bool {
    e.contains("429") || e.contains("rate") || e.contains("Too Many")
}

#[allow(dead_code)]
fn is_auth_error(e: &str) -> bool {
    e.contains("401 ")
        || e.contains("403 ")
        || e.contains("Unauthorized")
        || e.contains("Forbidden")
        || e.contains("invalid_api_key")
        || e.contains("incorrect_api_key")
}

#[allow(dead_code)]
fn should_show_raw_api_error() -> bool {
    !matches!(
        std::env::var("ATOMCODE_SHOW_RAW_API_ERROR").as_deref(),
        Ok("0") | Ok("false") | Ok("FALSE") | Ok("no") | Ok("NO")
    )
}

#[allow(dead_code)]
fn public_error_reason(e: &str) -> &'static str {
    if is_context_overflow_error(e) {
        "上下文过长"
    } else if is_auth_error(e) {
        "认证失败或无权限"
    } else if is_rate_limited_error(e) {
        "请求过于频繁或额度已用尽"
    } else if e.contains("Stream timeout") || e.contains("no event for") {
        "模型响应超时"
    } else if e.contains("Connection failed")
        || e.contains("dns")
        || e.contains("TLS")
        || e.contains("certificate")
        || e.contains("connect")
    {
        "网络连接失败"
    } else if e.contains("500")
        || e.contains("502")
        || e.contains("503")
        || e.contains("504")
        || e.contains("Internal Server Error")
        || e.contains("Bad Gateway")
        || e.contains("Service Unavailable")
        || e.contains("Gateway Timeout")
    {
        "上游服务暂时不可用"
    } else if e.contains("400") {
        "请求参数无效"
    } else {
        "请求失败"
    }
}

#[allow(dead_code)]
fn public_error_message(e: &str) -> String {
    if should_show_raw_api_error() {
        return e.to_string();
    }

    match public_error_reason(e) {
        "上下文过长" => {
            "请求超过了模型上下文长度限制。请减少附加内容或缩短会话历史后重试。".to_string()
        }
        "认证失败或无权限" => {
            "认证失败或当前账号无权限访问该模型。请检查 API Key 和提供方权限配置。".to_string()
        }
        "请求过于频繁或额度已用尽" => {
            "请求过于频繁，或当前额度已用尽。请稍后再试。".to_string()
        }
        "模型响应超时" => "模型响应超时，请稍后重试。".to_string(),
        "网络连接失败" => "连接模型服务失败，请检查网络后重试。".to_string(),
        "上游服务暂时不可用" => "模型服务暂时不可用，请稍后重试。".to_string(),
        "请求参数无效" => "请求被模型服务拒绝，请调整输入后重试。".to_string(),
        _ => e.to_string(),
    }
}
