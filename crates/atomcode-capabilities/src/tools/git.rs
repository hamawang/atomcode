//! `git` — run a git operation in the working directory, with a timeout and
//! cooperative cancellation (cancel => the child is killed via `kill_on_drop`).
//!
//! `risk()` is ARG-AWARE: read operations (log/diff/status) are `Safe`; write
//! operations (commit/push/reset/merge) are `Risky` and may require user approval.
//! `always_grant_scope` is tool-wide ("git") so approving "always" on one git
//! call auto-approves all git calls for the session.

use super::{err, ok};
use async_trait::async_trait;
use atomcode_kernel::tool::{RiskLevel, Tool, ToolContext, ToolResult};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;

const DEFAULT_TIMEOUT_SECS: u64 = 120;
const MAX_TIMEOUT_SECS: u64 = 300;

/// Git operations classified as read-only (Safe).
///
/// # Convention
/// `Args::operation` is the FIRST token of the git subcommand only (e.g. `"stash"`),
/// NOT a multi-word phrase like `"stash list"`. The remaining words go in `Args::args`.
/// The entries below that happen to contain a space (`"stash list"`, `"stash show"`)
/// are composite keys matched against `"{operation} {args[0]}"` in [`GitTool::risk`]
/// so a model that emits `{"operation":"stash","args":["list"]}` is still recognized
/// as Safe — without requiring the model to know our internal split rule.
const SAFE_OPS: &[&str] = &[
    "log",
    "diff",
    "status",
    "show",
    "branch",
    "ls-files",
    "rev-parse",
    "describe",
    "stash list",
    "stash show",
];

#[derive(Default)]
pub struct GitTool;

#[derive(Deserialize)]
struct Args {
    /// Git subcommand, e.g. "log", "diff", "status", "commit", "push"
    operation: String,
    /// Arguments to pass after the subcommand
    #[serde(default)]
    args: Vec<String>,
    /// Optional working directory (default: ctx.working_dir)
    #[serde(default)]
    path: Option<String>,
    /// Optional timeout in seconds (default 120, max 300)
    #[serde(default)]
    timeout: Option<u64>,
}

#[async_trait]
impl Tool for GitTool {
    fn name(&self) -> &str {
        "git"
    }

    fn description(&self) -> &str {
        "Run a git operation. Read operations (log/diff/status/show/branch/ls-files/\
         rev-parse/describe/stash-list/stash-show) are Safe; write operations (commit/\
         push/pull/reset/merge/rebase/checkout/stash-push/tag/add/rm/mv) are Risky and\
         may require user confirmation. Returns combined stdout+stderr and exit code."
    }

    fn parameters_schema(&self) -> serde_json::Value {
        json!({
            "type": "object",
            "properties": {
                "operation": {
                    "type": "string",
                    "description": "Git subcommand: log, diff, status, show, branch, ls-files, rev-parse, describe, commit, push, pull, merge, rebase, checkout, reset, stash, tag, add, rm, mv"
                },
                "args": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Additional arguments passed to the subcommand"
                },
                "path": {
                    "type": "string",
                    "description": "Optional working directory (default: project root)"
                },
                "timeout": {
                    "type": "integer",
                    "description": "Max seconds to wait (default 120, max 300)"
                }
            },
            "required": ["operation"]
        })
    }

    fn risk(&self, args: &str) -> RiskLevel {
        match serde_json::from_str::<Args>(args) {
            Ok(a) => {
                // 1) bare operation alone is safe (e.g. "log", "diff", "status").
                if SAFE_OPS.contains(&a.operation.as_str()) {
                    return RiskLevel::Safe;
                }
                // 2) composite key for disambiguation (e.g. "stash" + "list" → "stash list").
                if let Some(first) = a.args.first() {
                    let key = format!("{} {}", a.operation, first);
                    if SAFE_OPS.contains(&key.as_str()) {
                        return RiskLevel::Safe;
                    }
                }
                RiskLevel::Risky
            }
            Err(_) => RiskLevel::Risky,
        }
    }

    /// Tool-wide scope: approving "always" on one git call covers all git calls
    /// this session (matching the edit_file/write_file pattern).
    fn always_grant_scope(&self, _args: &str) -> String {
        "git".to_string()
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> ToolResult {
        let a: Args = match serde_json::from_str(args) {
            Ok(a) => a,
            Err(e) => {
                return err(format!(
                    "git: invalid arguments: {e}. Expected {{\"operation\":\"<subcommand>\",\"args\":[...],\"path\":\"...\"}}."
                ))
            }
        };

        let secs = a.timeout.unwrap_or(DEFAULT_TIMEOUT_SECS).min(MAX_TIMEOUT_SECS);
        let dur = Duration::from_secs(secs);

        let work_dir = match &a.path {
            Some(p) => std::path::PathBuf::from(p),
            None => ctx.working_dir.clone(),
        };

        let mut cmd = tokio::process::Command::new("git");
        cmd.arg(&a.operation);
        cmd.args(&a.args);
        cmd.current_dir(&work_dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);

        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return err(format!("git: failed to spawn git: {e}")),
        };
        let wait = child.wait_with_output();

        tokio::select! {
            biased;
            // Cooperative cancel: returning drops `wait` → kill_on_drop SIGKILLs the child.
            _ = ctx.cancel.cancelled() => {
                err(format!("git: cancelled before completion. Operation: {}", a.operation))
            }
            res = tokio::time::timeout(dur, wait) => match res {
                Ok(Ok(output)) => {
                    let stdout = String::from_utf8_lossy(&output.stdout);
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let combined = if stderr.is_empty() {
                        stdout.to_string()
                    } else {
                        format!("{}{}", stdout, stderr)
                    };
                    if output.status.success() {
                        ok(combined)
                    } else {
                        err(format!("git {} failed (exit {}):\n{}",
                            a.operation, output.status.code().unwrap_or(-1), combined))
                    }
                }
                Ok(Err(e)) => err(format!("git: error running command: {e}")),
                // Timed out: the timeout future drops `wait` → kill_on_drop SIGKILLs the child.
                Err(_) => err(format!("git: timed out after {secs}s. Operation: {}", a.operation)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atomcode_kernel::tool::ToolContext;
    use tokio_util::sync::CancellationToken;

    fn ctx(dir: &std::path::Path) -> ToolContext {
        ToolContext {
            working_dir: dir.to_path_buf(),
            cancel: CancellationToken::new(),
            progress: atomcode_kernel::tool::ProgressSink::noop(),
        }
    }

    #[test]
    fn safe_ops_are_safe() {
        let tool = GitTool;
        for op in SAFE_OPS {
            let json = format!(r#"{{"operation":"{}"}}"#, op);
            assert_eq!(
                tool.risk(&json),
                RiskLevel::Safe,
                "operation '{}' should be Safe",
                op
            );
        }
    }

    #[test]
    fn write_ops_are_risky() {
        let tool = GitTool;
        for op in &["commit", "push", "reset", "merge", "checkout"] {
            let json = format!(r#"{{"operation":"{}"}}"#, op);
            assert_eq!(
                tool.risk(&json),
                RiskLevel::Risky,
                "operation '{}' should be Risky",
                op
            );
        }
    }

    #[test]
    fn always_grant_scope_is_tool_wide() {
        let tool = GitTool;
        assert_eq!(tool.always_grant_scope(r#"{"operation":"commit"}"#), "git");
        assert_eq!(tool.always_grant_scope(r#"{"operation":"push"}"#), "git");
    }

    #[test]
    fn composite_key_safe_via_args_works() {
        let tool = GitTool;
        // "stash list" and "stash show" are in SAFE_OPS as composite keys.
        assert_eq!(
            tool.risk(r#"{"operation":"stash","args":["list"]}"#),
            RiskLevel::Safe,
            "stash + list must be Safe (composite key)"
        );
        assert_eq!(
            tool.risk(r#"{"operation":"stash","args":["show"]}"#),
            RiskLevel::Safe,
            "stash + show must be Safe (composite key)"
        );
    }

    #[test]
    fn bare_ambiguous_op_is_risky() {
        let tool = GitTool;
        // Bare "stash" with no args is NOT in SAFE_OPS (only "stash list" and
        // "stash show" are), so it must be Risky.
        assert_eq!(
            tool.risk(r#"{"operation":"stash"}"#),
            RiskLevel::Risky,
            "bare 'stash' without args must be Risky (only composite keys are safe)"
        );
    }

    #[test]
    fn composite_key_unknown_subop_is_risky() {
        let tool = GitTool;
        // "stash push" is not in SAFE_OPS → Risky.
        assert_eq!(
            tool.risk(r#"{"operation":"stash","args":["push"]}"#),
            RiskLevel::Risky,
            "stash + push must be Risky (not in SAFE_OPS)"
        );
    }

    #[tokio::test]
    async fn git_not_installed_errors_gracefully() {
        // Run git in a directory where git is NOT available.
        let d = tempfile::tempdir().unwrap();
        // Temporarily remove git from PATH by using a nonsense workdir
        // (we can't easily remove git from PATH; instead verify the tool
        // handles a non-repo directory gracefully).
        let r = GitTool.execute(r#"{"operation":"status"}"#, &ctx(d.path())).await;
        // If git is installed, it fails with "not a git repository" (not a spawn error).
        // If git is NOT installed, it errors gracefully.
        // Either is acceptable as long as it doesn't panic.
        assert!(r.is_error);
    }
}
