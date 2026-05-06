//! Lightweight git checkpoints for edit rollback.
//!
//! Uses `git stash create` to snapshot the working tree WITHOUT modifying
//! the stash list or working tree. Rollback via `git stash apply <ref>`.

use std::path::Path;
use std::process::Command;

/// Create a checkpoint. Returns SHA if there are uncommitted changes, None if clean.
pub fn create_checkpoint(working_dir: &Path) -> Option<String> {
    // Check if git repo
    let is_git = Command::new("git")
        .args(["rev-parse", "--git-dir"])
        .current_dir(working_dir)
        .output()
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !is_git {
        return None;
    }

    // git stash create: creates stash commit, returns SHA. Empty if clean.
    let output = Command::new("git")
        .args(["stash", "create"])
        .current_dir(working_dir)
        .output()
        .ok()?;

    let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if sha.is_empty() {
        None
    } else {
        Some(sha)
    }
}

/// Get the current git HEAD commit SHA. Returns None if not in a git repo.
pub fn get_head_commit(working_dir: &Path) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(working_dir)
        .output()
        .ok()?;

    if output.status.success() {
        let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if sha.is_empty() { None } else { Some(sha) }
    } else {
        None
    }
}

/// Auto-commit dirty state with a snapshot message.
/// Returns Ok(()) always (clean tree is a no-op).
pub fn auto_commit_snapshot(working_dir: &Path, turn_index: usize) -> Result<(), String> {
    let is_git = Command::new("git")
        .args(["rev-parse", "--git-dir"])
        .current_dir(working_dir)
        .output()
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !is_git {
        return Ok(());
    }

    // Check if dirty
    let status = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(working_dir)
        .output()
        .map_err(|e| format!("git status failed: {}", e))?;

    if status.stdout.is_empty() {
        return Ok(());
    }

    // Stage all
    Command::new("git")
        .args(["add", "-A"])
        .current_dir(working_dir)
        .output()
        .map_err(|e| format!("git add failed: {}", e))?;

    // Commit with --no-verify to skip hooks
    let msg = format!("[atomcode:pre-turn-{}] snapshot", turn_index);
    Command::new("git")
        .args(["commit", "-m", &msg, "--no-verify"])
        .current_dir(working_dir)
        .output()
        .map_err(|e| format!("git commit failed: {}", e))?;

    Ok(())
}

/// Hard reset to a specific commit. This reverts ALL changes (committed and uncommitted).
pub fn reset_to_commit(working_dir: &Path, sha: &str) -> Result<(), String> {
    let output = Command::new("git")
        .args(["reset", "--hard", sha])
        .current_dir(working_dir)
        .output()
        .map_err(|e| format!("git reset failed: {}", e))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!("git reset --hard failed: {}", stderr))
    }
}

/// Restore a checkpoint. Returns Ok(()) on success.
pub fn restore_checkpoint(working_dir: &Path, sha: &str) -> Result<(), String> {
    // Check if git repo
    let is_git = Command::new("git")
        .args(["rev-parse", "--git-dir"])
        .current_dir(working_dir)
        .output()
        .ok()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !is_git {
        return Err("not a git repository".to_string());
    }

    let output = Command::new("git")
        .args(["stash", "apply", "--index", sha])
        .current_dir(working_dir)
        .output()
        .map_err(|e| format!("git stash apply failed: {}", e))?;

    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!("git stash apply failed: {}", stderr))
    }
}
