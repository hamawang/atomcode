//! `${inputs.x}` / `${id.output}` / `${id.success}` 插值。未定义引用报错，不静默置空。

use std::sync::OnceLock;

use regex::Regex;

use super::WorkflowContext;

fn placeholder_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\$\{([^}]+)\}").unwrap())
}

pub fn interpolate(template: &str, ctx: &WorkflowContext) -> Result<String, String> {
    let re = placeholder_re();
    let mut out = String::with_capacity(template.len());
    let mut last = 0;
    for cap in re.captures_iter(template) {
        let whole = cap.get(0).unwrap();
        out.push_str(&template[last..whole.start()]);
        let key = cap.get(1).unwrap().as_str().trim();
        out.push_str(&resolve_key(key, ctx)?);
        last = whole.end();
    }
    out.push_str(&template[last..]);
    Ok(out)
}

fn resolve_key(key: &str, ctx: &WorkflowContext) -> Result<String, String> {
    if let Some(name) = key.strip_prefix("inputs.") {
        return ctx
            .inputs
            .get(name)
            .cloned()
            .ok_or_else(|| format!("未定义输入: ${{inputs.{name}}}"));
    }
    if let Some((id, field)) = key.split_once('.') {
        let status = ctx
            .outputs
            .get(id)
            .ok_or_else(|| format!("未定义 step 引用: ${{{id}.{field}}}"))?;
        return match field {
            "output" => Ok(status.output().to_string()),
            "success" => Ok(if status.is_ok() { "true".into() } else { "false".into() }),
            other => Err(format!("未知字段: ${{{id}.{other}}}（仅支持 output/success）")),
        };
    }
    Err(format!("无法解析插值: ${{{key}}}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::{StepStatus, WorkflowContext};

    fn ctx() -> WorkflowContext {
        let mut c = WorkflowContext::default();
        c.inputs.insert("issue".into(), "bug#42".into());
        c.outputs.insert("explore".into(), StepStatus::Ok("found it".into()));
        c.outputs.insert("test".into(), StepStatus::Failed("boom".into()));
        c
    }

    #[test]
    fn interpolates_inputs_and_outputs() {
        let c = ctx();
        assert_eq!(interpolate("fix ${inputs.issue}", &c).unwrap(), "fix bug#42");
        assert_eq!(interpolate("re: ${explore.output}", &c).unwrap(), "re: found it");
        assert_eq!(interpolate("${test.success}", &c).unwrap(), "false");
        assert_eq!(interpolate("${explore.success}", &c).unwrap(), "true");
    }

    #[test]
    fn no_placeholder_is_identity() {
        assert_eq!(interpolate("plain text", &ctx()).unwrap(), "plain text");
    }

    #[test]
    fn undefined_reference_errors() {
        assert!(interpolate("${inputs.nope}", &ctx()).is_err());
        assert!(interpolate("${ghost.output}", &ctx()).is_err());
        assert!(interpolate("${explore.weird}", &ctx()).is_err());
    }
}
