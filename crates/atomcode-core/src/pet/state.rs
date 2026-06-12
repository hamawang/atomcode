//! 宠物灵魂状态（Soul）：持久化到 ~/.atomcode/pet/state.json。

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::config::Config;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PetState {
    #[serde(default)]
    pub anon_id: Option<String>,
    #[serde(default)]
    pub hatched: bool,
    #[serde(default)]
    pub custom_name: Option<String>,
    #[serde(default)]
    pub muted: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub last_remark_at: i64,
}

impl PetState {
    pub fn default_path() -> PathBuf {
        Config::config_dir().join("pet").join("state.json")
    }

    /// 读状态；任何错误（缺文件/损坏）都降级为默认，绝不报错。
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    /// 原子写（temp + rename），自动建父目录。Unix 走 rename，Windows 退化直写。
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create pet dir {}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(self).context("serialize pet state")?;

        #[cfg(unix)]
        {
            let tmp = temp_path(path);
            std::fs::write(&tmp, json.as_bytes())
                .with_context(|| format!("write temp pet state {}", tmp.display()))?;
            std::fs::rename(&tmp, path)
                .with_context(|| format!("atomic rename pet state to {}", path.display()))?;
        }
        #[cfg(not(unix))]
        {
            std::fs::write(path, json.as_bytes())
                .with_context(|| format!("write pet state {}", path.display()))?;
        }
        Ok(())
    }
}

#[cfg(unix)]
fn temp_path(path: &Path) -> PathBuf {
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("state.json");
    path.with_file_name(format!(".{name}.{pid}.{nanos}.tmp"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn load_missing_file_returns_default() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("pet").join("state.json");
        let s = PetState::load(&path);
        assert_eq!(s, PetState::default());
        assert!(!s.hatched);
    }

    #[test]
    fn save_then_load_roundtrips() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("pet").join("state.json");
        let mut s = PetState::default();
        s.hatched = true;
        s.custom_name = Some("阿龟".to_string());
        s.muted = true;
        s.last_remark_at = 1_700_000_000;
        s.save(&path).unwrap();

        let loaded = PetState::load(&path);
        assert_eq!(loaded, s);
    }

    #[test]
    fn load_corrupt_file_returns_default() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("state.json");
        std::fs::write(&path, "{ not valid json").unwrap();
        assert_eq!(PetState::load(&path), PetState::default());
    }
}
