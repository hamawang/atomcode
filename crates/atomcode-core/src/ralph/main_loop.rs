use std::path::PathBuf;

use crate::ralph::prd::{Prd, UserStory};
use crate::ralph::progress::{ProgressEntry, ProgressLog};

struct SessionDirLock {
    path: PathBuf,
}

impl SessionDirLock {
    fn acquire(session_dir: &PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir_all(session_dir)?;
        let path = session_dir.join(".session.lock");

        for _ in 0..50 {
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(_) => return Ok(Self { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(e) => return Err(e),
            }
        }

        Err(std::io::Error::new(
            std::io::ErrorKind::WouldBlock,
            "Timed out waiting for Ralph session directory lock",
        ))
    }
}

impl Drop for SessionDirLock {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                eprintln!("failed to remove Ralph session lock {}: {}", self.path.display(), e);
            }
        }
    }
}

fn build_progress_entry(
    prd: &Prd,
    story_id: &str,
    result: &ExecutionResult,
) -> Option<ProgressEntry> {
    let story = prd
        .user_stories
        .iter()
        .find(|s| s.id == story_id)
        .cloned()?;

    Some(ProgressEntry {
        date: chrono::Local::now()
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        story_id: story.id,
        story_title: story.title,
        files: result.modified_files.clone(),
        learnings: result.learnings.clone(),
        commands: result.used_commands.clone(),
    })
}

#[derive(Clone)]
pub struct RalphLoop {
    pub prd: Prd,
    progress: ProgressLog,
    working_dir: PathBuf,
    pub current_story: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RalphSession {
    pub id: String,
    pub task_description: String,
    pub config: SessionConfig,
    pub created_at: String,
    pub last_updated: String,
    pub loop_data: RalphLoopData,
    #[serde(skip)]
    pub working_dir: PathBuf,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SessionConfig {
    pub max_iterations: Option<usize>,
    pub completion_promise: Option<String>,
    pub auto_verify: bool,
    pub current_iteration: usize,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RalphLoopData {
    pub prd: Prd,
    pub progress: ProgressLog,
    pub current_story: Option<String>,
}

impl RalphSession {
    pub fn new(task_description: String, config: SessionConfig, prd: Prd, working_dir: PathBuf) -> Self {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        Self {
            id: Self::generate_session_id(),
            task_description,
            config,
            created_at: now.clone(),
            last_updated: now,
            loop_data: RalphLoopData {
                prd,
                progress: ProgressLog::new(),
                current_story: None,
            },
            working_dir,
        }
    }

    fn generate_session_id() -> String {
        use std::time::{SystemTime, UNIX_EPOCH};
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let unique = uuid::Uuid::new_v4();
        format!("ralph_{:x}_{}", timestamp, unique.simple())
    }

    pub fn session_dir(working_dir: &PathBuf) -> PathBuf {
        working_dir.join(".atomcode").join("ralph").join("sessions")
    }

    pub fn session_path(working_dir: &PathBuf, session_id: &str) -> PathBuf {
        Self::session_dir(working_dir).join(format!("{}.json", session_id))
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = Self::session_dir(&self.working_dir);
        std::fs::create_dir_all(&dir)?;
        let path = Self::session_path(&self.working_dir, &self.id);
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("Serialization failed: {}", e)))?;
        std::fs::write(path, json)
    }

    pub fn load(working_dir: &PathBuf, session_id: &str) -> std::io::Result<Self> {
        let path = Self::session_path(working_dir, session_id);
        let json = std::fs::read_to_string(path)?;
        serde_json::from_str(&json)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, format!("Deserialization failed: {}", e)))
    }

    pub fn list_sessions(working_dir: &PathBuf) -> std::io::Result<Vec<Self>> {
        let session_dir = Self::session_dir(working_dir);
        if !session_dir.exists() {
            return Ok(Vec::new());
        }
        let mut sessions = Vec::new();
        for entry in std::fs::read_dir(session_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json") {
                if let Ok(json) = std::fs::read_to_string(&path) {
                    if let Ok(session) = serde_json::from_str::<RalphSession>(&json) {
                        sessions.push(session);
                    }
                }
            }
        }
        sessions.sort_by(|a, b| b.last_updated.cmp(&a.last_updated));
        Ok(sessions)
    }

    pub fn get_or_create_session(
        working_dir: &PathBuf,
        task_description: Option<String>,
        config: Option<SessionConfig>,
        prd: Option<Prd>,
    ) -> std::io::Result<Self> {
        let session_dir = Self::session_dir(working_dir);
        let _lock = SessionDirLock::acquire(&session_dir)?;
        let sessions = Self::list_sessions(working_dir)?;
        if let Some(mut session) = sessions.into_iter().next() {
            session.working_dir = working_dir.clone();
            if task_description.is_none() && config.is_none() {
                return Ok(session);
            }
            if let Some(desc) = task_description {
                session.task_description = desc;
            }
            if let Some(cfg) = config {
                session.config = cfg;
            }
            if let Some(new_prd) = prd {
                session.loop_data.prd = new_prd;
                session.loop_data.progress = ProgressLog::new();
                session.loop_data.current_story = None;
            }
            session.last_updated = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
            session.save()?;
            Ok(session)
        } else {
            let desc = task_description.unwrap_or_else(|| "Untitled task".to_string());
            let cfg = config.unwrap_or_else(|| SessionConfig {
                max_iterations: None,
                completion_promise: None,
                auto_verify: false,
                current_iteration: 0,
            });
            let new_prd = prd.unwrap_or_else(|| Prd::from_task_description(&desc));
            let session = Self::new(desc, cfg, new_prd, working_dir.clone());
            session.save()?;
            Ok(session)
        }
    }

    pub fn apply_execution_result(&mut self, result: &ExecutionResult) -> std::io::Result<()> {
        let mut next_loop_data = self.loop_data.clone();

        if result.success {
            next_loop_data
                .prd
                .mark_complete(&result.story_id, &result.learnings);
            if let Some(entry) = build_progress_entry(&next_loop_data.prd, &result.story_id, result) {
                next_loop_data.progress.append(entry);
            }
        } else {
            next_loop_data
                .prd
                .mark_failed(&result.story_id, &result.learnings);
        }

        next_loop_data.current_story = None;
        let next_last_updated = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
        let mut next_session = self.clone();
        next_session.loop_data = next_loop_data.clone();
        next_session.last_updated = next_last_updated.clone();
        next_session.save()?;

        self.loop_data = next_loop_data;
        self.last_updated = next_last_updated;
        Ok(())
    }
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

    pub fn persist(&self) -> std::io::Result<()> {
        self.prd.save(&Prd::prd_path(&self.working_dir))?;
        self.progress.save(&Prd::progress_path(&self.working_dir))
    }

    pub fn completion_status(&self) -> (usize, usize) {
        self.prd.completion_rate()
    }

    pub fn is_complete(&self) -> bool {
        self.prd.all_completed()
    }

    pub fn select_next_story(&mut self) -> Option<&mut UserStory> {
        if let Some(ref current_id) = self.current_story {
            return self.prd.user_stories.iter_mut()
                .find(|s| s.id == *current_id);
        }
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
        let mut next_prd = self.prd.clone();
        let mut next_progress = self.progress.clone();

        next_prd.mark_complete(story_id, &result.learnings);
        if let Some(entry) = build_progress_entry(&next_prd, story_id, result) {
            next_progress.append(entry);
        }

        next_prd.save(&Prd::prd_path(&self.working_dir))?;
        next_progress.save(&Prd::progress_path(&self.working_dir))?;

        self.prd = next_prd;
        self.progress = next_progress;
        self.current_story = None;

        Ok(())
    }

    pub fn mark_story_failed(
        &mut self,
        story_id: &str,
        error: &str,
    ) -> std::io::Result<()> {
        let mut next_prd = self.prd.clone();
        next_prd.mark_failed(story_id, error);
        next_prd.save(&Prd::prd_path(&self.working_dir))?;
        self.prd = next_prd;
        self.current_story = None;
        Ok(())
    }

    pub fn reset(&mut self) -> std::io::Result<()> {
        let mut next_prd = self.prd.clone();
        for story in &mut next_prd.user_stories {
            story.passes = false;
            story.notes.clear();
        }
        let next_progress = ProgressLog::new();
        next_prd.save(&Prd::prd_path(&self.working_dir))?;
        next_progress.save(&Prd::progress_path(&self.working_dir))?;

        self.prd = next_prd;
        self.progress = next_progress;
        self.current_story = None;
        Ok(())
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
