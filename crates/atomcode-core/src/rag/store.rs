//! File system persistence for RAG — scan, hash, config snapshot.

use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::config::RagConfig;

/// Scan project directory for source files, respecting .gitignore.
pub fn scan_project_files(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let walker = ignore::WalkBuilder::new(root)
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .build();

    for entry in walker {
        let entry = entry?;
        if !entry.file_type().map(|ft| ft.is_file()).unwrap_or(false) {
            continue;
        }
        let path = entry.path();

        if is_source_file(path) {
            if let Ok(meta) = path.metadata() {
                if meta.len() > 1_000_000 {
                    continue;
                }
            }
            files.push(path.to_path_buf());
        }
    }

    Ok(files)
}

fn is_source_file(path: &Path) -> bool {
    let ext = match path.extension().and_then(|e| e.to_str()) {
        Some(e) => e,
        None => return false,
    };
    matches!(
        ext,
        "rs" | "py" | "js" | "ts" | "jsx" | "tsx" | "mjs" | "cjs" | "mts" | "cts"
            | "go" | "java" | "c" | "h" | "cpp" | "cc" | "cxx" | "hpp"
            | "cs" | "rb" | "php" | "swift" | "kt" | "scala"
            | "html" | "css" | "scss" | "less"
            | "md" | "txt" | "json" | "yaml" | "yml" | "toml"
            | "sh" | "bash" | "zsh" | "fish"
            | "sql" | "proto" | "graphql" | "tf"
    )
}

/// Ensure a directory exists.
pub fn ensure_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)
        .with_context(|| format!("Failed to create directory: {}", path.display()))
}

/// Calculate directory size in bytes.
pub fn dir_size(path: &Path) -> Result<u64> {
    let mut total = 0u64;
    if path.exists() {
        for entry in walkdir::WalkDir::new(path) {
            let entry = entry?;
            if entry.file_type().is_file() {
                total += entry.metadata()?.len();
            }
        }
    }
    Ok(total)
}

/// Save file hashes for incremental sync.
pub fn save_file_hashes(dir: &Path, hashes: &HashMap<PathBuf, String>) -> Result<()> {
    let path = dir.join("file_hashes.json");
    let json = serde_json::to_string_pretty(hashes)?;
    std::fs::write(&path, json)?;
    Ok(())
}

/// Load file hashes.
pub fn load_file_hashes(dir: &Path) -> Result<HashMap<PathBuf, String>> {
    let path = dir.join("file_hashes.json");
    if !path.exists() {
        return Ok(HashMap::new());
    }
    let json = std::fs::read_to_string(&path)?;
    let hashes: HashMap<PathBuf, String> = serde_json::from_str(&json)?;
    Ok(hashes)
}

/// Save config snapshot (for validation on load).
pub fn save_config_snapshot(dir: &Path, config: &RagConfig, dimension: usize) -> Result<()> {
    let path = dir.join("config.json");
    let snapshot = serde_json::json!({
        "chunk_size": config.chunk_size,
        "chunk_overlap": config.chunk_overlap,
        "embedding_backend": config.embedding.backend,
        "embedding_model": config.embedding.model,
        "dimension": dimension,
    });
    std::fs::write(&path, serde_json::to_string_pretty(&snapshot)?)?;
    Ok(())
}

/// Load and validate config snapshot.
pub fn load_config_snapshot(dir: &Path) -> Result<Option<ConfigSnapshot>> {
    let path = dir.join("config.json");
    if !path.exists() {
        return Ok(None);
    }
    let json = std::fs::read_to_string(&path)?;
    let snapshot: ConfigSnapshot = serde_json::from_str(&json)?;
    Ok(Some(snapshot))
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct ConfigSnapshot {
    pub chunk_size: usize,
    pub chunk_overlap: usize,
    pub embedding_backend: String,
    pub embedding_model: String,
    pub dimension: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_source_file_rs() {
        assert!(is_source_file(Path::new("main.rs")));
        assert!(is_source_file(Path::new("app.py")));
        assert!(!is_source_file(Path::new("image.png")));
        assert!(!is_source_file(Path::new("Makefile")));
    }
}
