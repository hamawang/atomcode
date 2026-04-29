pub mod loader;
pub mod manifest;
pub mod registry;

use std::path::PathBuf;

use manifest::PluginManifest;

/// A loaded plugin with its manifest, root directory, and enabled state.
#[derive(Debug, Clone)]
pub struct Plugin {
    pub manifest: PluginManifest,
    pub root_dir: PathBuf,
    pub enabled: bool,
}
