//! Settings infrastructure — loads and merges global + project-level settings.json.
//!
//! Global: `~/.atomcode/settings.json`
//! Project: `<working_dir>/.atomcode/settings.json`

pub mod hooks;
pub mod permissions;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use self::hooks::HookDef;

/// Top-level settings structure.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub permissions: PermissionSettings,
    #[serde(default)]
    pub hooks: HookSettings,
    /// Projects whose hooks have been trusted by the user.
    #[serde(default)]
    pub trusted_projects: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PermissionSettings {
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub deny: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HookSettings {
    #[serde(default, rename = "PreToolUse")]
    pub pre_tool_use: Vec<HookDef>,
    #[serde(default, rename = "PostToolUse")]
    pub post_tool_use: Vec<HookDef>,
}

impl Settings {
    /// Load settings from a JSON file. Returns default if file doesn't exist or is malformed.
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_else(|e| {
                eprintln!(
                    "[settings] warning: failed to parse {}: {}",
                    path.display(),
                    e
                );
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// Save settings to a JSON file.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }

    /// Merge project-level settings into this (global) settings.
    /// - Permission allow/deny lists are unioned.
    /// - Hook lists are appended (project hooks run after global hooks).
    /// - If `trust_hooks` is false, project hooks are skipped.
    pub fn merge_project(&mut self, project: &Settings, trust_hooks: bool) {
        // Union permission lists
        for pattern in &project.permissions.allow {
            if !self.permissions.allow.contains(pattern) {
                self.permissions.allow.push(pattern.clone());
            }
        }
        for pattern in &project.permissions.deny {
            if !self.permissions.deny.contains(pattern) {
                self.permissions.deny.push(pattern.clone());
            }
        }

        // Append project hooks (only if trusted)
        if trust_hooks {
            self.hooks
                .pre_tool_use
                .extend(project.hooks.pre_tool_use.clone());
            self.hooks
                .post_tool_use
                .extend(project.hooks.post_tool_use.clone());
        }
    }

    /// Check if a project path is in the trusted list.
    /// Uses canonicalized paths to avoid false negatives from symlinks or relative paths.
    /// If canonicalize fails (path doesn't exist yet, permission denied, etc.) we
    /// fall back to the raw path — this is safe because a non-canonical miss just
    /// means the project won't be trusted (fail-closed), never a false grant.
    pub fn is_project_trusted(&self, project_path: &Path) -> bool {
        let canonical = std::fs::canonicalize(project_path)
            .unwrap_or_else(|_| project_path.to_path_buf());
        let path_str = canonical.to_string_lossy();
        self.trusted_projects
            .iter()
            .any(|p| p == path_str.as_ref())
    }

    /// Add a project path to the trusted list and save.
    pub fn trust_project(&mut self, project_path: &Path, save_path: &Path) {
        let canonical = std::fs::canonicalize(project_path)
            .unwrap_or_else(|_| project_path.to_path_buf());
        let path_str = canonical.to_string_lossy().to_string();
        if !self.trusted_projects.contains(&path_str) {
            self.trusted_projects.push(path_str);
            if let Err(e) = self.save(save_path) {
                eprintln!("[settings] warning: failed to save trust decision: {}", e);
            }
        }
    }

    /// Path to global settings file.
    pub fn global_path() -> PathBuf {
        crate::config::Config::config_dir().join("settings.json")
    }

    /// Path to project-level settings file.
    pub fn project_path(working_dir: &Path) -> PathBuf {
        working_dir.join(".atomcode").join("settings.json")
    }

    /// Load and merge global + project settings.
    pub fn load_merged(working_dir: &Path) -> Self {
        let global_path = Self::global_path();
        let project_path = Self::project_path(working_dir);

        let mut settings = Self::load(&global_path);

        if project_path.exists() {
            let project_settings = Self::load(&project_path);
            let has_hooks = !project_settings.hooks.pre_tool_use.is_empty()
                || !project_settings.hooks.post_tool_use.is_empty();
            let trust_hooks = !has_hooks || settings.is_project_trusted(working_dir);

            settings.merge_project(&project_settings, trust_hooks);
        }

        settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_settings() {
        let s = Settings::default();
        assert!(s.permissions.allow.is_empty());
        assert!(s.permissions.deny.is_empty());
        assert!(s.hooks.pre_tool_use.is_empty());
        assert!(s.hooks.post_tool_use.is_empty());
    }

    #[test]
    fn test_load_nonexistent_returns_default() {
        let s = Settings::load(Path::new("/nonexistent/settings.json"));
        assert!(s.permissions.allow.is_empty());
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.json");

        let mut s = Settings::default();
        s.permissions.allow.push("bash(npm)".to_string());
        s.permissions.deny.push("bash(rm)".to_string());
        s.save(&path).unwrap();

        let loaded = Settings::load(&path);
        assert_eq!(loaded.permissions.allow, vec!["bash(npm)"]);
        assert_eq!(loaded.permissions.deny, vec!["bash(rm)"]);
    }

    #[test]
    fn test_merge_project_unions_permissions() {
        let mut global = Settings::default();
        global.permissions.allow.push("read_file".to_string());

        let mut project = Settings::default();
        project.permissions.allow.push("git".to_string());
        project.permissions.deny.push("bash(rm)".to_string());

        global.merge_project(&project, true);
        assert_eq!(global.permissions.allow, vec!["read_file", "git"]);
        assert_eq!(global.permissions.deny, vec!["bash(rm)"]);
    }

    #[test]
    fn test_merge_project_deduplicates() {
        let mut global = Settings::default();
        global.permissions.allow.push("git".to_string());

        let mut project = Settings::default();
        project.permissions.allow.push("git".to_string());

        global.merge_project(&project, true);
        assert_eq!(global.permissions.allow, vec!["git"]);
    }

    #[test]
    fn test_merge_project_skips_untrusted_hooks() {
        let mut global = Settings::default();

        let mut project = Settings::default();
        project.hooks.pre_tool_use.push(HookDef {
            matcher: "bash".to_string(),
            command: "echo test".to_string(),
            timeout: None,
        });

        global.merge_project(&project, false);
        assert!(global.hooks.pre_tool_use.is_empty());

        global.merge_project(&project, true);
        assert_eq!(global.hooks.pre_tool_use.len(), 1);
    }

    #[test]
    fn test_trust_project() {
        let tmp = tempfile::tempdir().unwrap();
        let settings_path = tmp.path().join("settings.json");
        let project_path = tmp.path().join("my-project");

        let mut s = Settings::default();
        assert!(!s.is_project_trusted(&project_path));

        s.trust_project(&project_path, &settings_path);
        assert!(s.is_project_trusted(&project_path));

        // Verify it persists
        let loaded = Settings::load(&settings_path);
        assert!(loaded.is_project_trusted(&project_path));
    }

    #[test]
    fn test_parse_full_settings_json() {
        let json = r#"{
            "permissions": {
                "allow": ["bash(npm)", "git"],
                "deny": ["bash(rm)"]
            },
            "hooks": {
                "PreToolUse": [
                    { "matcher": "edit_file", "command": "cargo fmt --check", "timeout": 30 }
                ],
                "PostToolUse": [
                    { "matcher": "*", "command": "echo done" }
                ]
            },
            "trusted_projects": ["/home/user/project"]
        }"#;

        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.permissions.allow.len(), 2);
        assert_eq!(s.permissions.deny.len(), 1);
        assert_eq!(s.hooks.pre_tool_use.len(), 1);
        assert_eq!(s.hooks.pre_tool_use[0].matcher, "edit_file");
        assert_eq!(s.hooks.pre_tool_use[0].timeout, Some(30));
        assert_eq!(s.hooks.post_tool_use.len(), 1);
        assert_eq!(s.trusted_projects, vec!["/home/user/project"]);
    }
}
