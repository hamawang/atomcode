//! `when` 表达式最小求值器：先插值（`${..}`→值），再对布尔表达式求值。
//! 支持：`true`/`false` 字面量、`==`、`!=`、`!`、`&&`、`||`。优先级 || < && < ! < 比较。
//! 不支持括号（YAGNI）；够覆盖"成功才继续 / 失败才补救"。

use super::interp::interpolate;
use super::WorkflowContext;

pub fn eval_when(expr: &str, ctx: &WorkflowContext) -> Result<bool, String> {
    let interpolated = interpolate(expr, ctx)?;
    eval_bool(&interpolated)
}

fn eval_bool(s: &str) -> Result<bool, String> {
    let s = s.trim();
    if s.is_empty() {
        return Ok(false);
    }
    if let Some((l, r)) = split_first(s, "||") {
        return Ok(eval_bool(&l)? || eval_bool(&r)?);
    }
    if let Some((l, r)) = split_first(s, "&&") {
        return Ok(eval_bool(&l)? && eval_bool(&r)?);
    }
    if let Some(rest) = s.strip_prefix('!') {
        return Ok(!eval_bool(rest)?);
    }
    if let Some((l, r)) = s.split_once("!=") {
        return Ok(l.trim() != r.trim());
    }
    if let Some((l, r)) = s.split_once("==") {
        return Ok(l.trim() == r.trim());
    }
    match s {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Ok(!other.is_empty() && other != "false"),
    }
}

/// 在首个顶层（MVP 无括号嵌套）`op` 处切分。
fn split_first(s: &str, op: &str) -> Option<(String, String)> {
    s.find(op)
        .map(|i| (s[..i].to_string(), s[i + op.len()..].to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::{StepStatus, WorkflowContext};

    fn ctx() -> WorkflowContext {
        let mut c = WorkflowContext::default();
        c.outputs.insert("test".into(), StepStatus::Ok("ok".into()));
        c.outputs.insert("lint".into(), StepStatus::Failed("e".into()));
        c
    }

    #[test]
    fn success_and_negation() {
        let c = ctx();
        assert!(eval_when("${test.success}", &c).unwrap());
        assert!(!eval_when("${lint.success}", &c).unwrap());
        assert!(eval_when("!${lint.success}", &c).unwrap());
    }

    #[test]
    fn equality_and_logic() {
        let c = ctx();
        assert!(eval_when("${test.success} == true", &c).unwrap());
        assert!(eval_when("${test.success} && !${lint.success}", &c).unwrap());
        assert!(!eval_when("${test.success} && ${lint.success}", &c).unwrap());
        assert!(eval_when("${lint.success} || ${test.success}", &c).unwrap());
        assert!(eval_when("${test.success} != false", &c).unwrap());
    }

    #[test]
    fn literals() {
        let c = WorkflowContext::default();
        assert!(eval_when("true", &c).unwrap());
        assert!(!eval_when("false", &c).unwrap());
    }
}
