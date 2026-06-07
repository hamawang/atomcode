//! `dispatch_agent` — model-invocable tool that spawns a role-specialized
//! sub-agent in an isolated context and returns its conclusion.
//!
//! The model calls it with `{role, task, context?}`. We resolve the role
//! (built-in or `.atomcode/agents/*.md`), strip `dispatch_agent` from the
//! sub-agent's tool set (recursion depth = 1), and run it via
//! `sub_agent_runner::run_one` on the current provider/config. The parent tool
//! registry is taken from `ctx.tool_registry` (back-filled by the AgentLoop),
//! which is what breaks the registry circular dependency.

use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use crate::agent::roles::load_roles;
use crate::agent::sub_agent_runner::{run_one, SubAgentSpec};
use crate::config::Config;
use crate::provider::{create_provider, unavailable_provider, LlmProvider};
use crate::tool::{Tool, ToolContext, ToolDef, ToolResult};

/// Tool that dispatches a sub-agent. Holds a config snapshot so it can build a
/// provider at call time; the parent tool set comes from `ctx.tool_registry`.
pub struct DispatchAgentTool {
    pub config: Config,
}

#[derive(Deserialize)]
struct DispatchArgs {
    role: String,
    task: String,
    #[serde(default)]
    context: Option<String>,
}

impl DispatchAgentTool {
    fn build_provider(&self) -> Arc<dyn LlmProvider> {
        match self.config.providers.get(&self.config.default_provider) {
            Some(pc) => match create_provider(pc) {
                Ok(p) => Arc::from(p),
                Err(e) => Arc::from(unavailable_provider(format!("provider init failed: {e:#}"))),
            },
            None => Arc::from(unavailable_provider(
                "no provider configured for dispatch_agent".to_string(),
            )),
        }
    }
}

/// Locate the agents-home directory for custom role files.
fn agents_home() -> PathBuf {
    std::env::var("ATOMCODE_HOME")
        .ok()
        .map(PathBuf::from)
        .or_else(|| std::env::var("HOME").ok().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[async_trait]
impl Tool for DispatchAgentTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "dispatch_agent",
            description: "Dispatch a specialized sub-agent to complete a focused subtask in an \
                isolated context, and return its conclusion. Roles: explorer (read-only code \
                exploration), reviewer (read-only review), planner (read-only planning), coder \
                (read-write implementation), plus any custom role under .atomcode/agents/. \
                Use for parallel exploration, independent review, or planning. You may call it \
                multiple times in one turn to run sub-agents concurrently. The sub-agent CANNOT \
                dispatch further sub-agents."
                .to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "role": {
                        "type": "string",
                        "description": "explorer | reviewer | planner | coder | <custom role name>"
                    },
                    "task": {
                        "type": "string",
                        "description": "The concrete subtask for the sub-agent."
                    },
                    "context": {
                        "type": "string",
                        "description": "Optional background, constraints, or relevant file paths."
                    }
                },
                "required": ["role", "task"]
            }),
        }
    }

    fn approval(&self, _args: &str) -> crate::tool::ApprovalRequirement {
        // Dispatching only spawns a sub-agent; the sub-agent enforces its own
        // role-derived tool permissions, so the dispatch itself is safe.
        crate::tool::ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> anyhow::Result<ToolResult> {
        let call_id = ctx.current_call_id.clone().unwrap_or_default();
        let fail = |msg: String| ToolResult {
            call_id: call_id.clone(),
            output: msg,
            success: false,
        };

        let a: DispatchArgs = match serde_json::from_str(args) {
            Ok(a) => a,
            Err(e) => return Ok(fail(format!("invalid dispatch_agent args: {e}"))),
        };

        // Project dir (for .atomcode/agents) + working dir for the sub-agent.
        let project = ctx
            .working_dir
            .try_read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| PathBuf::from("."));

        let roles = load_roles(&agents_home(), &project);
        let Some(role) = roles.get(&a.role).cloned() else {
            let mut available: Vec<&str> = roles.keys().map(|s| s.as_str()).collect();
            available.sort_unstable();
            return Ok(fail(format!(
                "unknown role '{}'. available: {}",
                a.role,
                available.join(", ")
            )));
        };

        // Recursion depth = 1: a sub-agent never gets dispatch_agent.
        let mut allowed = role.allowed_tools.clone();
        allowed.retain(|t| t != "dispatch_agent");

        let Some(parent_tools) = ctx.tool_registry.clone() else {
            return Ok(fail(
                "dispatch_agent unavailable: tool registry not wired into ToolContext".to_string(),
            ));
        };

        let user_message = match a.context {
            Some(c) if !c.trim().is_empty() => format!("## Task\n{}\n\n## Context\n{}", a.task, c),
            _ => format!("## Task\n{}", a.task),
        };

        let spec = SubAgentSpec {
            system_prompt: role.system_prompt.clone(),
            user_message,
            allowed_tools: allowed,
            max_turns: 12,
        };

        let provider = self.build_provider();
        // MVP: sub-agent runs silently (no UI event forwarding). Cancellation
        // still propagates: if the parent turn is cancelled, this future is
        // dropped and the sub-agent's TurnRunner children die via kill_on_drop.
        let cancel = CancellationToken::new();

        let outcome = run_one(
            spec,
            provider,
            parent_tools,
            &self.config,
            &project,
            None,
            cancel,
        )
        .await;

        let status = if outcome.success { "success" } else { "failed" };
        let conclusion = if outcome.text.trim().is_empty() {
            "(no textual conclusion)"
        } else {
            outcome.text.trim()
        };
        let mut output = format!(
            "[dispatch_agent: role={}]\n任务: {}\n状态: {} ({} turn)\n结论:\n{}",
            a.role, a.task, status, outcome.turns_used, conclusion
        );
        if let Some(err) = &outcome.error {
            output.push_str(&format!("\n错误: {err}"));
        }

        Ok(ToolResult {
            call_id,
            output,
            success: outcome.success,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool() -> DispatchAgentTool {
        DispatchAgentTool {
            config: Config::default(),
        }
    }

    #[test]
    fn definition_exposes_role_and_task() {
        let d = tool().definition();
        assert_eq!(d.name, "dispatch_agent");
        let req = d.parameters["required"].as_array().expect("required array");
        assert!(req.iter().any(|v| v == "role"), "role must be required");
        assert!(req.iter().any(|v| v == "task"), "task must be required");
    }

    #[test]
    fn approval_is_auto_approve() {
        assert!(matches!(
            tool().approval("{}"),
            crate::tool::ApprovalRequirement::AutoApprove
        ));
    }
}
