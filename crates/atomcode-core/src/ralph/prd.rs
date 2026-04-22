use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use regex::Regex;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Prd {
    pub branch_name: String,
    pub user_stories: Vec<UserStory>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserStory {
    pub id: String,
    pub title: String,
    pub acceptance_criteria: Vec<String>,
    pub priority: u8,
    #[serde(default)]
    pub passes: bool,
    #[serde(default)]
    pub notes: String,
}

impl Prd {
    pub fn new(branch_name: String) -> Self {
        Self {
            branch_name,
            user_stories: Vec::new(),
        }
    }

    fn generate_next_id(&self) -> String {
        let max_id = self.user_stories.iter()
            .filter_map(|s| s.id.strip_prefix("US-")
                .and_then(|n| n.parse::<usize>().ok()))
            .max()
            .unwrap_or(0);
        format!("US-{:03}", max_id + 1)
    }

    pub fn add_story(&mut self, story: UserStory) {
        self.user_stories.push(story);
    }

    pub fn select_next(&mut self) -> Option<&mut UserStory> {
        self.user_stories
            .iter_mut()
            .filter(|s| !s.passes)
            .max_by_key(|s| s.priority)
    }

    pub fn mark_complete(&mut self, id: &str, notes: &str) {
        if let Some(story) = self.user_stories.iter_mut().find(|s| s.id == id) {
            story.passes = true;
            story.notes = notes.to_string();
        }
    }

    pub fn mark_failed(&mut self, id: &str, notes: &str) {
        if let Some(story) = self.user_stories.iter_mut().find(|s| s.id == id) {
            story.passes = false;
            if !story.notes.is_empty() {
                story.notes.push_str("\n");
            }
            story.notes.push_str(&format!("[FAILED] {}", notes));
        }
    }

    pub fn all_completed(&self) -> bool {
        self.user_stories.iter().all(|s| s.passes)
    }

    pub fn completion_rate(&self) -> (usize, usize) {
        let total = self.user_stories.len();
        let completed = self.user_stories.iter().filter(|s| s.passes).count();
        (completed, total)
    }

    pub fn get_pending_stories(&self) -> Vec<&UserStory> {
        self.user_stories.iter().filter(|s| !s.passes).collect()
    }

    pub fn get_completed_stories(&self) -> Vec<&UserStory> {
        self.user_stories.iter().filter(|s| s.passes).collect()
    }

    pub fn from_prd_file(path: &Path) -> std::io::Result<Self> {
        let content = std::fs::read_to_string(path)?;
        if path.extension().and_then(|s| s.to_str()) == Some("json") {
            Self::load(path)
        } else {
            Ok(Self::from_markdown(&content))
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, json)
    }

    pub fn load(path: &Path) -> std::io::Result<Self> {
        let json = std::fs::read_to_string(path)?;
        serde_json::from_str(&json)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))
    }

    pub fn from_markdown(content: &str) -> Self {
        let mut prd = Prd::new("ralph/feature".to_string());
        let mut current_story: Option<UserStory> = None;
        let mut in_criteria = false;

        let story_header_re = Regex::new(r"^#{1,3}\s+(.+?)\s*$").unwrap();
        let checkbox_re = Regex::new(r#"^\s*-\s*\[\s*[xX]?\s*\]\s*(.+)$"#).unwrap();
        let bullet_re = Regex::new(r#"^\s*[-*]\s+(.+)$"#).unwrap();
        let priority_re = Regex::new(r"(?i)priority\s*:?\s*(\d+)").unwrap();

        for line in content.lines() {
            let trimmed = line.trim();

            if trimmed.starts_with("# ") {
                if let Some(story) = current_story.take() {
                    prd.add_story(story);
                }
                continue;
            }

            if let Some(caps) = story_header_re.captures(trimmed) {
                if let Some(m) = caps.get(1) {
                    let Some((title, priority)) = parse_story_header(m.as_str(), &priority_re) else {
                        continue;
                    };

                    if let Some(story) = current_story.take() {
                        prd.add_story(story);
                    }

                    current_story = Some(UserStory {
                        id: prd.generate_next_id(),
                        title,
                        acceptance_criteria: Vec::new(),
                        priority,
                        passes: false,
                        notes: String::new(),
                    });
                    in_criteria = false;
                }
            } else if let Some(caps) = checkbox_re.captures(trimmed) {
                if let Some(ref mut story) = current_story {
                    let criteria = caps.get(1).map(|m| m.as_str().trim()).unwrap_or("");
                    if !criteria.is_empty() {
                        story.acceptance_criteria.push(criteria.to_string());
                    }
                    if trimmed.contains("[x]") || trimmed.contains("[X]") {
                        story.passes = true;
                    }
                }
            } else if trimmed.to_lowercase().contains("acceptance criteria") {
                in_criteria = true;
            } else if let Some(ref mut story) = current_story {
                if let Some(caps) = priority_re.captures(trimmed) {
                    let priority_str = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                    if let Ok(p) = priority_str.parse::<u8>() {
                        story.priority = p;
                    }
                } else if in_criteria {
                    if let Some(caps) = bullet_re.captures(trimmed) {
                        if let Some(criteria) = caps.get(1) {
                            let c = criteria.as_str().trim();
                            if !c.is_empty() && !c.starts_with("**") {
                                story.acceptance_criteria.push(c.to_string());
                            }
                        }
                    }
                }
            }
        }

        if let Some(story) = current_story.take() {
            prd.add_story(story);
        }

        prd
    }

    pub fn to_markdown(&self) -> String {
        let mut md = String::new();
        md.push_str(&format!("# {}\n\n", self.branch_name));

        for story in &self.user_stories {
            let checkbox = if story.passes { "[x]" } else { "[ ]" };
            md.push_str(&format!(
                "### {} - {} (Priority: {})\n",
                story.id, story.title, story.priority
            ));
            md.push_str(&format!("- [{}] {}\n", checkbox, story.id));
            md.push_str("\n**Acceptance Criteria:**\n");
            for criteria in &story.acceptance_criteria {
                md.push_str(&format!("- {}\n", criteria));
            }
            if !story.notes.is_empty() {
                md.push_str("\n**Notes:**\n");
                md.push_str(&story.notes);
                md.push_str("\n");
            }
            md.push_str("\n---\n\n");
        }

        md
    }

    pub fn ralph_dir(working_dir: &Path) -> PathBuf {
        working_dir.join(".atomcode").join("ralph")
    }

    pub fn prd_path(working_dir: &Path) -> PathBuf {
        Self::ralph_dir(working_dir).join("prd.json")
    }

    pub fn progress_path(working_dir: &Path) -> PathBuf {
        Self::ralph_dir(working_dir).join("progress.md")
    }

    pub fn from_task_description(description: &str) -> Self {
        let branch_name = Self::generate_branch_name(description);
        let story = UserStory {
            id: "US-001".to_string(),
            title: description.to_string(),
            acceptance_criteria: vec![
                "Task implementation completed".to_string(),
                "Code compiles successfully".to_string(),
                "Basic functionality verified".to_string(),
            ],
            priority: 1,
            passes: false,
            notes: String::new(),
        };

        let mut prd = Self::new(branch_name);
        prd.add_story(story);
        prd
    }

    fn generate_branch_name(task: &str) -> String {
        let words: Vec<&str> = task
            .split_whitespace()
            .take(4)
            .collect();

        let slug = words
            .iter()
            .map(|w| {
                w.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
                    .to_lowercase()
            })
            .collect::<Vec<_>>()
            .join("-");

        if slug.is_empty() {
            "feature/ralph-loop".to_string()
        } else {
            format!("feature/{}", slug)
        }
    }
}

fn parse_story_header(header: &str, priority_re: &Regex) -> Option<(String, u8)> {
    let trimmed = header.trim();
    let lower = trimmed.to_lowercase();
    let ignored = [
        "overview",
        "background",
        "context",
        "introduction",
        "requirements",
        "goals",
        "architecture",
    ];
    if ignored.iter().any(|item| *item == lower) {
        return None;
    }

    let (title_part, default_priority) = if let Some(rest) = trimmed.strip_prefix("US-") {
        let rest = rest
            .split_once(':')
            .map(|(_, title)| title)
            .or_else(|| rest.split_once('-').map(|(_, title)| title))
            .unwrap_or(rest);
        (rest.trim(), 1)
    } else if lower.starts_with("story:") || lower.starts_with("story-") {
        (trimmed[5..].trim_start_matches([':', '-']).trim(), 1)
    } else if lower.starts_with("task:") || lower.starts_with("task-") {
        (trimmed[4..].trim_start_matches([':', '-']).trim(), 1)
    } else {
        return None;
    };

    if title_part.is_empty() {
        return None;
    }

    let priority = priority_re
        .captures(trimmed)
        .and_then(|caps| caps.get(1))
        .and_then(|m| m.as_str().parse::<u8>().ok())
        .unwrap_or(default_priority);

    let title = priority_re.replace(title_part, "").trim().to_string();
    if title.is_empty() {
        None
    } else {
        Some((title, priority))
    }
}
