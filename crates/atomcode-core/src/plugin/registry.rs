use std::collections::HashMap;

use super::Plugin;

/// In-memory registry of loaded plugins, keyed by plugin name.
pub struct PluginRegistry {
    plugins: HashMap<String, Plugin>,
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self {
            plugins: HashMap::new(),
        }
    }

    /// Register (or replace) a plugin by its manifest name.
    pub fn register(&mut self, plugin: Plugin) {
        self.plugins.insert(plugin.manifest.name.clone(), plugin);
    }

    /// Lookup a plugin by name.
    pub fn get(&self, name: &str) -> Option<&Plugin> {
        self.plugins.get(name)
    }

    /// Iterate over all plugins regardless of enabled state.
    pub fn all(&self) -> impl Iterator<Item = &Plugin> {
        self.plugins.values()
    }

    /// Iterate over enabled plugins only.
    pub fn enabled(&self) -> impl Iterator<Item = &Plugin> {
        self.plugins.values().filter(|p| p.enabled)
    }

    /// Enable a plugin by name. Returns `false` if the name is not found.
    pub fn enable(&mut self, name: &str) -> bool {
        if let Some(p) = self.plugins.get_mut(name) {
            p.enabled = true;
            true
        } else {
            false
        }
    }

    /// Disable a plugin by name. Returns `false` if the name is not found.
    pub fn disable(&mut self, name: &str) -> bool {
        if let Some(p) = self.plugins.get_mut(name) {
            p.enabled = false;
            true
        } else {
            false
        }
    }

    /// Total number of registered plugins.
    pub fn count(&self) -> usize {
        self.plugins.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::manifest::PluginManifest;
    use std::path::PathBuf;

    fn sample_plugin(name: &str, enabled: bool) -> Plugin {
        Plugin {
            manifest: PluginManifest {
                name: name.to_string(),
                version: "0.1.0".to_string(),
                description: String::new(),
                skills: vec![],
                commands: vec![],
            },
            root_dir: PathBuf::from("/tmp/test"),
            enabled,
        }
    }

    #[test]
    fn register_and_get() {
        let mut reg = PluginRegistry::new();
        reg.register(sample_plugin("foo", true));
        assert!(reg.get("foo").is_some());
        assert!(reg.get("bar").is_none());
    }

    #[test]
    fn count_and_all() {
        let mut reg = PluginRegistry::new();
        assert_eq!(reg.count(), 0);
        reg.register(sample_plugin("a", true));
        reg.register(sample_plugin("b", false));
        assert_eq!(reg.count(), 2);
        assert_eq!(reg.all().count(), 2);
    }

    #[test]
    fn enabled_filter() {
        let mut reg = PluginRegistry::new();
        reg.register(sample_plugin("on", true));
        reg.register(sample_plugin("off", false));
        let names: Vec<_> = reg.enabled().map(|p| p.manifest.name.as_str()).collect();
        assert_eq!(names, vec!["on"]);
    }

    #[test]
    fn enable_disable() {
        let mut reg = PluginRegistry::new();
        reg.register(sample_plugin("x", false));
        assert!(!reg.get("x").unwrap().enabled);

        assert!(reg.enable("x"));
        assert!(reg.get("x").unwrap().enabled);

        assert!(reg.disable("x"));
        assert!(!reg.get("x").unwrap().enabled);

        // unknown name
        assert!(!reg.enable("nope"));
        assert!(!reg.disable("nope"));
    }
}
