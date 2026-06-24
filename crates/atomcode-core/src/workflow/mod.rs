//! Workflows — 可命名、可保存、可复用的多步编排。
//! 定义用 TOML（`.atomcode/workflows/<name>.toml`），引擎按声明式 step 骨架执行，
//! 每步可委托给 dispatch_agent / bash 工具或 sub_agent_runner。

pub mod parser;
pub mod interp;
pub mod expr;
pub mod loader;
pub mod engine;

use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct WorkflowDef {
    pub name: String,
    pub description: String,
    pub inputs: Vec<InputDef>,
    pub allowed_tools: Option<Vec<String>>,
    pub steps: Vec<StepDef>,
}

#[derive(Debug, Clone)]
pub struct InputDef {
    pub name: String,
    pub description: String,
    pub required: bool,
    pub default: Option<String>,
}

#[derive(Debug, Clone)]
pub struct StepDef {
    pub id: String,
    pub kind: StepKind,
    pub when: Option<String>,
    pub on_fail: OnFail,
    pub parallel: Option<String>,
}

#[derive(Debug, Clone)]
pub enum StepKind {
    Agent { role: String, task: String, context: Option<String> },
    Command { cmd: String },
    Skill { name: String, args: Vec<String> },
    Prompt { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnFail {
    Stop,
    Continue,
    Retry(u32),
}

impl Default for OnFail {
    fn default() -> Self {
        OnFail::Stop
    }
}

#[derive(Debug, Clone)]
pub enum StepStatus {
    Ok(String),
    Failed(String),
    Skipped,
}

impl StepStatus {
    pub fn output(&self) -> &str {
        match self {
            StepStatus::Ok(s) | StepStatus::Failed(s) => s,
            StepStatus::Skipped => "",
        }
    }
    pub fn is_ok(&self) -> bool {
        matches!(self, StepStatus::Ok(_))
    }
    pub fn is_failed(&self) -> bool {
        matches!(self, StepStatus::Failed(_))
    }
}

#[derive(Debug, Default)]
pub struct WorkflowContext {
    pub inputs: HashMap<String, String>,
    pub outputs: HashMap<String, StepStatus>,
}

#[derive(Debug)]
pub struct WorkflowResult {
    pub steps: Vec<(String, StepStatus)>,
    pub success: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn on_fail_default_is_stop() {
        assert_eq!(OnFail::default(), OnFail::Stop);
    }

    #[test]
    fn step_status_accessors() {
        assert!(StepStatus::Ok("x".into()).is_ok());
        assert!(!StepStatus::Failed("e".into()).is_ok());
        assert_eq!(StepStatus::Ok("hello".into()).output(), "hello");
        assert_eq!(StepStatus::Skipped.output(), "");
    }
}
