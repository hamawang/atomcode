use anyhow::{bail, Result};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::json;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{ApprovalRequirement, Tool, ToolContext, ToolDef, ToolResult};

pub struct ApplyPatchTool;

#[derive(Deserialize)]
struct ApplyPatchArgs {
    patch: String,
}

#[derive(Debug, Clone)]
enum PatchOp {
    Add {
        path: String,
        lines: Vec<String>,
    },
    Delete {
        path: String,
    },
    Update {
        path: String,
        move_to: Option<String>,
        hunks: Vec<Hunk>,
    },
}

#[derive(Debug, Clone)]
struct Hunk {
    lines: Vec<PatchLine>,
}

#[derive(Debug, Clone, Eq, PartialEq)]
enum PatchLine {
    Context(String),
    Remove(String),
    Add(String),
}

#[async_trait]
impl Tool for ApplyPatchTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "apply_patch",
            description: "Apply a deterministic unified patch. Use for precise multi-line edits when edit_file would be ambiguous. The patch must start with '*** Begin Patch' and end with '*** End Patch'.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "patch": {
                        "type": "string",
                        "description": "Patch text with *** Begin Patch / *** End Patch and one or more file hunks"
                    }
                },
                "required": ["patch"]
            }),
        }
    }

    fn approval(&self, args: &str) -> ApprovalRequirement {
        let parsed = match serde_json::from_str::<ApplyPatchArgs>(args) {
            Ok(parsed) => parsed,
            Err(_) => {
                return ApprovalRequirement::RequireApproval(
                    "Could not parse apply_patch arguments for safety check.".to_string(),
                )
            }
        };

        match parse_patch(&parsed.patch) {
            Ok(ops) => {
                if ops.iter().any(op_has_sensitive_path) {
                    ApprovalRequirement::RequireApproval(
                        "Patch touches a sensitive path.".to_string(),
                    )
                } else {
                    ApprovalRequirement::AutoApprove
                }
            }
            Err(_) => ApprovalRequirement::RequireApproval(
                "Could not parse apply_patch patch for safety check.".to_string(),
            ),
        }
    }

    fn approval_with_context(&self, args: &str, ctx: &ToolContext) -> ApprovalRequirement {
        let base = self.approval(args);
        let parsed = match serde_json::from_str::<ApplyPatchArgs>(args) {
            Ok(parsed) => parsed,
            Err(_) => return base,
        };
        let ops = match parse_patch(&parsed.patch) {
            Ok(ops) => ops,
            Err(_) => return base,
        };
        let working_dir = match ctx.working_dir.try_read() {
            Ok(wd) => wd.clone(),
            Err(_) => return base,
        };

        ops.into_iter().fold(base, |acc, op| {
            op_paths(&op).into_iter().fold(acc, |inner_acc, path| {
                let next =
                    super::approval_for_path(path, &working_dir, super::ExternalPathAction::Write)
                        .unwrap_or_else(|_| {
                            ApprovalRequirement::RequireApproval(
                                "Could not resolve apply_patch path for safety check.".to_string(),
                            )
                        });
                strongest_approval(inner_acc, next)
            })
        })
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let parsed: ApplyPatchArgs = match serde_json::from_str(args) {
            Ok(parsed) => parsed,
            Err(err) => {
                return Ok(ToolResult {
                    call_id: String::new(),
                    output: format!(
                        "Error: {err}. Re-issue apply_patch with a valid JSON object containing `patch`."
                    ),
                    success: false,
                })
            }
        };

        let ops = match parse_patch(&parsed.patch) {
            Ok(ops) => ops,
            Err(err) => {
                return Ok(ToolResult {
                    call_id: String::new(),
                    output: format!("Patch parse error: {err:#}"),
                    success: false,
                })
            }
        };

        let working_dir = ctx.working_dir.read().await.clone();
        let mut changes: Vec<PlannedChange> = Vec::new();
        let mut seen_paths = HashSet::new();

        for op in ops {
            match op {
                PatchOp::Add { path, lines } => {
                    let access = match super::inspect_path_access(&path, &working_dir) {
                        Ok(access) => access,
                        Err(err) => {
                            return Ok(ToolResult {
                                call_id: String::new(),
                                output: err.to_string(),
                                success: false,
                            })
                        }
                    };
                    if !seen_paths.insert(access.path.clone()) {
                        return Ok(duplicate_file_result(&access.path));
                    }
                    if access.path.exists() {
                        return Ok(ToolResult {
                            call_id: String::new(),
                            output: format!(
                                "Patch did not apply: {} already exists",
                                access.path.display()
                            ),
                            success: false,
                        });
                    }
                    changes.push(PlannedChange::Write {
                        path: access.path,
                        content: join_added_file_lines(&lines),
                        created: true,
                    });
                }
                PatchOp::Delete { path } => {
                    let access = match super::inspect_path_access(&path, &working_dir) {
                        Ok(access) => access,
                        Err(err) => {
                            return Ok(ToolResult {
                                call_id: String::new(),
                                output: err.to_string(),
                                success: false,
                            })
                        }
                    };
                    if !seen_paths.insert(access.path.clone()) {
                        return Ok(duplicate_file_result(&access.path));
                    }
                    if !access.path.is_file() {
                        return Ok(ToolResult {
                            call_id: String::new(),
                            output: format!(
                                "Patch did not apply: {} is not a file",
                                access.path.display()
                            ),
                            success: false,
                        });
                    }
                    changes.push(PlannedChange::Delete { path: access.path });
                }
                PatchOp::Update {
                    path,
                    move_to,
                    hunks,
                } => {
                    let access = match super::inspect_path_access(&path, &working_dir) {
                        Ok(access) => access,
                        Err(err) => {
                            return Ok(ToolResult {
                                call_id: String::new(),
                                output: err.to_string(),
                                success: false,
                            })
                        }
                    };
                    if !seen_paths.insert(access.path.clone()) {
                        return Ok(duplicate_file_result(&access.path));
                    }
                    if !access.path.is_file() {
                        return Ok(ToolResult {
                            call_id: String::new(),
                            output: format!(
                                "Patch did not apply: {} is not a file",
                                access.path.display()
                            ),
                            success: false,
                        });
                    }
                    let old = match tokio::fs::read_to_string(&access.path).await {
                        Ok(content) => content,
                        Err(err) => {
                            return Ok(ToolResult {
                                call_id: String::new(),
                                output: format!(
                                    "Failed to read {}: {}",
                                    access.path.display(),
                                    err
                                ),
                                success: false,
                            })
                        }
                    };
                    let new = if hunks.is_empty() {
                        old
                    } else {
                        match apply_update_hunks(&old, &hunks) {
                            Ok(content) => content,
                            Err(err) => {
                                return Ok(ToolResult {
                                    call_id: String::new(),
                                    output: format!(
                                        "Patch did not apply to {}: {err:#}",
                                        access.path.display()
                                    ),
                                    success: false,
                                })
                            }
                        }
                    };

                    if let Some(move_to) = move_to {
                        let target = match super::inspect_path_access(&move_to, &working_dir) {
                            Ok(access) => access,
                            Err(err) => {
                                return Ok(ToolResult {
                                    call_id: String::new(),
                                    output: err.to_string(),
                                    success: false,
                                })
                            }
                        };
                        if target.path == access.path {
                            return Ok(ToolResult {
                                call_id: String::new(),
                                output: format!(
                                    "Patch did not apply: move destination is the same as source {}",
                                    access.path.display()
                                ),
                                success: false,
                            });
                        }
                        if !seen_paths.insert(target.path.clone()) {
                            return Ok(duplicate_file_result(&target.path));
                        }
                        if target.path.exists() {
                            return Ok(ToolResult {
                                call_id: String::new(),
                                output: format!(
                                    "Patch did not apply: move destination {} already exists",
                                    target.path.display()
                                ),
                                success: false,
                            });
                        }
                        changes.push(PlannedChange::MoveWrite {
                            from: access.path,
                            to: target.path,
                            content: new,
                        });
                    } else {
                        changes.push(PlannedChange::Write {
                            path: access.path,
                            content: new,
                            created: false,
                        });
                    }
                }
            }
        }

        let mut added = 0usize;
        let mut updated = 0usize;
        let mut moved = 0usize;
        let mut deleted = 0usize;
        for change in &changes {
            match change {
                PlannedChange::Write {
                    path,
                    content,
                    created,
                } => {
                    ctx.file_history
                        .lock()
                        .await
                        .backup_before_write(&path.to_string_lossy())
                        .await;
                    if let Err(message) = write_content(path, content).await {
                        return Ok(ToolResult {
                            call_id: String::new(),
                            output: message,
                            success: false,
                        });
                    }
                    ctx.notify_lsp_file_changed(path, content).await;
                    if *created {
                        added += 1;
                    } else {
                        updated += 1;
                    }
                }
                PlannedChange::Delete { path } => {
                    ctx.file_history
                        .lock()
                        .await
                        .backup_before_write(&path.to_string_lossy())
                        .await;
                    if let Err(err) = tokio::fs::remove_file(path).await {
                        return Ok(ToolResult {
                            call_id: String::new(),
                            output: format!("Failed to delete {}: {}", path.display(), err),
                            success: false,
                        });
                    }
                    deleted += 1;
                }
                PlannedChange::MoveWrite { from, to, content } => {
                    ctx.file_history
                        .lock()
                        .await
                        .backup_before_write(&from.to_string_lossy())
                        .await;
                    if let Err(message) = write_content(to, content).await {
                        return Ok(ToolResult {
                            call_id: String::new(),
                            output: message,
                            success: false,
                        });
                    }
                    if let Err(err) = tokio::fs::remove_file(from).await {
                        let _ = tokio::fs::remove_file(to).await;
                        return Ok(ToolResult {
                            call_id: String::new(),
                            output: format!(
                                "Failed to move {} to {}: {}",
                                from.display(),
                                to.display(),
                                err
                            ),
                            success: false,
                        });
                    }
                    ctx.notify_lsp_file_changed(to, content).await;
                    moved += 1;
                }
            }
        }

        Ok(ToolResult {
            call_id: String::new(),
            output: format_patch_summary(added, updated, moved, deleted),
            success: true,
        })
    }
}

enum PlannedChange {
    Write {
        path: PathBuf,
        content: String,
        created: bool,
    },
    Delete {
        path: PathBuf,
    },
    MoveWrite {
        from: PathBuf,
        to: PathBuf,
        content: String,
    },
}

fn duplicate_file_result(path: &std::path::Path) -> ToolResult {
    ToolResult {
        call_id: String::new(),
        output: format!(
            "Patch did not apply: multiple operations for {} are not supported",
            path.display()
        ),
        success: false,
    }
}

fn op_has_sensitive_path(op: &PatchOp) -> bool {
    op_paths(op).into_iter().any(super::is_sensitive_input_path)
}

fn op_paths(op: &PatchOp) -> Vec<&str> {
    match op {
        PatchOp::Add { path, .. } | PatchOp::Delete { path } => vec![path.as_str()],
        PatchOp::Update { path, move_to, .. } => {
            let mut paths = vec![path.as_str()];
            if let Some(move_to) = move_to {
                paths.push(move_to.as_str());
            }
            paths
        }
    }
}

async fn write_content(path: &Path, content: &str) -> std::result::Result<(), String> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|err| format!("Failed to create {}: {}", parent.display(), err))?;
    }
    tokio::fs::write(path, content)
        .await
        .map_err(|err| format!("Failed to write {}: {}", path.display(), err))
}

fn strongest_approval(
    left: ApprovalRequirement,
    right: ApprovalRequirement,
) -> ApprovalRequirement {
    match (left, right) {
        (ApprovalRequirement::RequireApprovalAlways(reason), _)
        | (_, ApprovalRequirement::RequireApprovalAlways(reason)) => {
            ApprovalRequirement::RequireApprovalAlways(reason)
        }
        (ApprovalRequirement::RequireApproval(reason), _)
        | (_, ApprovalRequirement::RequireApproval(reason)) => {
            ApprovalRequirement::RequireApproval(reason)
        }
        _ => ApprovalRequirement::AutoApprove,
    }
}

fn parse_patch(patch: &str) -> Result<Vec<PatchOp>> {
    let lines: Vec<&str> = patch
        .lines()
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .collect();
    if lines.first().copied() != Some("*** Begin Patch") {
        bail!("patch must start with *** Begin Patch");
    }
    let mut ops = Vec::new();
    let mut i = 1usize;
    while i < lines.len() {
        let line = lines[i];
        if line == "*** End Patch" {
            if ops.is_empty() {
                bail!("patch contains no file operations");
            }
            return Ok(ops);
        }

        if let Some(path) = line.strip_prefix("*** Update File: ") {
            i += 1;
            let mut move_to = None;
            if i < lines.len() {
                if let Some(path) = lines[i].strip_prefix("*** Move to: ") {
                    move_to = Some(path.to_string());
                    i += 1;
                }
            }
            let mut hunks = Vec::new();
            let mut hunk_lines = Vec::new();
            while i < lines.len() {
                let line = lines[i];
                if is_file_header(line) || line == "*** End Patch" {
                    break;
                }
                if line == "*** End of File" {
                    i += 1;
                    break;
                }
                if line == "@@" || line.starts_with("@@ ") {
                    if !hunk_lines.is_empty() {
                        hunks.push(Hunk {
                            lines: std::mem::take(&mut hunk_lines),
                        });
                    }
                    i += 1;
                    continue;
                }
                let Some((prefix, text)) = split_patch_line(line) else {
                    bail!("invalid empty patch line in update for {path}");
                };
                let patch_line = match prefix {
                    " " => PatchLine::Context(text.to_string()),
                    "-" => PatchLine::Remove(text.to_string()),
                    "+" => PatchLine::Add(text.to_string()),
                    _ => bail!("invalid patch line prefix {prefix:?} in update for {path}"),
                };
                hunk_lines.push(patch_line);
                i += 1;
            }
            if !hunk_lines.is_empty() {
                hunks.push(Hunk { lines: hunk_lines });
            }
            if hunks.is_empty() && move_to.is_none() {
                bail!("update for {path} contains no move or hunk lines");
            }
            ops.push(PatchOp::Update {
                path: path.to_string(),
                move_to,
                hunks,
            });
            continue;
        } else if let Some(path) = line.strip_prefix("*** Add File: ") {
            i += 1;
            let mut add_lines = Vec::new();
            while i < lines.len() {
                let line = lines[i];
                if is_file_header(line) || line == "*** End Patch" {
                    break;
                }
                let Some((prefix, text)) = split_patch_line(line) else {
                    bail!("invalid empty patch line in add for {path}");
                };
                if prefix != "+" {
                    bail!("add file lines must start with '+' for {path}");
                }
                add_lines.push(text.to_string());
                i += 1;
            }
            ops.push(PatchOp::Add {
                path: path.to_string(),
                lines: add_lines,
            });
            continue;
        } else if let Some(path) = line.strip_prefix("*** Delete File: ") {
            ops.push(PatchOp::Delete {
                path: path.to_string(),
            });
            i += 1;
            continue;
        } else {
            bail!("unsupported patch header: {line}");
        }
    }

    bail!("patch missing *** End Patch")
}

fn is_file_header(line: &str) -> bool {
    line.starts_with("*** Update File: ")
        || line.starts_with("*** Add File: ")
        || line.starts_with("*** Delete File: ")
}

fn split_patch_line(line: &str) -> Option<(&str, &str)> {
    line.is_char_boundary(1).then(|| line.split_at(1))
}

fn apply_update_hunks(content: &str, hunks: &[Hunk]) -> Result<String> {
    let trailing_newline = content.ends_with('\n');
    let mut lines = split_content_lines(content);
    let mut cursor = 0usize;

    for hunk in hunks {
        let old: Vec<String> = hunk
            .lines
            .iter()
            .filter_map(|line| match line {
                PatchLine::Context(text) | PatchLine::Remove(text) => Some(text.clone()),
                PatchLine::Add(_) => None,
            })
            .collect();
        if old.is_empty() {
            bail!("update hunk must include at least one context or removed line");
        }
        let replacement: Vec<String> = hunk
            .lines
            .iter()
            .filter_map(|line| match line {
                PatchLine::Context(text) | PatchLine::Add(text) => Some(text.clone()),
                PatchLine::Remove(_) => None,
            })
            .collect();

        let start = find_subsequence(&lines, &old, cursor)
            .ok_or_else(|| anyhow::anyhow!("hunk context was not found"))?;
        lines.splice(start..start + old.len(), replacement);
        cursor = start
            + hunk
                .lines
                .iter()
                .filter(|line| !matches!(line, PatchLine::Remove(_)))
                .count();
    }

    Ok(join_content_lines(&lines, trailing_newline))
}

fn split_content_lines(content: &str) -> Vec<String> {
    let mut lines: Vec<String> = content.split('\n').map(ToString::to_string).collect();
    if content.ends_with('\n') {
        lines.pop();
    }
    lines
}

fn join_content_lines(lines: &[String], trailing_newline: bool) -> String {
    let mut content = lines.join("\n");
    if trailing_newline {
        content.push('\n');
    }
    content
}

fn join_added_file_lines(lines: &[String]) -> String {
    if lines.is_empty() {
        String::new()
    } else {
        let mut content = lines.join("\n");
        content.push('\n');
        content
    }
}

fn format_patch_summary(added: usize, updated: usize, moved: usize, deleted: usize) -> String {
    let total = added + updated + moved + deleted;
    let noun = if total == 1 { "file" } else { "files" };
    format!(
        "Updated {total} {noun} (added {added}, modified {updated}, moved {moved}, deleted {deleted})."
    )
}

fn find_subsequence(haystack: &[String], needle: &[String], start_at: usize) -> Option<usize> {
    if needle.len() > haystack.len() {
        return None;
    }
    (start_at..=haystack.len().saturating_sub(needle.len()))
        .find(|&idx| haystack[idx..idx + needle.len()].iter().eq(needle.iter()))
}
