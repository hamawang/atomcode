//! `MemoryStore` — ported VERBATIM from `atomcode_core::config::memory` (the only
//! change: `global()` resolves the root via [`super::config_dir`] instead of
//! `Config::config_dir`, the standard L1 decoupling). Byte-compatible with
//! production's `memory.md` files: same `- ` bullet format, same 64KB tail-read cap,
//! same merged-prompt header and 4000-char truncation — old and new stacks read and
//! write the same memory (caveat for `sudo`: see [`super::config_dir`]).

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const MAX_MEMORY_FILE_SIZE: u64 = 64 * 1024;
const DEFAULT_CHAR_LIMIT: usize = 4000;

pub struct MemoryStore {
    path: PathBuf,
}

impl MemoryStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn global() -> Self {
        let dir = super::config_dir();
        Self::new(dir.join("memory.md"))
    }

    pub fn project(project_root: &Path) -> Self {
        Self::new(project_root.join(".atomcode").join("memory.md"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Vec<String> {
        let content = match fs::metadata(&self.path) {
            Ok(meta) => {
                if meta.len() > MAX_MEMORY_FILE_SIZE {
                    // SECURITY (issue #782): read ONLY the last ~64 KiB,
                    // not the whole file. The previous `fs::read` materialised
                    // the entire file into memory and then sliced the tail —
                    // a multi-GB memory file would OOM before the slice ran.
                    // Seek to near the end, read a bounded buffer, then find
                    // the next newline so we start on a line boundary (and
                    // don't split a UTF-8 char).
                    Self::read_tail_bounded(&self.path, MAX_MEMORY_FILE_SIZE)
                } else {
                    fs::read_to_string(&self.path).unwrap_or_default()
                }
            }
            Err(_) => return Vec::new(),
        };
        content
            .lines()
            .filter_map(|line| line.trim().strip_prefix("- ").map(str::to_string))
            .collect()
    }

    /// Read the last `cap` bytes of `path` WITHOUT materialising the whole file.
    ///
    /// Seeks to `len - cap` (clamped to 0), reads up to `cap` bytes, then advances
    /// to the next newline so the returned string starts on a line boundary and
    /// never mid-UTF-8. Returns an empty string on any IO error (mirrors the
    /// previous `unwrap_or_default()` semantics). See issue #782.
    fn read_tail_bounded(path: &Path, cap: u64) -> String {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(_) => return String::new(),
        };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len == 0 {
            return String::new();
        }
        let start = len.saturating_sub(cap);
        if f.seek(SeekFrom::Start(start)).is_err() {
            return String::new();
        }
        let to_read = (len - start) as usize;
        let mut buf = vec![0u8; to_read];
        // read_exact fails on a short read, but a partial read is still usable
        // — fall back to whatever we got.
        if f.read_exact(&mut buf).is_err() {
            let _ = f.read(&mut buf);
        }
        // Advance to the next newline so we start on a line boundary. If the
        // seek landed exactly on a newline (or at EOF), keep everything.
        let safe_start = buf
            .iter()
            .position(|&b| b == b'\n')
            .map(|pos| pos + 1)
            .unwrap_or(0);
        String::from_utf8_lossy(&buf[safe_start..]).to_string()

    pub fn append(&self, content: &str) -> io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }

        // Read existing content to check if we need a leading newline
        let existing = fs::read_to_string(&self.path).unwrap_or_default();
        let needs_newline = !existing.is_empty() && !existing.ends_with('\n');

        let mut file = fs::OpenOptions::new().create(true).append(true).open(&self.path)?;

        if needs_newline {
            writeln!(file)?;
        }
        writeln!(file, "- {}", content.trim())
    }

    pub fn remove_matching(&self, keyword: &str) -> io::Result<Vec<String>> {
        let content = fs::read_to_string(&self.path).unwrap_or_default();
        let keyword_lower = keyword.to_lowercase();
        let mut removed = Vec::new();
        let mut kept = Vec::new();

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("- ") && trimmed.to_lowercase().contains(&keyword_lower) {
                removed.push(trimmed[2..].to_string());
            } else {
                kept.push(line.to_string());
            }
        }

        if !removed.is_empty() {
            let mut out = kept.join("\n");
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            fs::write(&self.path, out)?;
        }

        Ok(removed)
    }

    pub fn find_matching(&self, keyword: &str) -> Vec<String> {
        let keyword_lower = keyword.to_lowercase();
        self.load()
            .into_iter()
            .filter(|entry| entry.to_lowercase().contains(&keyword_lower))
            .collect()
    }

    pub fn merged_for_prompt(global: &MemoryStore, project: &MemoryStore, project_name: &str) -> String {
        let global_entries = global.load();
        let project_entries = project.load();

        if global_entries.is_empty() && project_entries.is_empty() {
            return String::new();
        }

        let mut result = String::from(
            "=== MEMORY ===\nThe user has asked you to remember these facts and preferences:\n",
        );

        if !global_entries.is_empty() {
            result.push_str("\n[Global]\n");
            for entry in &global_entries {
                result.push_str(&format!("- {}\n", entry));
            }
        }

        if !project_entries.is_empty() {
            result.push_str(&format!("\n[Project: {}]\n", project_name));
            for entry in &project_entries {
                result.push_str(&format!("- {}\n", entry));
            }
        }

        if result.chars().count() > DEFAULT_CHAR_LIMIT {
            let truncated: String = result.chars().take(DEFAULT_CHAR_LIMIT).collect();
            format!("{}\n[...truncated, run /memory to review]", truncated)
        } else {
            result
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_append_creates_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = MemoryStore::new(dir.path().join("sub").join("memory.md"));
        store.append("test entry").unwrap();
        let content = fs::read_to_string(store.path()).unwrap();
        assert_eq!(content, "- test entry\n");
    }

    #[test]
    fn test_append_to_existing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.md");
        fs::write(&path, "- first\n").unwrap();
        let store = MemoryStore::new(path);
        store.append("second").unwrap();
        let entries = store.load();
        assert_eq!(entries, vec!["first", "second"]);
    }

    #[test]
    fn test_load_skips_non_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.md");
        fs::write(&path, "# Header\n\n- real entry\nnot an entry\n- another\n").unwrap();
        let store = MemoryStore::new(path);
        assert_eq!(store.load(), vec!["real entry", "another"]);
    }

    #[test]
    fn test_load_empty_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.md");
        fs::write(&path, "").unwrap();
        let store = MemoryStore::new(path);
        assert!(store.load().is_empty());
    }

    #[test]
    fn test_load_nonexistent() {
        let store = MemoryStore::new(PathBuf::from("/nonexistent/memory.md"));
        assert!(store.load().is_empty());
    }

    #[test]
    fn test_remove_matching_case_insensitive() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.md");
        fs::write(&path, "- Use tabs\n- use spaces\n- pnpm only\n").unwrap();
        let store = MemoryStore::new(path);
        let removed = store.remove_matching("use").unwrap();
        assert_eq!(removed, vec!["Use tabs", "use spaces"]);
        assert_eq!(store.load(), vec!["pnpm only"]);
    }

    #[test]
    fn test_remove_matching_no_match() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.md");
        fs::write(&path, "- keep this\n").unwrap();
        let store = MemoryStore::new(path.clone());
        let removed = store.remove_matching("nonexistent").unwrap();
        assert!(removed.is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "- keep this\n");
    }

    #[test]
    fn test_merged_for_prompt_truncation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.md");
        let long_entry = "x".repeat(5000);
        fs::write(&path, format!("- {}\n", long_entry)).unwrap();
        let store = MemoryStore::new(path);
        let empty = MemoryStore::new(PathBuf::from("/none"));
        let result = MemoryStore::merged_for_prompt(&store, &empty, "p");
        assert!(result.contains("[...truncated"));
        assert!(result.chars().count() < 5000);
    }

    // ── issue #782: oversized memory file must not OOM ──

    #[test]
    fn load_oversized_file_reads_only_tail_issue_782() {
        // Regression: a memory file larger than MAX_MEMORY_FILE_SIZE must
        // load WITHOUT materialising the whole file. The previous `fs::read`
        // read the entire file then sliced the tail; a multi-GB file would
        // OOM before the slice ran. The fix seeks to len-cap and reads only
        // the last ~64 KiB.
        //
        // We write 4× the cap of `- line\n` entries. The load must return
        // ONLY the entries that fit in the last ~64 KiB (the tail), not all
        // of them — proving we did not read the whole file into the result.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.md");
        // Each entry is "- lineNNNN\n" (~12 bytes). 4× cap / 12 ≈ 21,845 entries.
        let cap = MAX_MEMORY_FILE_SIZE as usize;
        let mut content = String::with_capacity(cap * 4);
        let total_entries = (cap * 4) / 12;
        for i in 0..total_entries {
            // Use cargo's line — Rust evaluates format!.
            content.push_str(&format!("- line{i:05}\n"));
        }
        fs::write(&path, &content).unwrap();
        let store = MemoryStore::new(path);
        let entries = store.load();
        // Must NOT load all total_entries — only the tail (~cap/12 ≈ 5,461).
        assert!(
            entries.len() < total_entries,
            "load must return only the tail, not the whole file: got {} of {}",
            entries.len(),
            total_entries
        );
        // The tail must contain the LAST entry (line{total-1}), proving we
        // read the end of the file, not the start.
        let last = format!("line{:05}", total_entries - 1);
        assert!(
            entries.iter().any(|e| e.contains(&last)),
            "tail must contain the last entry {last}; got first={:?} last={:?}",
            entries.first(),
            entries.last()
        );
    }

    #[test]
    fn load_normal_file_unchanged_issue_782() {
        // Boundary: a file under the cap must load exactly as before
        // (read_to_string path, no seek).
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mem.md");
        fs::write(&path, "- a\n- b\n- c\n").unwrap();
        let store = MemoryStore::new(path);
        assert_eq!(store.load(), vec!["a", "b", "c"]);
    }
}
