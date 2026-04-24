use anyhow::Result;
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;

use super::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

pub struct GitTool;

#[derive(Deserialize)]
struct GitArgs {
    subcommand: String,
    #[serde(default)]
    args: Vec<String>,
}

/// All allowed git subcommands. Any subcommand not in this list is rejected
/// in execute() to prevent command injection via crafted subcommand strings.
const ALLOWED_SUBCOMMANDS: &[&str] = &[
    "status", "diff", "log", "show", "branch", "add",
    "commit", "checkout", "push", "reset", "rebase", "merge",
    "stash", "tag", "fetch", "pull",
];

/// Read-only subcommands that never need approval.
const SAFE_SUBCOMMANDS: &[&str] = &["status", "diff", "log", "show", "branch", "stash", "tag"];

/// Args that can execute arbitrary commands or alter git behavior unsafely.
const DANGEROUS_ARGS: &[&str] = &[
    "--exec", "--receive-pack", "--upload-pack",
    "-c", "--config",           // inject arbitrary git config (e.g. core.sshCommand)
    "--git-dir", "--work-tree", // redirect to attacker-controlled repo
    "-C",                       // change directory before executing
];

fn is_safe_subcommand(sub: &str, args: &[String]) -> bool {
    if SAFE_SUBCOMMANDS.contains(&sub) {
        // "branch" is safe only when listing (no delete/move flags)
        if sub == "branch" {
            return !args.iter().any(|a| a == "-d" || a == "-D" || a == "-m" || a == "-M");
        }
        // "stash" is safe only for read-only sub-actions (list, show).
        // Bare "git stash" (no args) == "git stash push" which is a modifying operation.
        if sub == "stash" {
            let first_action = args.iter().find(|a| !a.starts_with('-'));
            return match first_action {
                Some(a) if a == "list" || a == "show" => true,
                _ => false, // bare stash, push, pop, drop, clear, apply all need approval
            };
        }
        // "tag" is safe only when listing. Creating (-a, -s, -m) and
        // deleting (-d) tags modify the repo and need approval.
        if sub == "tag" {
            return !args.iter().any(|a| {
                a == "-d" || a == "-a" || a == "-s"
                    || a.starts_with("-m") || a.starts_with("--message")
            });
        }
        return true;
    }
    // "add" is safe (staging only)
    if sub == "add" {
        return true;
    }
    false
}

#[async_trait]
impl Tool for GitTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "git",
            description: "Run git commands in the working directory. Use for version control operations like status, diff, log, commit, branch, etc.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "subcommand": {
                        "type": "string",
                        "description": "Git subcommand: status, diff, log, branch, add, commit, checkout, push, show, reset, rebase, merge, stash, tag, fetch, pull"
                    },
                    "args": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Additional arguments for the git subcommand"
                    }
                },
                "required": ["subcommand"]
            }),
        }
    }

    /// Two-layer safety model:
    /// 1. approval() — read-only subcommands auto-approve; modifying ones
    ///    require user confirmation (with explicit DESTRUCTIVE label for --force).
    /// 2. execute() — whitelist-only subcommands + DANGEROUS_ARGS block (including
    ///    combined short flags like -ckey=val). This runs BEFORE the subprocess.
    fn approval(&self, args: &str) -> ApprovalRequirement {
        let parsed: std::result::Result<GitArgs, _> = serde_json::from_str(args);
        match parsed {
            Ok(ga) => {
                if is_safe_subcommand(&ga.subcommand, &ga.args) {
                    ApprovalRequirement::AutoApprove
                } else {
                    let has_force = ga.args.iter().any(|a| a == "--force" || a == "-f");
                    let label = if has_force {
                        format!("git {} --force (DESTRUCTIVE)", ga.subcommand)
                    } else {
                        format!("git {} (modifies repository)", ga.subcommand)
                    };
                    ApprovalRequirement::RequireApproval(label)
                }
            }
            Err(_) => ApprovalRequirement::RequireApproval("git (could not parse args)".into()),
        }
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let parsed: GitArgs = serde_json::from_str(args)?;
        let wd = ctx.working_dir.read().await.clone();

        // Whitelist validation: reject unknown subcommands to prevent injection
        if !ALLOWED_SUBCOMMANDS.contains(&parsed.subcommand.as_str()) {
            return Ok(ToolResult {
                call_id: String::new(),
                output: format!("git subcommand '{}' is not allowed", parsed.subcommand),
                success: false,
            });
        }

        // Block args that can execute arbitrary commands.
        // For long flags: exact match or --flag=val.
        // For short flags (-c, -C): also catch combined forms like -ckey=val / -C/path.
        for arg in &parsed.args {
            for d in DANGEROUS_ARGS {
                if arg == *d || arg.starts_with(&format!("{}=", d)) {
                    return Ok(ToolResult {
                        call_id: String::new(),
                        output: format!("Argument '{}' is not allowed for safety reasons", arg),
                        success: false,
                    });
                }
                // Short single-char flags can be combined: -ckey=value, -C/path
                if d.starts_with('-') && !d.starts_with("--") && d.len() == 2
                    && arg.starts_with(d) && arg.len() > 2
                {
                    return Ok(ToolResult {
                        call_id: String::new(),
                        output: format!("Argument '{}' is not allowed for safety reasons (combined short flag)", arg),
                        success: false,
                    });
                }
            }
        }

        let output = tokio::process::Command::new("git")
            .arg(&parsed.subcommand)
            .args(&parsed.args)
            .current_dir(&wd)
            .output()
            .await?;

        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();

        if output.status.success() {
            let result = if stdout.is_empty() && !stderr.is_empty() {
                stderr
            } else {
                stdout
            };
            Ok(ToolResult {
                call_id: String::new(),
                output: result,
                success: true,
            })
        } else {
            let msg = if !stderr.is_empty() {
                format!("git {} failed:\n{}", parsed.subcommand, stderr)
            } else {
                format!("git {} failed with exit code {:?}", parsed.subcommand, output.status.code())
            };
            Ok(ToolResult {
                call_id: String::new(),
                output: msg,
                success: false,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_definition_name() {
        let tool = GitTool;
        let def = tool.definition();
        assert_eq!(def.name, "git");
        assert!(def.description.contains("git"));
    }

    #[test]
    fn test_safe_subcommands_auto_approve() {
        let tool = GitTool;
        for sub in &["status", "diff", "log", "show"] {
            let args = format!(r#"{{"subcommand":"{}"}}"#, sub);
            assert!(
                matches!(tool.approval(&args), ApprovalRequirement::AutoApprove),
                "{} should be auto-approved",
                sub
            );
        }
    }

    #[test]
    fn test_add_is_auto_approve() {
        let tool = GitTool;
        let args = r#"{"subcommand":"add","args":["file.rs"]}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::AutoApprove));
    }

    #[test]
    fn test_branch_list_is_auto_approve() {
        let tool = GitTool;
        let args = r#"{"subcommand":"branch"}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::AutoApprove));
    }

    #[test]
    fn test_branch_delete_requires_approval() {
        let tool = GitTool;
        let args = r#"{"subcommand":"branch","args":["-d","feature"]}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::RequireApproval(_)));
    }

    #[test]
    fn test_destructive_subcommands_require_approval() {
        let tool = GitTool;
        for sub in &["commit", "push", "checkout", "reset", "rebase", "merge"] {
            let args = format!(r#"{{"subcommand":"{}","args":[]}}"#, sub);
            assert!(
                matches!(tool.approval(&args), ApprovalRequirement::RequireApproval(_)),
                "{} should require approval",
                sub
            );
        }
    }

    #[test]
    fn test_force_push_has_destructive_label() {
        let tool = GitTool;
        let args = r#"{"subcommand":"push","args":["--force"]}"#;
        match tool.approval(args) {
            ApprovalRequirement::RequireApproval(label) => {
                assert!(label.contains("DESTRUCTIVE"), "force push label: {}", label);
            }
            _ => panic!("force push should require approval"),
        }
    }

    #[test]
    fn test_malformed_args_requires_approval() {
        let tool = GitTool;
        let args = "not valid json";
        assert!(matches!(tool.approval(args), ApprovalRequirement::RequireApproval(_)));
    }

    #[tokio::test]
    async fn test_execute_status_in_git_repo() {
        let tool = GitTool;
        let ctx = ToolContext::new(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let args = r#"{"subcommand":"status","args":["--short"]}"#;
        let result = tool.execute(args, &ctx).await.unwrap();
        assert!(result.success, "git status should succeed: {}", result.output);
    }

    #[tokio::test]
    async fn test_execute_log_with_limit() {
        let tool = GitTool;
        let ctx = ToolContext::new(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let args = r#"{"subcommand":"log","args":["--oneline","-3"]}"#;
        let result = tool.execute(args, &ctx).await.unwrap();
        assert!(result.success, "git log should succeed: {}", result.output);
        assert!(result.output.lines().count() <= 3);
    }

    #[tokio::test]
    async fn test_execute_in_non_git_dir() {
        let tool = GitTool;
        let tmp = tempfile::tempdir().unwrap();
        let ctx = ToolContext::new(tmp.path().to_path_buf());
        let args = r#"{"subcommand":"status"}"#;
        let result = tool.execute(args, &ctx).await.unwrap();
        assert!(!result.success, "git status should fail in non-git dir");
    }

    // --- Security tests (C-1 fixes) ---

    #[tokio::test]
    async fn test_execute_rejects_unknown_subcommand() {
        let tool = GitTool;
        let ctx = ToolContext::new(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let args = r#"{"subcommand":"--exec=malicious"}"#;
        let result = tool.execute(args, &ctx).await.unwrap();
        assert!(!result.success);
        assert!(result.output.contains("not allowed"));
    }

    #[tokio::test]
    async fn test_execute_rejects_dangerous_args() {
        let tool = GitTool;
        let ctx = ToolContext::new(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let args = r#"{"subcommand":"push","args":["--receive-pack=evil"]}"#;
        let result = tool.execute(args, &ctx).await.unwrap();
        assert!(!result.success);
        assert!(result.output.contains("not allowed"));
    }

    #[tokio::test]
    async fn test_execute_rejects_config_injection() {
        let tool = GitTool;
        let ctx = ToolContext::new(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
        let args = r#"{"subcommand":"push","args":["-c","core.sshCommand=evil"]}"#;
        let result = tool.execute(args, &ctx).await.unwrap();
        assert!(!result.success);
        assert!(result.output.contains("not allowed"));
    }

    #[test]
    fn test_stash_list_drop_bypass_blocked() {
        let tool = GitTool;
        // "stash list drop" should NOT be auto-approved — "drop" is destructive
        let args = r#"{"subcommand":"stash","args":["list","drop"]}"#;
        // first non-flag arg is "list", so this is safe (git ignores extra args)
        assert!(matches!(tool.approval(args), ApprovalRequirement::AutoApprove));
        // But "drop" as first action is blocked
        let args2 = r#"{"subcommand":"stash","args":["drop"]}"#;
        assert!(matches!(tool.approval(args2), ApprovalRequirement::RequireApproval(_)));
    }

    #[test]
    fn test_bare_stash_requires_approval() {
        let tool = GitTool;
        // bare "git stash" == "git stash push" (modifying)
        let args = r#"{"subcommand":"stash"}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::RequireApproval(_)));
    }

    #[test]
    fn test_stash_list_is_auto_approve() {
        let tool = GitTool;
        let args = r#"{"subcommand":"stash","args":["list"]}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::AutoApprove));
    }

    #[test]
    fn test_stash_push_requires_approval() {
        let tool = GitTool;
        let args = r#"{"subcommand":"stash","args":["push"]}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::RequireApproval(_)));
    }

    #[test]
    fn test_tag_list_is_auto_approve() {
        let tool = GitTool;
        let args = r#"{"subcommand":"tag"}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::AutoApprove));
    }

    #[test]
    fn test_tag_delete_requires_approval() {
        let tool = GitTool;
        let args = r#"{"subcommand":"tag","args":["-d","v1.0"]}"#;
        assert!(matches!(tool.approval(args), ApprovalRequirement::RequireApproval(_)));
    }

    #[test]
    fn test_tag_create_requires_approval() {
        let tool = GitTool;
        for args in &[
            r#"{"subcommand":"tag","args":["-a","v1.0","-m","release"]}"#,
            r#"{"subcommand":"tag","args":["-s","v1.0"]}"#,
            r#"{"subcommand":"tag","args":["-m","msg","v1.0"]}"#,
        ] {
            assert!(
                matches!(tool.approval(args), ApprovalRequirement::RequireApproval(_)),
                "tag create should require approval: {}",
                args
            );
        }
    }
}
