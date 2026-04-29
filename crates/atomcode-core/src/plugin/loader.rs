use std::path::Path;

use crate::plugin::manifest::PluginManifest;
use crate::plugin::Plugin;
use crate::skill::SkillRegistry;

/// Scan `config_dir/plugins/*/` for plugin manifests (`plugin.toml` or
/// `plugin.json`). Each discovered plugin is returned with `enabled = true`
/// by default.
pub fn scan_plugins(config_dir: &Path) -> Vec<Plugin> {
    let plugins_dir = config_dir.join("plugins");
    if !plugins_dir.is_dir() {
        return Vec::new();
    }

    let entries = match std::fs::read_dir(&plugins_dir) {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };

    let mut plugins = Vec::new();
    for entry in entries.flatten() {
        let plugin_dir = entry.path();
        if !plugin_dir.is_dir() {
            continue;
        }

        // Try plugin.toml first, then plugin.json.
        let manifest_path = {
            let toml_path = plugin_dir.join("plugin.toml");
            let json_path = plugin_dir.join("plugin.json");
            if toml_path.exists() {
                toml_path
            } else if json_path.exists() {
                json_path
            } else {
                continue;
            }
        };

        match PluginManifest::load(&manifest_path) {
            Ok(manifest) => {
                plugins.push(Plugin {
                    manifest,
                    root_dir: plugin_dir,
                    enabled: true,
                });
            }
            Err(e) => {
                eprintln!("[plugin] skipping {}: {}", manifest_path.display(), e);
            }
        }
    }

    plugins
}

/// Load skills and commands declared in a plugin's manifest into the
/// given `SkillRegistry`.
///
/// For each entry in `manifest.skills`:
///   - If the resolved path is a directory containing `SKILL.md`, load
///     it as a directory-style skill (namespaced under the plugin name).
///   - Otherwise try loading as a flat `.md` command file.
///
/// For each entry in `manifest.commands`:
///   - Load as flat `.md` command files (namespaced under the plugin name).
pub fn load_plugin_skills(plugin: &Plugin, skill_registry: &mut SkillRegistry) {
    let namespace = Some(plugin.manifest.name.as_str());

    // Skills declared in manifest
    for rel in &plugin.manifest.skills {
        let path = plugin.root_dir.join(rel);
        if path.is_dir() {
            // Directory-style skill: expect SKILL.md inside
            skill_registry.load_skills_dir(&path, namespace);
        } else if path.is_file() {
            // Single .md file treated as a flat command
            if let Some(parent) = path.parent() {
                skill_registry.load_flat_commands(parent, namespace);
            }
        } else {
            // The path might be a directory of skills (like "skills/")
            // Try loading it as a skills directory
            skill_registry.load_skills_dir(&path, namespace);
        }
    }

    // Commands declared in manifest (flat .md files)
    for rel in &plugin.manifest.commands {
        let path = plugin.root_dir.join(rel);
        if path.is_file() {
            // Load the parent directory as flat commands
            if let Some(parent) = path.parent() {
                skill_registry.load_flat_commands(parent, namespace);
            }
        } else if path.is_dir() {
            skill_registry.load_flat_commands(&path, namespace);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_empty_dir_returns_empty() {
        let dir = tempfile::tempdir().unwrap();
        let result = scan_plugins(dir.path());
        assert!(result.is_empty());
    }

    #[test]
    fn scan_no_plugins_dir_returns_empty() {
        let dir = tempfile::tempdir().unwrap();
        // No plugins/ subdirectory
        let result = scan_plugins(dir.path());
        assert!(result.is_empty());
    }

    #[test]
    fn scan_discovers_toml_plugin() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins").join("my-plugin");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        std::fs::write(
            plugins_dir.join("plugin.toml"),
            r#"
name = "my-plugin"
version = "1.0.0"
description = "Test"
"#,
        )
        .unwrap();

        let result = scan_plugins(dir.path());
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].manifest.name, "my-plugin");
        assert!(result[0].enabled);
    }

    #[test]
    fn scan_discovers_json_plugin() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins").join("json-plug");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        std::fs::write(
            plugins_dir.join("plugin.json"),
            r#"{"name":"json-plug","version":"0.2.0"}"#,
        )
        .unwrap();

        let result = scan_plugins(dir.path());
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].manifest.name, "json-plug");
    }

    #[test]
    fn scan_prefers_toml_over_json() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins").join("dual");
        std::fs::create_dir_all(&plugins_dir).unwrap();
        std::fs::write(
            plugins_dir.join("plugin.toml"),
            r#"name = "from-toml"
version = "1.0.0"
"#,
        )
        .unwrap();
        std::fs::write(
            plugins_dir.join("plugin.json"),
            r#"{"name":"from-json","version":"1.0.0"}"#,
        )
        .unwrap();

        let result = scan_plugins(dir.path());
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].manifest.name, "from-toml");
    }

    #[test]
    fn load_plugin_skills_with_skill_dir() {
        let dir = tempfile::tempdir().unwrap();
        let skill_dir = dir.path().join("skills").join("deploy");
        std::fs::create_dir_all(&skill_dir).unwrap();
        std::fs::write(
            skill_dir.join("SKILL.md"),
            "---\ndescription: Deploy skill\n---\nDeploy stuff.",
        )
        .unwrap();

        let plugin = Plugin {
            manifest: PluginManifest {
                name: "test-plugin".to_string(),
                version: "0.1.0".to_string(),
                description: String::new(),
                skills: vec!["skills".to_string()],
                commands: vec![],
            },
            root_dir: dir.path().to_path_buf(),
            enabled: true,
        };

        let mut registry = SkillRegistry::new();
        load_plugin_skills(&plugin, &mut registry);

        // The skill should be loaded with the plugin namespace
        assert!(registry.get("test-plugin:deploy").is_some());
    }
}
