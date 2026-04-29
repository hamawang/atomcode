use std::path::Path;

/// Plugin manifest parsed from `plugin.toml` or `plugin.json`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PluginManifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// Relative paths to skill directories or flat `.md` files within the plugin.
    #[serde(default)]
    pub skills: Vec<String>,
    /// Relative paths to command `.md` files within the plugin.
    #[serde(default)]
    pub commands: Vec<String>,
}

impl PluginManifest {
    /// Load a manifest from a `plugin.toml` or `plugin.json` file.
    pub fn load(path: &Path) -> Result<Self, String> {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read {}: {}", path.display(), e))?;

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");

        match ext {
            "toml" => toml::from_str(&content)
                .map_err(|e| format!("failed to parse {}: {}", path.display(), e)),
            "json" => serde_json::from_str(&content)
                .map_err(|e| format!("failed to parse {}: {}", path.display(), e)),
            other => Err(format!(
                "unsupported manifest format '{}' (expected .toml or .json): {}",
                other,
                path.display(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_toml_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plugin.toml");
        std::fs::write(
            &path,
            r#"
name = "my-plugin"
version = "0.1.0"
description = "A test plugin"
skills = ["skills/deploy"]
commands = ["commands/check.md"]
"#,
        )
        .unwrap();

        let m = PluginManifest::load(&path).unwrap();
        assert_eq!(m.name, "my-plugin");
        assert_eq!(m.version, "0.1.0");
        assert_eq!(m.description, "A test plugin");
        assert_eq!(m.skills, vec!["skills/deploy"]);
        assert_eq!(m.commands, vec!["commands/check.md"]);
    }

    #[test]
    fn parse_json_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plugin.json");
        std::fs::write(
            &path,
            r#"{"name":"json-plugin","version":"1.0.0"}"#,
        )
        .unwrap();

        let m = PluginManifest::load(&path).unwrap();
        assert_eq!(m.name, "json-plugin");
        assert_eq!(m.version, "1.0.0");
        assert!(m.skills.is_empty());
        assert!(m.commands.is_empty());
    }

    #[test]
    fn missing_file_returns_error() {
        let err = PluginManifest::load(std::path::Path::new("/nonexistent/plugin.toml"));
        assert!(err.is_err());
    }

    #[test]
    fn unsupported_extension_returns_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plugin.yaml");
        std::fs::write(&path, "name: x").unwrap();
        let err = PluginManifest::load(&path);
        assert!(err.is_err());
        assert!(err.unwrap_err().contains("unsupported"));
    }
}
