use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::provider::LlmProvider;
use crate::ralph::prd::{Prd, UserStory};
use crate::ralph::progress::{ProgressEntry, ProgressLog};

#[derive(Clone)]
pub struct RalphLoop {
    prd: Prd,
    progress: ProgressLog,
    working_dir: PathBuf,
    current_story: Option<String>,
}

#[derive(Debug)]
pub struct ExecutionResult {
    pub story_id: String,
    pub success: bool,
    pub modified_files: Vec<String>,
    pub learnings: String,
    pub used_commands: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Debug)]
pub struct ValidationResult {
    pub passed: bool,
    pub criteria_results: Vec<CriterionResult>,
    pub build_passed: bool,
    pub errors: Vec<String>,
}

#[derive(Debug)]
pub struct CriterionResult {
    pub criterion: String,
    pub passed: bool,
    pub details: String,
}

impl RalphLoop {
    pub fn new(prd: Prd, working_dir: PathBuf) -> Self {
        let progress = ProgressLog::load(&Prd::progress_path(&working_dir))
            .unwrap_or_default();

        Self {
            prd,
            progress,
            working_dir,
            current_story: None,
        }
    }

    pub fn from_prd_file(prd_path: &PathBuf, working_dir: PathBuf) -> std::io::Result<Self> {
        let prd_content = std::fs::read_to_string(prd_path)?;
        let prd = if prd_path.extension().and_then(|s| s.to_str()) == Some("md") {
            Prd::from_markdown(&prd_content)
        } else {
            Prd::load(prd_path)?
        };
        Ok(Self::new(prd, working_dir))
    }

    pub fn working_dir(&self) -> &PathBuf {
        &self.working_dir
    }

    pub fn current_story(&self) -> Option<&str> {
        self.current_story.as_deref()
    }

    pub fn get_prd(&self) -> &Prd {
        &self.prd
    }

    pub fn get_progress(&self) -> &ProgressLog {
        &self.progress
    }

    pub fn completion_status(&self) -> (usize, usize) {
        self.prd.completion_rate()
    }

    pub fn is_complete(&self) -> bool {
        self.prd.all_completed()
    }

    pub fn select_next_story(&mut self) -> Option<&mut UserStory> {
        if let Some(story) = self.prd.select_next() {
            self.current_story = Some(story.id.clone());
            Some(story)
        } else {
            None
        }
    }

    pub fn build_ralph_context(&self, story: &UserStory) -> String {
        let mut ctx = String::new();

        ctx.push_str("<ralph_system>\n");
        ctx.push_str("You are running in Ralph Loop mode. Key principles:\n");
        ctx.push_str("1. Each story must be completed in ONE context window\n");
        ctx.push_str("2. External verification (build/typecheck) is authoritative\n");
        ctx.push_str("3. After completing a story, call ralph_update to record progress\n");
        ctx.push_str("4. Learn from previous iterations in <ralph_progress> section\n");
        ctx.push_str("</ralph_system>\n\n");

        if !self.progress.entries.is_empty() {
            ctx.push_str("<ralph_progress>\n");
            ctx.push_str(&self.progress.to_injection());
            ctx.push_str("</ralph_progress>\n\n");
        }

        ctx.push_str(&format!("## Current Task: {} ({})\n", story.id, story.title));
        ctx.push_str("\n**Acceptance Criteria:**\n");
        for (i, criteria) in story.acceptance_criteria.iter().enumerate() {
            ctx.push_str(&format!("{}. {}\n", i + 1, criteria));
        }

        ctx.push_str("\n**Instructions:**\n");
        ctx.push_str("- Implement the above task completely\n");
        ctx.push_str("- After each significant file edit, verify with build/typecheck\n");
        ctx.push_str("- When all acceptance criteria are met, call ralph_update\n");
        ctx.push_str("- If you encounter issues, document them in ralph_update notes\n");

        ctx
    }

    pub fn mark_story_complete(
        &mut self,
        story_id: &str,
        result: &ExecutionResult,
    ) -> std::io::Result<()> {
        self.prd.mark_complete(story_id, &result.learnings);

        let story = self
            .prd
            .user_stories
            .iter()
            .find(|s| s.id == story_id)
            .cloned();

        if let Some(story) = story {
            self.progress.append(ProgressEntry {
                date: chrono::Local::now()
                    .format("%Y-%m-%d %H:%M")
                    .to_string(),
                story_id: story.id,
                story_title: story.title,
                files: result.modified_files.clone(),
                learnings: result.learnings.clone(),
                commands: result.used_commands.clone(),
            });
        }

        self.save()?;
        self.current_story = None;

        Ok(())
    }

    pub fn mark_story_failed(
        &mut self,
        story_id: &str,
        error: &str,
    ) -> std::io::Result<()> {
        self.prd.mark_failed(story_id, error);
        self.save()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let prd_path = Prd::prd_path(&self.working_dir);
        self.prd.save(&prd_path)?;

        let progress_path = Prd::progress_path(&self.working_dir);
        self.progress.save(&progress_path)?;

        Ok(())
    }

    pub fn reset(&mut self) -> std::io::Result<()> {
        for story in &mut self.prd.user_stories {
            story.passes = false;
            story.notes.clear();
        }
        self.progress = ProgressLog::new();
        self.current_story = None;
        self.save()
    }

    pub fn get_status_summary(&self) -> String {
        let (completed, total) = self.completion_status();
        let mut summary = format!(
            "Ralph Loop Status: {}/{} stories completed\n\n",
            completed, total
        );

        for story in &self.prd.user_stories {
            let status = if story.passes {
                "✓ PASSED"
            } else if self.current_story.as_ref() == Some(&story.id) {
                "→ IN PROGRESS"
            } else {
                "○ PENDING"
            };

            summary.push_str(&format!("{} {} - {}\n", status, story.id, story.title));

            if !story.notes.is_empty() && story.passes {
                summary.push_str(&format!("  └─ {}\n", story.notes.lines().next().unwrap_or("")));
            }
        }

        if let Some(current) = &self.current_story {
            summary.push_str(&format!(
                "\nCurrent iteration working on: {}\n",
                current
            ));
        }

        summary
    }

    pub fn get_pending_stories(&self) -> Vec<&UserStory> {
        self.prd
            .user_stories
            .iter()
            .filter(|s| !s.passes)
            .collect()
    }

    pub fn get_completed_stories(&self) -> Vec<&UserStory> {
        self.prd
            .user_stories
            .iter()
            .filter(|s| s.passes)
            .collect()
    }
}

pub fn detect_project_build_command(working_dir: &PathBuf) -> Option<(String, String)> {
    let markers: &[(&str, &str, &str)] = &[
        ("package.json", "npm", "npm run build 2>&1 | head -30"),
        ("package.json", "pnpm", "pnpm build 2>&1 | head -30"),
        ("Cargo.toml", "cargo", "cargo build 2>&1 | tail -20"),
        ("go.mod", "go", "go build ./... 2>&1 | tail -20"),
        ("pom.xml", "maven", "mvn compile -q 2>&1 | tail -20"),
        ("build.gradle", "gradle", "gradle build 2>&1 | tail -20"),
        ("pyproject.toml", "python", "python -m py_compile . 2>&1 | head -10"),
        ("requirements.txt", "python", "pip install -r requirements.txt 2>&1 | tail -5"),
    ];

    for (marker, _tool_name, cmd) in markers {
        if working_dir.join(marker).exists() {
            return Some((marker.to_string(), cmd.to_string()));
        }
    }

    None
}

pub fn detect_file_type(path: &str) -> Option<&'static str> {
    let path = path.to_lowercase();
    if path.ends_with(".vue")
        || path.ends_with(".jsx")
        || path.ends_with(".tsx")
        || path.ends_with(".ts")
        || path.ends_with(".js")
    {
        Some("javascript/typescript")
    } else if path.ends_with(".rs") {
        Some("rust")
    } else if path.ends_with(".py") {
        Some("python")
    } else if path.ends_with(".go") {
        Some("go")
    } else if path.ends_with(".java") {
        Some("java")
    } else {
        None
    }
}
