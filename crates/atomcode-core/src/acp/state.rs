//! Per-session state structures used by [`super::AcpServer`].
//!
//! Kept separate from `mod.rs` so the protocol dispatch surface stays
//! focused on RPC routing rather than book-keeping types.

use serde_json::Value;
use std::collections::{HashMap, HashSet};

use crate::agent::AgentHandle;

use super::protocol::PlanEntry;

pub(super) const DEFAULT_MODE_ID: &str = "default";
pub(super) const PLAN_MODE_ID: &str = "plan";
pub(super) const AUTO_MODE_ID: &str = "auto";
pub(super) const ACCEPT_EDITS_MODE_ID: &str = "accept-edits";
pub(super) const BYPASS_MODE_ID: &str = "bypass-permissions";
pub(super) const LEGACY_CODE_MODE_ID: &str = "code";

/// Controls how ApprovalNeeded events are handled based on the current mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ApprovePolicy {
    Interactive,
    ApproveAll,
    ApproveEditsOnly,
}

pub(super) fn is_edit_tool(name: &str) -> bool {
    matches!(
        name,
        "edit_file" | "search_replace" | "write_file" | "create_file"
    )
}

/// Metadata cached per in-flight tool call.
pub(super) struct ToolCallMeta {
    pub(super) name: String,
    pub(super) input: Value,
}

/// ACP server lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ServerState {
    /// Waiting for `initialize` request.
    Created,
    /// `initialize` succeeded; ready for `session/new`.
    Ready,
    /// A session is active (agent loop is running).
    Active,
    /// `session/close` received; shutting down.
    Shutdown,
}

/// Active session bookkeeping (one per process).
pub(super) struct ActiveSession {
    pub(super) session_id: String,
    pub(super) handle: AgentHandle,
    /// The rpc_id of the in-flight `session/prompt` request.
    /// Stored when prompt is received, consumed when TurnComplete arrives.
    pub(super) pending_prompt_id: Option<Value>,
    /// The rpc_id of the in-flight `session/request_permission` we sent to
    /// the client. Stored when ApprovalNeeded is dispatched, consumed when
    /// the client responds.
    pub(super) pending_permission_id: Option<Value>,
    /// Counter for agent→client request ids.
    pub(super) next_request_id: u64,
    /// Whether the first prompt has been sent (used to inject change_title instruction).
    pub(super) first_prompt_sent: bool,
    /// Tool call IDs for change_title — suppressed from UI.
    pub(super) hidden_tool_calls: HashSet<String>,
    /// ACP plan entries mirrored from AtomCode's lightweight `todo` tool.
    pub(super) todo_plan_entries: Vec<PlanEntry>,
    pub(super) next_todo_plan_id: usize,
    /// Cached tool call metadata for locations lookup on result/output events.
    pub(super) tool_call_meta: HashMap<String, ToolCallMeta>,
    /// Permission auto-approval policy based on current mode.
    pub(super) approve_policy: ApprovePolicy,
    /// Cumulative token usage for /cost command.
    pub(super) total_prompt_tokens: usize,
    pub(super) total_completion_tokens: usize,
    /// Fire-and-forget tasks owned by this session (currently: change_title).
    /// Aborted on `Drop` so a hung MCP call does not outlive the session.
    pub(super) background_tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl ActiveSession {
    pub(super) fn alloc_request_id(&mut self) -> Value {
        let id = self.next_request_id;
        self.next_request_id += 1;
        Value::Number(id.into())
    }

    /// Record the rpc id of an in-flight `session/prompt`. Warns if a
    /// previous prompt was still pending — that means the client sent a
    /// new prompt without waiting for the prior turn to complete, which
    /// the protocol forbids.
    pub(super) fn set_pending_prompt(&mut self, id: Value) {
        if self.pending_prompt_id.is_some() {
            eprintln!(
                "[acp] warning: pending_prompt_id overwritten — client sent \
                 session/prompt before previous turn completed"
            );
        }
        self.pending_prompt_id = Some(id);
    }

    /// Record the rpc id of an in-flight `session/request_permission`.
    /// Warns if one is already pending — the agent should be blocked
    /// awaiting the prior response, so a second ApprovalNeeded indicates
    /// either a missed response or an agent-side bug.
    pub(super) fn set_pending_permission(&mut self, id: Value) {
        if self.pending_permission_id.is_some() {
            eprintln!(
                "[acp] warning: pending_permission_id overwritten — agent \
                 emitted ApprovalNeeded while a prior permission was in flight"
            );
        }
        self.pending_permission_id = Some(id);
    }
}

impl Drop for ActiveSession {
    fn drop(&mut self) {
        for task in self.background_tasks.drain(..) {
            task.abort();
        }
    }
}
