//! `run_workflow` — 模型可调用工具：加载并执行一个命名 workflow，返回各 step 状态汇总。

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde::Deserialize;

use crate::config::Config;
use crate::skill::SkillRegistry;
use crate::tool::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};
use crate::workflow::engine::WorkflowEngine;
use crate::workflow::loader::WorkflowRegistry;
use crate::workflow::StepStatus;

pub struct RunWorkflowTool {
    pub config: Config,
    pub skills: Arc<std::sync::RwLock<SkillRegistry>>,
}

#[derive(Deserialize)]
struct RunArgs {
    name: String,
    #[serde(default)]
    inputs: HashMap<String, String>,
}

impl RunWorkflowTool {
    #[cfg(test)]
    pub fn new_for_test() -> Self {
        Self {
            config: Config::default(),
            skills: Arc::new(std::sync::RwLock::new(SkillRegistry::new())),
        }
    }
}

#[async_trait]
impl Tool for RunWorkflowTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "run_workflow",
            description: "Run a saved multi-step workflow by name. Workflows live in \
                .atomcode/workflows/<name>.toml and orchestrate agent/command/skill/prompt steps \
                with sequential/parallel/conditional/retry control flow. Returns each step's status."
                .to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Workflow name (file stem)." },
                    "inputs": {
                        "type": "object",
                        "description": "Input values keyed by the workflow's declared input names."
                    }
                },
                "required": ["name"]
            }),
        }
    }

    fn approval(&self, _args: &str) -> ApprovalRequirement {
        ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> anyhow::Result<ToolResult> {
        let call_id = ctx.current_call_id.clone().unwrap_or_default();
        let fail = |msg: String| ToolResult { call_id: call_id.clone(), output: msg, success: false };

        let a: RunArgs = match serde_json::from_str(args) {
            Ok(a) => a,
            Err(e) => return Ok(fail(format!("invalid run_workflow args: {e}"))),
        };

        let working_dir = ctx.working_dir.read().await.clone();

        let mut registry = WorkflowRegistry::new();
        let warnings = registry.reload(&working_dir);

        // get 返回 &WorkflowDef，借用 registry；需 clone 以免 registry 与 engine 借用冲突。
        // WorkflowDef 已 derive(Clone)。
        let def = match registry.get(&a.name).cloned() {
            Some(d) => d,
            None => {
                let mut avail: Vec<&str> = registry.list().iter().map(|w| w.name.as_str()).collect();
                avail.sort_unstable();
                let avail_str = if avail.is_empty() {
                    "（无）".to_string()
                } else {
                    avail.join(", ")
                };
                let mut msg = format!("未找到 workflow: {}（可用: {}）", a.name, avail_str);
                if !warnings.is_empty() {
                    msg.push_str(&format!("\n加载告警: {}", warnings.join("; ")));
                }
                return Ok(fail(msg));
            }
        };

        let engine = WorkflowEngine::new(self.config.clone(), self.skills.clone());
        let result = engine.run(&def, a.inputs, ctx, None).await;

        let mut out = format!("[workflow: {}] success={}\n", a.name, result.success);
        for (id, status) in &result.steps {
            let (tag, body) = match status {
                StepStatus::Ok(s) => ("ok", s.as_str()),
                StepStatus::Failed(s) => ("failed", s.as_str()),
                StepStatus::Skipped => ("skipped", ""),
            };
            out.push_str(&format!("- {id}: {tag}\n"));
            if !body.is_empty() {
                let preview: String = body.chars().take(500).collect();
                out.push_str(&format!("    {}\n", preview.replace('\n', "\n    ")));
            }
        }

        Ok(ToolResult { call_id, output: out, success: result.success })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definition_requires_name() {
        let tool = RunWorkflowTool::new_for_test();
        let d = tool.definition();
        assert_eq!(d.name, "run_workflow");
        let req = d.parameters["required"].as_array().unwrap();
        assert!(req.iter().any(|v| v == "name"));
    }

    #[tokio::test]
    async fn unknown_workflow_fails_cleanly() {
        let tool = RunWorkflowTool::new_for_test();
        let ctx = crate::tool::ToolContext::new(std::env::temp_dir());
        let res = tool.execute(r#"{"name":"does-not-exist"}"#, &ctx).await.unwrap();
        assert!(!res.success);
        assert!(res.output.contains("未找到") || res.output.contains("not found"));
    }
}
