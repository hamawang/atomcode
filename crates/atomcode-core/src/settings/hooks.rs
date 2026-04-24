//! HookRunner — execute PreToolUse / PostToolUse shell commands.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Default hook timeout in seconds.
const DEFAULT_TIMEOUT_SECS: u64 = 30;

/// Maximum bytes of TOOL_RESULT passed to PostToolUse hooks.
const MAX_RESULT_ENV_BYTES: usize = 10_240;

/// A hook definition from settings.json.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookDef {
    /// Tool name to match. "*" matches all tools.
    pub matcher: String,
    /// Shell command to execute.
    pub command: String,
    /// Timeout in seconds. Default: 30.
    #[serde(default)]
    pub timeout: Option<u64>,
}

/// Result of running a PreToolUse hook.
#[derive(Debug)]
pub enum PreHookResult {
    /// All hooks passed, proceed with tool execution.
    Pass,
    /// A hook blocked execution. Contains the reason (stderr output).
    Block(String),
}

/// Context passed to hooks via environment variables.
pub struct HookContext {
    pub tool_name: String,
    pub tool_args: String,
    pub working_dir: String,
    /// Only set for PostToolUse hooks.
    pub tool_result: Option<String>,
    /// Only set for PostToolUse hooks.
    pub tool_success: Option<bool>,
}

/// Check if a hook matches a tool name.
fn hook_matches(matcher: &str, tool_name: &str) -> bool {
    if matcher == "*" {
        return true;
    }
    if matcher.ends_with('*') {
        let prefix = &matcher[..matcher.len() - 1];
        return tool_name.starts_with(prefix);
    }
    matcher == tool_name
}

/// Run PreToolUse hooks. Returns Block if any hook fails (exit code != 0).
pub async fn run_pre_hooks(hooks: &[HookDef], ctx: &HookContext) -> PreHookResult {
    for hook in hooks {
        if !hook_matches(&hook.matcher, &ctx.tool_name) {
            continue;
        }

        let timeout = Duration::from_secs(hook.timeout.unwrap_or(DEFAULT_TIMEOUT_SECS));
        match run_hook_command(&hook.command, ctx, timeout).await {
            Ok((exit_code, _stdout, stderr)) => {
                if exit_code != 0 {
                    let reason = if stderr.is_empty() {
                        format!("PreToolUse hook '{}' blocked execution (exit code {})", hook.command, exit_code)
                    } else {
                        format!("PreToolUse hook blocked: {}", stderr.trim())
                    };
                    return PreHookResult::Block(reason);
                }
            }
            Err(e) => {
                // Timeout or spawn failure — fail closed for security.
                let reason = format!("PreToolUse hook error (blocked): {}", e);
                eprintln!("[hook] {}", reason);
                return PreHookResult::Block(reason);
            }
        }
    }

    PreHookResult::Pass
}

/// Run PostToolUse hooks. Failures only produce warnings.
pub async fn run_post_hooks(hooks: &[HookDef], ctx: &HookContext) {
    for hook in hooks {
        if !hook_matches(&hook.matcher, &ctx.tool_name) {
            continue;
        }

        let timeout = Duration::from_secs(hook.timeout.unwrap_or(DEFAULT_TIMEOUT_SECS));
        match run_hook_command(&hook.command, ctx, timeout).await {
            Ok((exit_code, _stdout, stderr)) => {
                if exit_code != 0 && !stderr.is_empty() {
                    eprintln!("[hook] PostToolUse warning: {}", stderr.trim());
                }
            }
            Err(e) => {
                eprintln!("[hook] PostToolUse warning: {}", e);
            }
        }
    }
}

/// Read all bytes from a child pipe, return as String.
async fn read_pipe<R: tokio::io::AsyncRead + Unpin>(mut pipe: R) -> String {
    let mut buf = Vec::new();
    if let Err(e) = tokio::io::AsyncReadExt::read_to_end(&mut pipe, &mut buf).await {
        eprintln!("[hook] warning: failed to read pipe: {}", e);
    }
    String::from_utf8_lossy(&buf).to_string()
}

/// Execute a shell command with hook environment variables.
///
/// Runs via `sh -c` (or `cmd /C` on Windows) intentionally: hooks are
/// user-authored commands from settings.json that may contain pipes,
/// redirects, or shell builtins. This is the same model as Claude Code's
/// hooks system. Trust boundary: hooks come from the user's own config
/// files (never from LLM output), and PreToolUse hooks now fail-closed
/// on timeout/error (see `run_pre_hooks`).
async fn run_hook_command(
    command: &str,
    ctx: &HookContext,
    timeout: Duration,
) -> anyhow::Result<(i32, String, String)> {
    let shell = if cfg!(target_os = "windows") { "cmd" } else { "sh" };
    let flag = if cfg!(target_os = "windows") { "/C" } else { "-c" };

    let mut cmd = tokio::process::Command::new(shell);
    cmd.arg(flag)
        .arg(command)
        .current_dir(&ctx.working_dir)
        .env("TOOL_NAME", &ctx.tool_name)
        .env("TOOL_ARGS", &ctx.tool_args)
        .env("WORKING_DIR", &ctx.working_dir);

    if let Some(ref result) = ctx.tool_result {
        // Truncate to avoid env var size limits. Must respect UTF-8 char boundaries
        // to avoid panic on CJK / emoji content.
        let truncated = if result.len() > MAX_RESULT_ENV_BYTES {
            let mut boundary = MAX_RESULT_ENV_BYTES;
            while boundary > 0 && !result.is_char_boundary(boundary) {
                boundary -= 1;
            }
            format!("{}...(truncated)", &result[..boundary])
        } else {
            result.clone()
        };
        cmd.env("TOOL_RESULT", truncated);
    }
    if let Some(success) = ctx.tool_success {
        cmd.env("TOOL_SUCCESS", if success { "true" } else { "false" });
    }

    // Spawn as Child so we can kill on timeout (cmd.output() would leave orphans)
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| anyhow::anyhow!("Hook failed to start: {}", e))?;

    match tokio::time::timeout(timeout, child.wait()).await {
        Ok(Ok(status)) => {
            let exit_code = status.code().unwrap_or(-1);
            // Read stdout/stderr after process exits
            let stdout = match child.stdout.take() {
                Some(p) => read_pipe(p).await,
                None => String::new(),
            };
            let stderr = match child.stderr.take() {
                Some(p) => read_pipe(p).await,
                None => String::new(),
            };
            Ok((exit_code, stdout, stderr))
        }
        Ok(Err(e)) => Err(anyhow::anyhow!("Hook process error: {}", e)),
        Err(_) => {
            // Timeout: kill the child process to prevent orphans
            let _ = child.kill().await;
            Err(anyhow::anyhow!("Hook timed out after {}s: {}", timeout.as_secs(), command))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hook_matches_exact() {
        assert!(hook_matches("bash", "bash"));
        assert!(!hook_matches("bash", "edit_file"));
    }

    #[test]
    fn test_hook_matches_wildcard() {
        assert!(hook_matches("*", "anything"));
        assert!(hook_matches("mcp__*", "mcp__github__create_issue"));
        assert!(!hook_matches("mcp__*", "bash"));
    }

    fn test_ctx(tool_name: &str) -> HookContext {
        HookContext {
            tool_name: tool_name.to_string(),
            tool_args: "{}".to_string(),
            working_dir: "/tmp".to_string(),
            tool_result: None,
            tool_success: None,
        }
    }

    #[tokio::test]
    async fn test_pre_hook_pass() {
        let hooks = vec![HookDef {
            matcher: "bash".to_string(),
            command: "true".to_string(),
            timeout: Some(5),
        }];
        let ctx = test_ctx("bash");
        let result = run_pre_hooks(&hooks, &ctx).await;
        assert!(matches!(result, PreHookResult::Pass));
    }

    #[tokio::test]
    async fn test_pre_hook_block() {
        let hooks = vec![HookDef {
            matcher: "bash".to_string(),
            command: "echo 'blocked!' >&2; exit 1".to_string(),
            timeout: Some(5),
        }];
        let ctx = test_ctx("bash");
        let result = run_pre_hooks(&hooks, &ctx).await;
        match result {
            PreHookResult::Block(reason) => assert!(reason.contains("blocked!"), "reason: {}", reason),
            PreHookResult::Pass => panic!("should have blocked"),
        }
    }

    #[tokio::test]
    async fn test_pre_hook_no_match_passes() {
        let hooks = vec![HookDef {
            matcher: "edit_file".to_string(),
            command: "exit 1".to_string(),
            timeout: Some(5),
        }];
        let ctx = test_ctx("bash");
        let result = run_pre_hooks(&hooks, &ctx).await;
        assert!(matches!(result, PreHookResult::Pass));
    }

    #[tokio::test]
    async fn test_post_hook_warning_on_failure() {
        let hooks = vec![HookDef {
            matcher: "*".to_string(),
            command: "exit 1".to_string(),
            timeout: Some(5),
        }];
        let ctx = test_ctx("bash");
        // PostToolUse failures only warn, don't block — just verify no panic
        run_post_hooks(&hooks, &ctx).await;
    }

    #[tokio::test]
    async fn test_hook_with_env_vars() {
        let hooks = vec![HookDef {
            matcher: "bash".to_string(),
            command: "test \"$TOOL_NAME\" = 'bash'".to_string(),
            timeout: Some(5),
        }];
        let ctx = test_ctx("bash");
        let result = run_pre_hooks(&hooks, &ctx).await;
        assert!(matches!(result, PreHookResult::Pass));
    }
}
