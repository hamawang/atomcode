use std::path::Path;

use anyhow::Result;

use super::CodeGraph;

/// The gitignore content written into every `.atomcode/` directory so that
/// the entire auto-generated cache folder is ignored by Git without needing
/// an external `.gitignore` rule.
const ATOMCODE_GITIGNORE: &[u8] = b"*\n!.gitignore\n";

/// Serialize a CodeGraph to bytes using bincode.
pub fn serialize(graph: &CodeGraph) -> Result<Vec<u8>> {
    let bytes = bincode::serialize(graph)?;
    Ok(bytes)
}

/// Deserialize a CodeGraph from bytes.
pub fn deserialize(bytes: &[u8]) -> Result<CodeGraph> {
    let graph = bincode::deserialize(bytes)?;
    Ok(graph)
}

/// Load a CodeGraph from a file path. Returns an empty graph if the file
/// does not exist or cannot be parsed.
pub fn load(path: &Path) -> CodeGraph {
    match std::fs::read(path) {
        Ok(bytes) => deserialize(&bytes).unwrap_or_else(|_| CodeGraph::new()),
        Err(_) => CodeGraph::new(),
    }
}

/// Ensure a `.gitignore` exists under `dir` so that the auto-generated
/// `.atomcode/` cache folder is automatically excluded from Git tracking.
/// Returns an error if the write fails (e.g., permission denied, disk full,
/// or read-only filesystem).
fn ensure_gitignore(dir: &Path) -> Result<()> {
    let gitignore = dir.join(".gitignore");
    if !gitignore.exists() {
        std::fs::write(&gitignore, ATOMCODE_GITIGNORE)?;
    }
    Ok(())
}

/// Save a CodeGraph to a file, creating parent directories if needed.
/// Also writes `.atomcode/.gitignore` on first creation so the cache
/// directory is transparently ignored by Git.
pub fn save(graph: &CodeGraph, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        ensure_gitignore(parent)?;
    }
    let bytes = serialize(graph)?;
    std::fs::write(path, bytes)?;
    Ok(())
}
