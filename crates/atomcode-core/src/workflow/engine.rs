//! Workflow 执行引擎。
//!
//! 负责按序执行 [`WorkflowDef`] 里的 steps，将 inputs/outputs 插值到命令字符串中，
//! 并把 command/agent step 委托给 `tool_registry` 里的 `bash`/`dispatch_agent` 工具。
//! Prompt/Skill step 委托给 `sub_agent_runner::run_one`（Task 8 实现）。

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use tokio_util::sync::CancellationToken;

use crate::agent::sub_agent_runner::{run_one, SubAgentSpec};
use crate::config::Config;
use crate::provider::{create_provider, unavailable_provider, LlmProvider};
use crate::skill::SkillRegistry;
use crate::tool::ToolContext;
use crate::workflow::{
    OnFail, StepKind, StepStatus, WorkflowContext, WorkflowDef, WorkflowResult,
};
use crate::workflow::interp::interpolate;

/// prompt/skill step 只允许只读工具，防止 workflow 隐式改写文件。
const PROMPT_STEP_ALLOWED_TOOLS: &[&str] = &["read_file", "grep", "glob", "list_directory"];
/// 单步 prompt 用于查询/摘要，4 轮足够；上限避免死循环。
const PROMPT_STEP_MAX_TURNS: usize = 4;

/// Workflow 执行引擎。
pub struct WorkflowEngine {
    config: Config,
    skills: Option<Arc<RwLock<SkillRegistry>>>,
}

impl WorkflowEngine {
    pub fn new(config: Config, skills: Arc<RwLock<SkillRegistry>>) -> Self {
        Self { config, skills: Some(skills) }
    }

    #[cfg(test)]
    pub fn new_for_test() -> Self {
        Self {
            config: Config::default(),
            skills: None,
        }
    }

    /// 执行一个 workflow 定义。
    ///
    /// - 先校验必填 inputs，缺失则立即返回失败。
    /// - 按顺序执行每个 step，按 `on_fail` 决定 stop/continue。
    /// - `event_tx` 预留给 Task 8 的 TurnEvent 流式输出，目前忽略。
    pub async fn run(
        &self,
        def: &WorkflowDef,
        inputs: HashMap<String, String>,
        tool_ctx: &ToolContext,
        _event_tx: Option<&tokio::sync::mpsc::UnboundedSender<crate::turn::event::TurnEvent>>,
    ) -> WorkflowResult {
        // ── 1. 构建插值上下文 ───────────────────────────────────────────────
        let mut ctx = WorkflowContext {
            inputs,
            outputs: HashMap::new(),
        };

        // ── 2. 绑定 inputs：补默认值，校验必填 ──────────────────────────────
        for input_def in &def.inputs {
            if !ctx.inputs.contains_key(&input_def.name) {
                if let Some(d) = &input_def.default {
                    ctx.inputs.insert(input_def.name.clone(), d.clone());
                } else if input_def.required {
                    // 必填缺失，立即失败，不执行任何步骤
                    return WorkflowResult {
                        steps: vec![(
                            input_def.name.clone(),
                            StepStatus::Failed(format!("缺少必填输入: {}", input_def.name)),
                        )],
                        success: false,
                    };
                }
            }
        }

        // ── 3. 顺序执行 steps ──────────────────────────────────────────────
        let mut results: Vec<(String, StepStatus)> = Vec::new();
        let mut workflow_success = true;

        for step in &def.steps {
            let status = self.execute_step(step, &ctx, tool_ctx).await;
            let failed = status.is_failed();

            ctx.outputs.insert(step.id.clone(), status.clone());
            results.push((step.id.clone(), status));

            if failed {
                match step.on_fail {
                    OnFail::Stop | OnFail::Retry(_) => {
                        workflow_success = false;
                        break;
                    }
                    OnFail::Continue => {
                        workflow_success = false;
                        // 继续执行剩余 steps
                    }
                }
            }
        }

        WorkflowResult {
            steps: results,
            success: workflow_success,
        }
    }

    /// 执行单个 step，返回 [`StepStatus`]。
    async fn execute_step(
        &self,
        step: &crate::workflow::StepDef,
        ctx: &WorkflowContext,
        tool_ctx: &ToolContext,
    ) -> StepStatus {
        match &step.kind {
            StepKind::Command { cmd } => {
                // 插值命令字符串
                let rendered = match interpolate(cmd, ctx) {
                    Ok(s) => s,
                    Err(e) => return StepStatus::Failed(format!("插值错误: {e}")),
                };
                let args = serde_json::json!({ "command": rendered });
                self.call_tool(tool_ctx, "bash", args).await
            }

            StepKind::Agent { role, task, context } => {
                // 插值 task / context，真实委托给 dispatch_agent 工具
                let task = match interpolate(task, ctx) {
                    Ok(s) => s,
                    Err(e) => return StepStatus::Failed(format!("插值错误: {e}")),
                };
                let mut args = serde_json::json!({ "role": role, "task": task });
                if let Some(c) = context {
                    match interpolate(c, ctx) {
                        Ok(s) => args["context"] = serde_json::json!(s),
                        Err(e) => return StepStatus::Failed(format!("插值错误: {e}")),
                    }
                }
                self.call_tool(tool_ctx, "dispatch_agent", args).await
            }

            StepKind::Prompt { text } => {
                let text = match interpolate(text, ctx) {
                    Ok(s) => s,
                    Err(e) => return StepStatus::Failed(format!("插值错误: {e}")),
                };
                self.run_inline(&text, tool_ctx).await
            }

            StepKind::Skill { name, args } => {
                let expanded = match self.expand_skill(name, args, ctx) {
                    Ok(s) => s,
                    Err(e) => return StepStatus::Failed(e),
                };
                self.run_inline(&expanded, tool_ctx).await
            }
        }
    }

    /// 经 `tool_ctx.tool_registry` 运行时查找并调用工具。
    ///
    /// - registry 未接线或工具缺失 → `Failed`。
    /// - 工具 `success` → `Ok(output)`，否则 `Failed(output)`。
    async fn call_tool(
        &self,
        tool_ctx: &ToolContext,
        name: &str,
        args: serde_json::Value,
    ) -> StepStatus {
        let registry = match &tool_ctx.tool_registry {
            Some(r) => r.clone(),
            None => return StepStatus::Failed(format!("tool_registry 未接线，无法调用 {name}")),
        };
        let tool = match registry.get(name).await {
            Some(t) => t,
            None => return StepStatus::Failed(format!("工具不可用: {name}")),
        };
        match tool.execute(&args.to_string(), tool_ctx).await {
            Ok(r) if r.success => StepStatus::Ok(r.output),
            Ok(r) => StepStatus::Failed(r.output),
            Err(e) => StepStatus::Failed(format!("{name} 执行错误: {e}")),
        }
    }

    /// 用一次受限子 agent 执行内联指令（prompt/skill 共用）。
    async fn run_inline(&self, message: &str, tool_ctx: &ToolContext) -> StepStatus {
        let Some(parent_tools) = tool_ctx.tool_registry.clone() else {
            return StepStatus::Failed(
                "tool_registry 未接线，无法执行 prompt/skill step".to_string(),
            );
        };
        let provider = self.build_provider();
        if let Some(err) = provider.availability_error() {
            return StepStatus::Failed(format!("provider 不可用: {err}"));
        }
        let working_dir = tool_ctx.working_dir.read().await.clone();

        let spec = SubAgentSpec {
            system_prompt: "You are executing one step of a workflow. Complete the instruction \
                concisely and report the result. You are read-only unless explicitly told otherwise."
                .to_string(),
            user_message: message.to_string(),
            allowed_tools: PROMPT_STEP_ALLOWED_TOOLS
                .iter()
                .map(|s| s.to_string())
                .collect(),
            max_turns: PROMPT_STEP_MAX_TURNS,
        };
        let outcome = run_one(
            spec,
            provider,
            parent_tools,
            &self.config,
            &working_dir,
            None,
            CancellationToken::new(),
        )
        .await;

        if outcome.success {
            StepStatus::Ok(outcome.text.trim().to_string())
        } else {
            StepStatus::Failed(outcome.error.unwrap_or_else(|| "step 执行失败".into()))
        }
    }

    // TODO: 与 tool/dispatch_agent.rs::build_provider 逻辑重复，后续可抽到
    // provider::build_default_provider(config) 统一三处调用。
    fn build_provider(&self) -> Arc<dyn LlmProvider> {
        match self.config.providers.get(&self.config.default_provider) {
            Some(pc) => match create_provider(pc) {
                Ok(p) => Arc::from(p),
                Err(e) => Arc::from(unavailable_provider(format!("provider init failed: {e:#}"))),
            },
            None => Arc::from(unavailable_provider("no provider configured".to_string())),
        }
    }

    fn expand_skill(
        &self,
        name: &str,
        args: &[String],
        ctx: &WorkflowContext,
    ) -> Result<String, String> {
        let skills = self
            .skills
            .as_ref()
            .ok_or_else(|| "skill registry 未接线".to_string())?;
        let reg = skills.read().map_err(|_| "skill registry 锁中毒".to_string())?;
        let skill = reg
            .get(name)
            // skill registry 命名空间约定：松散加载的 skill 带 "skills:" 前缀
            .or_else(|| reg.get(&format!("skills:{name}")))
            .ok_or_else(|| format!("未找到 skill: {name}"))?;
        let mut joined = Vec::with_capacity(args.len());
        for a in args {
            joined.push(interpolate(a, ctx).map_err(|e| format!("插值错误: {e}"))?);
        }
        Ok(skill.expand(&joined.join(" "), ""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::{Tool, ToolContext, ToolDef, ToolResult, ToolRegistry, ApprovalRequirement};
    use crate::workflow::parser::parse_workflow;
    use async_trait::async_trait;

    /// echo 工具：把传入的 command 原样回显为 output，name 冒充 "bash"。
    struct EchoBash;
    #[async_trait]
    impl Tool for EchoBash {
        fn definition(&self) -> ToolDef {
            ToolDef { name: "bash", description: String::new(), parameters: serde_json::json!({}) }
        }
        fn approval(&self, _a: &str) -> ApprovalRequirement { ApprovalRequirement::AutoApprove }
        async fn execute(&self, args: &str, _c: &ToolContext) -> anyhow::Result<ToolResult> {
            let v: serde_json::Value = serde_json::from_str(args)?;
            let cmd = v["command"].as_str().unwrap_or("").to_string();
            Ok(ToolResult { call_id: String::new(), output: format!("ran: {cmd}"), success: true })
        }
    }

    async fn ctx_with_bash() -> ToolContext {
        let reg = ToolRegistry::new();
        reg.register(Box::new(EchoBash)).await;
        let mut ctx = ToolContext::new(std::env::temp_dir());
        ctx.tool_registry = Some(Arc::new(reg));
        ctx
    }

    #[tokio::test]
    async fn runs_sequential_commands_with_interpolation() {
        let src = r#"
name = "demo"
[[inputs]]
name = "who"
[[steps]]
id = "s1"
command = "echo ${inputs.who}"
[[steps]]
id = "s2"
command = "${s1.output}"
"#;
        let wf = parse_workflow(src).unwrap();
        let ctx = ctx_with_bash().await;
        let engine = WorkflowEngine::new_for_test();
        let mut inputs = HashMap::new();
        inputs.insert("who".into(), "world".into());
        let res = engine.run(&wf, inputs, &ctx, None).await;
        assert!(res.success);
        assert_eq!(res.steps.len(), 2);
        assert_eq!(res.steps[0].1.output(), "ran: echo world");
        assert_eq!(res.steps[1].1.output(), "ran: ran: echo world");
    }

    #[tokio::test]
    async fn default_input_is_applied_when_missing() {
        let src = r#"
name = "demo"
[[inputs]]
name = "x"
default = "fallback"
[[steps]]
id = "s1"
command = "${inputs.x}"
"#;
        let wf = parse_workflow(src).unwrap();
        let ctx = ctx_with_bash().await;
        let engine = WorkflowEngine::new_for_test();
        // 不传 x，应回退到默认值
        let res = engine.run(&wf, Default::default(), &ctx, None).await;
        assert!(res.success);
        assert_eq!(res.steps.len(), 1);
        assert_eq!(res.steps[0].1.output(), "ran: fallback");
    }

    #[tokio::test]
    async fn missing_required_input_fails_fast() {
        let src = r#"
name = "demo"
[[inputs]]
name = "req"
required = true
[[steps]]
id = "s1"
command = "echo hi"
"#;
        let wf = parse_workflow(src).unwrap();
        let ctx = ctx_with_bash().await;
        let engine = WorkflowEngine::new_for_test();
        let res = engine.run(&wf, Default::default(), &ctx, None).await;
        assert!(!res.success);
    }

    #[tokio::test]
    async fn prompt_step_without_provider_fails_gracefully() {
        let src = r#"
name = "demo"
[[steps]]
id = "think"
prompt = "say hello"
"#;
        let wf = crate::workflow::parser::parse_workflow(src).unwrap();
        let ctx = ctx_with_bash().await; // 无可用 provider 配置
        let engine = WorkflowEngine::new_for_test();
        let res = engine.run(&wf, Default::default(), &ctx, None).await;
        // 不 panic；prompt step 因 provider 不可用而 Failed，整体 success=false。
        assert!(!res.success);
        assert_eq!(res.steps.len(), 1);
        assert!(res.steps[0].1.is_failed());
    }
}
