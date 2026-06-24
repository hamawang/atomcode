//! TOML → `WorkflowDef`，含 schema 校验（执行体互斥、id 唯一、必填字段）。

use serde::Deserialize;

use super::{InputDef, OnFail, StepDef, StepKind, WorkflowDef};

#[derive(Deserialize)]
struct RawWorkflow {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    inputs: Vec<RawInput>,
    #[serde(default)]
    allowed_tools: Option<Vec<String>>,
    #[serde(default)]
    steps: Vec<RawStep>,
}

#[derive(Deserialize)]
struct RawInput {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    required: bool,
    #[serde(default)]
    default: Option<String>,
}

#[derive(Deserialize)]
struct RawStep {
    id: String,
    #[serde(default)]
    agent: Option<String>,
    #[serde(default)]
    task: Option<String>,
    #[serde(default)]
    context: Option<String>,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    skill: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    prompt: Option<String>,
    #[serde(default)]
    when: Option<String>,
    #[serde(default)]
    on_fail: Option<String>,
    #[serde(default)]
    parallel: Option<String>,
}

pub fn parse_workflow(src: &str) -> Result<WorkflowDef, String> {
    let raw: RawWorkflow = toml::from_str(src).map_err(|e| format!("TOML 解析失败: {e}"))?;
    if raw.name.trim().is_empty() {
        return Err("workflow name 不能为空".to_string());
    }
    if raw.steps.is_empty() {
        return Err("workflow 至少需要一个 step".to_string());
    }

    let mut seen = std::collections::HashSet::new();
    let mut steps = Vec::with_capacity(raw.steps.len());
    for rs in raw.steps {
        if rs.id.trim().is_empty() {
            return Err("step id 不能为空".to_string());
        }
        if !seen.insert(rs.id.clone()) {
            return Err(format!("step id 重复: {}", rs.id));
        }
        let kind = resolve_kind(&rs)?;
        let on_fail = parse_on_fail(rs.on_fail.as_deref())?;
        steps.push(StepDef {
            id: rs.id,
            kind,
            when: rs.when.filter(|s| !s.trim().is_empty()),
            on_fail,
            parallel: rs.parallel.filter(|s| !s.trim().is_empty()),
        });
    }

    let inputs = raw
        .inputs
        .into_iter()
        .map(|i| InputDef {
            name: i.name,
            description: i.description,
            required: i.required,
            default: i.default,
        })
        .collect();

    Ok(WorkflowDef {
        name: raw.name,
        description: raw.description,
        inputs,
        allowed_tools: raw.allowed_tools,
        steps,
    })
}

fn resolve_kind(rs: &RawStep) -> Result<StepKind, String> {
    let present = [
        rs.agent.is_some(),
        rs.command.is_some(),
        rs.skill.is_some(),
        rs.prompt.is_some(),
    ]
    .iter()
    .filter(|b| **b)
    .count();

    if present == 0 {
        return Err(format!(
            "step '{}' 缺少执行体 (agent/command/skill/prompt 之一)",
            rs.id
        ));
    }
    if present > 1 {
        return Err(format!("step '{}' 执行体互斥，只能有一个", rs.id));
    }

    if let Some(role) = &rs.agent {
        let task = rs
            .task
            .clone()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("step '{}' 的 agent 缺少 task", rs.id))?;
        Ok(StepKind::Agent {
            role: role.clone(),
            task,
            context: rs.context.clone().filter(|s| !s.trim().is_empty()),
        })
    } else if let Some(cmd) = &rs.command {
        Ok(StepKind::Command { cmd: cmd.clone() })
    } else if let Some(name) = &rs.skill {
        Ok(StepKind::Skill {
            name: name.clone(),
            args: rs.args.clone(),
        })
    } else {
        Ok(StepKind::Prompt {
            text: rs.prompt.clone().unwrap_or_default(),
        })
    }
}

fn parse_on_fail(s: Option<&str>) -> Result<OnFail, String> {
    match s.map(|v| v.trim()) {
        None | Some("") | Some("stop") => Ok(OnFail::Stop),
        Some("continue") => Ok(OnFail::Continue),
        Some("retry") => Ok(OnFail::Retry(1)),
        Some(v) if v.starts_with("retry(") && v.ends_with(')') => {
            let inner = &v["retry(".len()..v.len() - 1];
            inner
                .trim()
                .parse::<u32>()
                .map(OnFail::Retry)
                .map_err(|_| format!("无效 retry 次数: {v}"))
        }
        Some(v) => Err(format!("无效 on_fail: {v}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::{StepKind, OnFail};

    #[test]
    fn parses_minimal_command_workflow() {
        let src = r#"
name = "demo"
[[steps]]
id = "build"
command = "cargo build"
"#;
        let wf = parse_workflow(src).expect("should parse");
        assert_eq!(wf.name, "demo");
        assert_eq!(wf.steps.len(), 1);
        assert_eq!(wf.steps[0].id, "build");
        assert!(matches!(wf.steps[0].kind, StepKind::Command { .. }));
        assert_eq!(wf.steps[0].on_fail, OnFail::Stop);
    }

    #[test]
    fn parses_agent_step_and_inputs_and_on_fail() {
        let src = r#"
name = "demo"
[[inputs]]
name = "issue"
required = true
[[steps]]
id = "explore"
agent = "explorer"
task = "find ${inputs.issue}"
on_fail = "retry(3)"
"#;
        let wf = parse_workflow(src).unwrap();
        assert_eq!(wf.inputs.len(), 1);
        assert!(wf.inputs[0].required);
        match &wf.steps[0].kind {
            StepKind::Agent { role, task, .. } => {
                assert_eq!(role, "explorer");
                assert_eq!(task, "find ${inputs.issue}");
            }
            _ => panic!("expected agent step"),
        }
        assert_eq!(wf.steps[0].on_fail, OnFail::Retry(3));
    }

    #[test]
    fn rejects_step_with_two_bodies() {
        let src = r#"
name = "demo"
[[steps]]
id = "bad"
command = "x"
prompt = "y"
"#;
        let err = parse_workflow(src).unwrap_err();
        assert!(err.contains("互斥"), "got: {err}");
    }

    #[test]
    fn rejects_duplicate_ids_and_empty_steps() {
        let dup = r#"
name = "d"
[[steps]]
id = "a"
command = "x"
[[steps]]
id = "a"
command = "y"
"#;
        assert!(parse_workflow(dup).unwrap_err().contains("重复"));

        let empty = r#"name = "d""#;
        assert!(parse_workflow(empty).unwrap_err().contains("至少"));
    }

    #[test]
    fn agent_without_task_is_rejected() {
        let src = r#"
name = "d"
[[steps]]
id = "a"
agent = "explorer"
"#;
        assert!(parse_workflow(src).unwrap_err().contains("task"));
    }
}
