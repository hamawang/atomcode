use anyhow::Result;
use std::path::{Path, PathBuf};
use std::process::Command;

/// File-level checkpoint manager for session rewind.
/// Stores snapshots of modified files at each turn boundary.
pub struct CheckpointManager {
    /// Base directory: .atomcode/checkpoints/<session-uuid>/
    base_dir: PathBuf,
}

impl CheckpointManager {
    /// Create a new checkpoint manager for a session.
    pub fn new(session_dir: PathBuf) -> Self {
        Self { base_dir: session_dir }
    }

    /// Create a checkpoint of the current working tree state.
    /// Copies all modified/new files to the checkpoint directory.
    pub fn create(&self, turn: usize, working_dir: &Path) -> Result<()> {
        let cp_dir = self.base_dir.join(turn.to_string());
        std::fs::create_dir_all(&cp_dir)?;

        // Get list of modified tracked files
        let modified = Self::get_modified_files(working_dir)?;
        // Get list of untracked files
        let untracked = Self::get_untracked_files(working_dir)?;

        let mut all_files = modified;
        all_files.extend(untracked);

        // Copy each file to checkpoint
        for rel_path in &all_files {
            let src = working_dir.join(rel_path);
            let dst = cp_dir.join(rel_path);
            if let Some(parent) = dst.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if src.exists() {
                std::fs::copy(&src, &dst)?;
            }
        }

        // Get git HEAD
        let head_sha = Self::get_head(working_dir);

        // Save meta
        let meta = serde_json::json!({
            "files": all_files,
            "head_sha": head_sha,
        });
        std::fs::write(cp_dir.join("meta.json"), serde_json::to_string_pretty(&meta)?)?;

        Ok(())
    }

    /// Restore files from a checkpoint.
    /// Also resets git HEAD if the checkpoint has a head_sha.
    pub fn restore_files(&self, turn: usize, working_dir: &Path) -> Result<()> {
        let cp_dir = self.base_dir.join(turn.to_string());
        if !cp_dir.exists() {
            return Err(anyhow::anyhow!("No checkpoint for turn {}", turn));
        }

        let meta_path = cp_dir.join("meta.json");
        let meta: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&meta_path)?)?;

        let files: Vec<String> = meta["files"]
            .as_array()
            .unwrap_or(&vec![])
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect();

        // Reset git HEAD first (reverts committed changes)
        if let Some(sha) = meta["head_sha"].as_str() {
            let _ = Command::new("git")
                .args(["reset", "--hard", sha])
                .current_dir(working_dir)
                .output();
        }

        // Restore snapshot files
        for rel_path in &files {
            let src = cp_dir.join(rel_path);
            let dst = working_dir.join(rel_path);
            if src.exists() {
                if let Some(parent) = dst.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::copy(&src, &dst)?;
            }
        }

        // Remove files that were created AFTER this checkpoint
        // (files in working tree but not in checkpoint and not in git at head_sha)
        // This is handled by git reset --hard for tracked files.
        // For untracked files created by AI, we need to check.
        // Simple approach: if a file exists in working tree but not in checkpoint
        // and not tracked by git at the checkpoint's HEAD, remove it.
        // Actually, git reset --hard handles tracked files. For untracked files
        // created by AI, we can't easily detect them without comparing.

        Ok(())
    }

    /// Check if a checkpoint exists for the given turn.
    pub fn has_checkpoint(&self, turn: usize) -> bool {
        self.base_dir.join(turn.to_string()).join("meta.json").exists()
    }

    fn get_modified_files(working_dir: &Path) -> Result<Vec<String>> {
        let output = Command::new("git")
            .args(["diff", "--name-only", "HEAD"])
            .current_dir(working_dir)
            .output()?;
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| l.to_string())
            .collect())
    }

    fn get_untracked_files(working_dir: &Path) -> Result<Vec<String>> {
        let output = Command::new("git")
            .args(["ls-files", "--others", "--exclude-standard"])
            .current_dir(working_dir)
            .output()?;
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| l.to_string())
            .collect())
    }

    fn get_head(working_dir: &Path) -> Option<String> {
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
}