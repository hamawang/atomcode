use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

// Like Java: @Data + Jackson annotations (serde for JSON persistence)
#[derive(Debug, Clone, Serialize, Deserialize)]
// Like Java: POJO representing the marketplaces.json state file
pub struct MarketplacesFile {
    pub version: u32,
    #[serde(default)]
    // Like Java: TreeMap<String, MarketplaceEntry> (sorted by key)
    pub marketplaces: BTreeMap<String, MarketplaceEntry>,
}

// Like Java: default constructor / factory for versioned state file
impl Default for MarketplacesFile {
    fn default() -> Self {
        Self {
            version: 1,
            marketplaces: BTreeMap::new(),
        }
    }
}

// Like Java: @Data POJO representing a single marketplace entry in state
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketplaceEntry {
    pub source: String,
    pub added_at: String,
    pub git_commit: String,
    #[serde(default)]
    // Like Java: List<String> (JSON array, default = empty list)
    pub plugins: Vec<String>,
}

// Like Java: @Data POJO representing the installed_plugins.json state file
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledPluginsFile {
    pub version: u32,
    #[serde(default)]
    // Like Java: TreeMap<String, InstalledPluginEntry> (sorted by plugin key)
    pub plugins: BTreeMap<String, InstalledPluginEntry>,
}

// Like Java: default constructor (empty map, version=1)
impl Default for InstalledPluginsFile {
    fn default() -> Self {
        Self {
            version: 1,
            plugins: BTreeMap::new(),
        }
    }
}

// Like Java: @Data POJO representing a single installed plugin entry
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledPluginEntry {
    pub marketplace: String,
    pub plugin: String,
    /// Relative to `~/.atomcode/plugins/` (e.g. `marketplaces/foo/plugin-a`).
    pub plugin_dir: String,
    pub installed_at: String,
}

// Like Java: method returning Result (checked exception, defaults on missing file)
pub fn load_marketplaces_file(path: &Path) -> Result<MarketplacesFile> {
    if !path.exists() {
        return Ok(MarketplacesFile::default());
    }
    let raw = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    // Like Java: Jackson ObjectMapper.readValue() — deserialize JSON to POJO
    let parsed: MarketplacesFile =
        serde_json::from_str(&raw).with_context(|| format!("parse {}", path.display()))?;
    Ok(parsed)
}

// Like Java: method returning Result (checked exception for IO/write operations)
pub fn save_marketplaces_file(path: &Path, file: &MarketplacesFile) -> Result<()> {
    // Like Java: if (parent != null) { parent.mkdirs(); } — Optional null check
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    // Like Java: Jackson ObjectMapper.writeValueAsString() — serialize POJO to JSON
    let raw = serde_json::to_string_pretty(file)?;
    std::fs::write(path, raw)?;
    Ok(())
}

// Like Java: method returning Result (checked exception, defaults on missing file)
pub fn load_installed_plugins_file(path: &Path) -> Result<InstalledPluginsFile> {
    if !path.exists() {
        return Ok(InstalledPluginsFile::default());
    }
    let raw = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    // Like Java: Jackson ObjectMapper.readValue() — deserialize JSON
    let parsed: InstalledPluginsFile =
        serde_json::from_str(&raw).with_context(|| format!("parse {}", path.display()))?;
    Ok(parsed)
}

// Like Java: method returning Result (checked exception for write ops)
pub fn save_installed_plugins_file(path: &Path, file: &InstalledPluginsFile) -> Result<()> {
    // Like Java: if (parent != null) { parent.mkdirs(); }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    // Like Java: Jackson ObjectMapper.writerWithDefaultPrettyPrinter().writeValueAsString()
    let raw = serde_json::to_string_pretty(file)?;
    std::fs::write(path, raw)?;
    Ok(())
}

/// Build the canonical `<plugin>@<marketplace>` key.
pub fn plugin_id(plugin: &str, marketplace: &str) -> String {
    format!("{}@{}", plugin, marketplace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_marketplaces_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("mp.json");
        let mut f = MarketplacesFile::default();
        f.marketplaces.insert(
            "x".into(),
            MarketplaceEntry {
                source: "https://e/r.git".into(),
                added_at: "now".into(),
                git_commit: "abc".into(),
                plugins: vec!["p".into()],
            },
        );
        save_marketplaces_file(&path, &f).unwrap();
        let loaded = load_marketplaces_file(&path).unwrap();
        assert_eq!(loaded.marketplaces.len(), 1);
        assert_eq!(loaded.marketplaces["x"].git_commit, "abc");
    }

    #[test]
    fn missing_file_returns_default() {
        let tmp = tempfile::tempdir().unwrap();
        let f = load_marketplaces_file(&tmp.path().join("none")).unwrap();
        assert!(f.marketplaces.is_empty());
        let f = load_installed_plugins_file(&tmp.path().join("none")).unwrap();
        assert!(f.plugins.is_empty());
    }

    #[test]
    fn plugin_id_format() {
        assert_eq!(plugin_id("a", "b"), "a@b");
    }
}
