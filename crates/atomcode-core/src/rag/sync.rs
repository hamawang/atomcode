//! Incremental sync — detect dirty files and compute hashes.

use anyhow::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Compute blake3 hashes for a list of files.
pub fn compute_file_hashes(files: &[PathBuf]) -> Result<HashMap<PathBuf, String>> {
    let mut hashes = HashMap::new();
    for path in files {
        let content = std::fs::read(path)?;
        let hash = blake3::hash(&content).to_hex().to_string();
        hashes.insert(path.clone(), hash);
    }
    Ok(hashes)
}

/// Find files that have changed since last index.
///
/// Returns (dirty_files, deleted_files).
pub fn find_dirty_files(
    current_files: &[PathBuf],
    stored_hashes: &HashMap<PathBuf, String>,
) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut dirty = Vec::new();
    let mut deleted = Vec::new();

    for path in current_files {
        let content = match std::fs::read(path) {
            Ok(c) => c,
            Err(_) => continue,
        };
        let hash = blake3::hash(&content).to_hex().to_string();

        match stored_hashes.get(path) {
            Some(stored) if stored == &hash => {}
            _ => dirty.push(path.clone()),
        }
    }

    let current_set: std::collections::HashSet<&PathBuf> = current_files.iter().collect();
    for stored_path in stored_hashes.keys() {
        if !current_set.contains(stored_path) {
            deleted.push(stored_path.clone());
        }
    }

    (dirty, deleted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn compute_hashes_basic() {
        let dir = tempfile::tempdir().unwrap();
        let f1 = dir.path().join("a.txt");
        let f2 = dir.path().join("b.txt");
        fs::write(&f1, "hello").unwrap();
        fs::write(&f2, "world").unwrap();

        let hashes = compute_file_hashes(&[f1.clone(), f2.clone()]).unwrap();
        assert_eq!(hashes.len(), 2);
        assert!(hashes.contains_key(&f1));
        assert!(hashes.contains_key(&f2));
    }

    #[test]
    fn find_dirty_new_and_modified() {
        let dir = tempfile::tempdir().unwrap();
        let f1 = dir.path().join("a.txt");
        fs::write(&f1, "hello").unwrap();

        let hashes = compute_file_hashes(&[f1.clone()]).unwrap();

        let (dirty, deleted) = find_dirty_files(&[f1.clone()], &hashes);
        assert!(dirty.is_empty());
        assert!(deleted.is_empty());

        fs::write(&f1, "modified").unwrap();
        let (dirty, deleted) = find_dirty_files(&[f1.clone()], &hashes);
        assert_eq!(dirty.len(), 1);
        assert!(deleted.is_empty());
    }

    #[test]
    fn find_dirty_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let f1 = dir.path().join("a.txt");
        fs::write(&f1, "hello").unwrap();

        let hashes = compute_file_hashes(&[f1.clone()]).unwrap();

        fs::remove_file(&f1).unwrap();
        let (dirty, deleted) = find_dirty_files(&[], &hashes);
        assert!(dirty.is_empty());
        assert_eq!(deleted.len(), 1);
    }
}
