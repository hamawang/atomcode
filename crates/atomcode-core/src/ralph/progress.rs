use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressLog {
    pub entries: Vec<ProgressEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEntry {
    pub date: String,
    pub story_id: String,
    pub story_title: String,
    pub files: Vec<String>,
    pub learnings: String,
    pub commands: Vec<String>,
}

impl ProgressLog {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn append(&mut self, entry: ProgressEntry) {
        self.entries.push(entry);
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn last_n(&self, n: usize) -> &[ProgressEntry] {
        let start = self.entries.len().saturating_sub(n);
        &self.entries[start..]
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = self.to_markdown();
        std::fs::write(path, content)
    }

    pub fn load(path: &Path) -> std::io::Result<Self> {
        if !path.exists() {
            return Ok(Self::new());
        }
        let content = std::fs::read_to_string(path)?;
        Ok(Self::from_markdown(&content))
    }

    pub fn to_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str("# Ralph Progress Log\n\n");
        md.push_str("This file persists learnings across Ralph iterations.\n\n");

        for entry in &self.entries {
            md.push_str(&format!(
                "## [{}] {}: {}\n",
                entry.date, entry.story_id, entry.story_title
            ));
            if !entry.files.is_empty() {
                md.push_str(&format!("- **Files:** {}\n", entry.files.join(", ")));
            }
            md.push_str("**Learnings:**\n");
            for line in entry.learnings.lines() {
                md.push_str(&format!("  - {}\n", line));
            }
            if !entry.commands.is_empty() {
                md.push_str(&format!("**Commands Used:**\n"));
                for cmd in &entry.commands {
                    md.push_str(&format!("  - `{}`\n", cmd));
                }
            }
            md.push_str("---\n\n");
        }

        md
    }

    pub fn from_markdown(content: &str) -> Self {
        let mut log = Self::new();
        let mut current_entry: Option<ProgressEntry> = None;
        let mut in_learnings = false;
        let mut in_commands = false;
        let mut current_date = String::new();
        let mut current_story_id = String::new();
        let mut current_story_title = String::new();

        for line in content.lines() {
            let trimmed = line.trim();

            if trimmed.starts_with("## [") {
                if let Some(entry) = current_entry.take() {
                    log.entries.push(entry);
                }

                if let Some(end) = trimmed.find("] ") {
                    if let Some(story_part) = trimmed.get(end + 2..) {
                        let parts: Vec<&str> = story_part.splitn(2, ": ").collect();
                        current_story_id = parts.get(0).unwrap_or(&"").to_string();
                        current_story_title = parts.get(1).unwrap_or(&"").trim().to_string();
                    }
                }
                if let Some(start) = trimmed.find("[") {
                    if let Some(end) = trimmed.find("]") {
                        current_date = trimmed[start + 1..end].to_string();
                    }
                }
                current_entry = Some(ProgressEntry {
                    date: current_date.clone(),
                    story_id: current_story_id.clone(),
                    story_title: current_story_title.clone(),
                    files: Vec::new(),
                    learnings: String::new(),
                    commands: Vec::new(),
                });
                in_learnings = false;
                in_commands = false;
            } else if let Some(ref mut entry) = current_entry {
                if trimmed.starts_with("- **Files:**") {
                    let files_str = trimmed.trim_start_matches("- **Files:**").trim();
                    entry.files = files_str
                        .split(", ")
                        .map(|s| s.trim().to_string())
                        .collect();
                } else if trimmed == "**Learnings:**" {
                    in_learnings = true;
                    in_commands = false;
                } else if trimmed == "**Commands Used:**" {
                    in_learnings = false;
                    in_commands = true;
                } else if trimmed.starts_with("  - ") {
                    let content = trimmed.trim_start_matches("  - ").trim();
                    if in_learnings {
                        if !entry.learnings.is_empty() {
                            entry.learnings.push('\n');
                        }
                        entry.learnings.push_str(content);
                    } else if in_commands {
                        entry.commands.push(content.trim_matches('`').to_string());
                    }
                }
            }
        }

        if let Some(entry) = current_entry.take() {
            log.entries.push(entry);
        }

        log
    }

    pub fn to_injection(&self) -> String {
        if self.entries.is_empty() {
            return String::new();
        }

        let mut injection = String::new();
        injection.push_str("## Previous Ralph Iterations (Learn from these!)\n\n");

        for entry in self.last_n(5) {
            injection.push_str(&format!(
                "### {} - {}: {}\n",
                entry.date, entry.story_id, entry.story_title
            ));
            if !entry.files.is_empty() {
                injection.push_str(&format!("**Modified files:** {}\n", entry.files.join(", ")));
            }
            if !entry.learnings.is_empty() {
                injection.push_str(&format!("**Key learnings:**\n{}\n", entry.learnings));
            }
            if !entry.commands.is_empty() {
                injection.push_str(&format!(
                    "**Commands that worked:** {}\n",
                    entry.commands.join(", ")
                ));
            }
            injection.push('\n');
        }

        injection
    }
}

impl Default for ProgressLog {
    fn default() -> Self {
        Self::new()
    }
}
