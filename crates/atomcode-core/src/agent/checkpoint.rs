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
    /// Removes files that were created AFTER this checkpoint.
    pub fn restore_files(&self, turn: usize, working_dir: &Path) -> Result<()> {
        let cp_dir = self.base_dir.join(turn.to_string());
        if !cp_dir.exists() {
            return Err(anyhow::anyhow!("No checkpoint for turn {}", turn));
        }

        let meta_path = cp_dir.join("meta.json");
        let meta: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&meta_path)?)?;

        let checkpoint_files: Vec<String> = meta["files"]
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
        for rel_path in &checkpoint_files {
            let src = cp_dir.join(rel_path);
            let dst = working_dir.join(rel_path);
            if src.exists() {
                if let Some(parent) = dst.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::copy(&src, &dst)?;
            }
        }

        // Remove files that were created AFTER this checkpoint.
        // These are untracked files that exist now but weren't in the checkpoint
        // and aren't tracked by git at the checkpoint's HEAD.
        let current_files = Self::get_all_files(working_dir)?;
        let checkpoint_set: std::collections::HashSet<&str> =
            checkpoint_files.iter().map(|s| s.as_str()).collect();

        for file in current_files {
            if checkpoint_set.contains(file.as_str()) {
                continue; // File was in checkpoint, keep it
            }
            // Check if file is tracked by git at the checkpoint's HEAD
            let tracked = Command::new("git")
                .args(["ls-files", "--error-unmatch", &file])
                .current_dir(working_dir)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            if !tracked {
                // File was created after checkpoint, remove it
                let _ = std::fs::remove_file(working_dir.join(&file));
            }
        }

        Ok(())
    }

    /// Get all files in the working directory (relative paths).
    fn get_all_files(working_dir: &Path) -> Result<Vec<String>> {
        let output = Command::new("git")
            .args(["ls-files", "--cached", "--others", "--exclude-standard"])
            .current_dir(working_dir)
            .output()?;
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| l.to_string())
            .collect())
    }

    /// Update a checkpoint with the current working tree state.
    /// Called after a turn completes to capture AI-made changes.
    pub fn update(&self, turn: usize, working_dir: &Path) -> Result<()> {
        let cp_dir = self.base_dir.join(turn.to_string());
        if !cp_dir.exists() {
            // No checkpoint yet, create one
            return self.create(turn, working_dir);
        }

        // Get current modified + untracked files
        let modified = Self::get_modified_files(working_dir)?;
        let untracked = Self::get_untracked_files(working_dir)?;
        let mut all_files = modified;
        all_files.extend(untracked);

        // Copy each file to checkpoint (overwrite existing)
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

        // Update meta (keep original head_sha)
        let meta_path = cp_dir.join("meta.json");
        let mut meta: serde_json::Value = if meta_path.exists() {
            serde_json::from_str(&std::fs::read_to_string(&meta_path)?)?
        } else {
            serde_json::json!({})
        };

        // Merge files (don't lose files from the original checkpoint)
        let existing_files: std::collections::HashSet<String> = meta["files"]
            .as_array()
            .unwrap_or(&vec![])
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect();
        let mut merged_files: Vec<String> = existing_files.into_iter().collect();
        for f in &all_files {
            if !merged_files.contains(f) {
                merged_files.push(f.clone());
            }
        }

        meta["files"] = serde_json::json!(merged_files);
        std::fs::write(meta_path, serde_json::to_string_pretty(&meta)?)?;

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