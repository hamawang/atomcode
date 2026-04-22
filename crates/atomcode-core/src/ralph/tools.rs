use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::main_loop::RalphLoop;
use super::project_detection::detect_project_build_command;
use super::prd::Prd;
use crate::tool::{Tool, ToolContext, ToolDef, ToolResult};

fn parse_command(input: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut in_quotes = false;
    let mut escape_next = false;
    let mut current = String::new();

    for ch in input.chars() {
        match ch {
            '\\' if !escape_next => { escape_next = true; }
            '"' if !escape_next => { in_quotes = !in_quotes; escape_next = false; }
            ' ' if !in_quotes && !escape_next => {
                if !current.is_empty() {
                    result.push(current.clone());
                    current.clear();
                }
                escape_next = false;
            }
            _ => { current.push(ch); escape_next = false; }
        }
    }
    if !current.is_empty() {
        result.push(current);
    }
    result
}

fn has_unsafe_verification_arg(arg: &str) -> bool {
    arg.contains('|')
        || arg.contains('&')
        || arg.contains(';')
        || arg.contains('>')
        || arg.contains('<')
        || arg.contains('`')
        || arg.contains('$')
        || arg.contains('\n')
        || arg.contains('\r')
}

fn is_allowed_verification_command(program: &str, args: &[String]) -> bool {
    if args.iter().any(|arg| has_unsafe_verification_arg(arg)) {
        return false;
    }

    let args: Vec<&str> = args.iter().map(|arg| arg.as_str()).collect();

    match program {
        "cargo" => matches!(args.as_slice(), ["build"] | ["check"] | ["test"]),
        "go" => matches!(args.as_slice(), ["build", "./..."]),
        "mvn" => matches!(args.as_slice(), ["compile", "-q"]),
        "gradle" => matches!(args.as_slice(), ["build"]),
        "python" => matches!(args.as_slice(), ["-m", "py_compile", "."]),
        "npm" => matches!(args.as_slice(), ["run", "build"]),
        "pnpm" | "yarn" => matches!(args.as_slice(), ["build"]),
        "pytest" => matches!(args.as_slice(), [] | ["-q"]),
        "jest" | "vitest" => matches!(args.as_slice(), [] | ["run"]),
        _ => false,
    }
}

async fn run_verification(working_dir: &PathBuf, commands: &[String]) -> (bool, String) {
    let mut all_passed = true;
    let mut output = String::new();

    for cmd in commands {
        output.push_str(&format!("$ {}\n", cmd));

        let parts = parse_command(cmd);
        if parts.is_empty() {
            continue;
        }

        let program = parts[0].clone();
        let args: Vec<String> = parts[1..].to_vec();

        if !is_allowed_verification_command(&program, &args) {
            output.push_str(&format!(
                "[ERROR: Verification command '{}' with args {:?} is not allowed]\n",
                program, args
            ));
            all_passed = false;
            continue;
        }
        let working_dir = working_dir.clone();

        let result = tokio::task::spawn_blocking(move || {
            std::process::Command::new(&program)
                .current_dir(&working_dir)
                .args(&args)
                .output()
        }).await;

        match result {
            Ok(Ok(out)) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);

                output.push_str(&stdout);
                if !stderr.is_empty() {
                    output.push_str("STDERR:\n");
                    output.push_str(&stderr);
                }

                if !out.status.success() {
                    all_passed = false;
                    output.push_str(&format!("[FAILED with exit code {}]\n", out.status.code().unwrap_or(-1)));
                } else {
                    output.push_str("[OK]\n");
                }
            }
            Err(e) => {
                output.push_str(&format!("[ERROR: {}]\n", e));
                all_passed = false;
            }
            Ok(Err(e)) => {
                output.push_str(&format!("[ERROR: {}]\n", e));
                all_passed = false;
            }
        }
        output.push('\n');
    }

    (all_passed, output)
}

#[derive(Clone)]
pub struct RalphTools {
    loop_state: Arc<RwLock<Option<RalphLoopState>>>,
}

#[derive(Clone)]
struct RalphLoopState {
    loop_instance: RalphLoop,
    working_dir: PathBuf,
    max_iterations: Option<usize>,
    current_iteration: usize,
    completion_promise: Option<String>,
    auto_verify: bool,
    revision: u64,
}

#[derive(Deserialize)]
struct StartArgs {
    prd_path: Option<String>,
    task_description: Option<String>,
    #[serde(default)]
    reset: bool,
    #[serde(default)]
    max_iterations: Option<usize>,
    #[serde(default)]
    completion_promise: Option<String>,
    #[serde(default)]
    auto_verify: bool,
}

#[derive(Deserialize)]
struct UpdateArgs {
    story_id: String,
    passes: bool,
    learnings: String,
    #[serde(default)]
    modified_files: Vec<String>,
    #[serde(default)]
    commands: Vec<String>,
}

#[derive(Deserialize, Default)]
struct StatusArgs {}

#[derive(Serialize)]
struct RalphStatusOutput {
    status: String,
    completed: usize,
    total: usize,
    current_story: Option<String>,
    pending_stories: Vec<StoryInfo>,
    completed_stories: Vec<StoryInfo>,
    progress_summary: String,
}

#[derive(Serialize)]
struct StoryInfo {
    id: String,
    title: String,
    notes: String,
}

impl RalphTools {
    pub fn new() -> Self {
        Self {
            loop_state: Arc::new(RwLock::new(None)),
        }
    }

    async fn do_start(&self, args: StartArgs, ctx: &ToolContext) -> ToolResult {
        let working_dir = ctx.working_dir.read().await.clone();

        let prd_path = if let Some(ref prd_path_str) = args.prd_path {
            let p = if PathBuf::from(prd_path_str).is_absolute() {
                PathBuf::from(prd_path_str)
            } else {
                working_dir.join(prd_path_str)
            };
            if !p.exists() {
                return ToolResult {
                    call_id: String::new(),
                    output: format!("PRD file not found: {}", p.display()),
                    success: false,
                };
            }
            Some(p)
        } else {
            None
        };

        let task_desc = args.task_description.as_deref();

        let loop_instance = if let Some(ref path) = prd_path {
            match RalphLoop::from_prd_file(path, working_dir.clone()) {
                Ok(inst) => inst,
                Err(e) => {
                    return ToolResult {
                        call_id: String::new(),
                        output: format!("Failed to load PRD: {}", e),
                        success: false,
                    };
                }
            }
        } else if let Some(desc) = task_desc {
            let prd = Prd::from_task_description(desc);
            RalphLoop::new(prd, working_dir.clone())
        } else {
            return ToolResult {
                call_id: String::new(),
                output: "Must provide either prd_path or task_description".to_string(),
                success: false,
            };
        };

        let completion_promise = args.completion_promise.clone();
        let max_iterations = args.max_iterations;
        let auto_verify = args.auto_verify;

        let mut state = RalphLoopState {
            loop_instance,
            working_dir: working_dir.clone(),
            max_iterations,
            current_iteration: 0,
            completion_promise,
            auto_verify,
            revision: 0,
        };

        if args.reset {
            if let Err(e) = state.loop_instance.reset() {
                return ToolResult {
                    call_id: String::new(),
                    output: format!("Failed to reset: {}", e),
                    success: false,
                };
            }
        }

        let status = state.loop_instance.get_status_summary();

        {
            let mut guard = match self.loop_state.write() {
                Ok(g) => g,
                Err(e) => {
                    return ToolResult {
                        call_id: String::new(),
                        output: format!("Lock error: {}", e),
                        success: false,
                    };
                }
            };
            *guard = Some(state);
        }

        let prd_info = if let Some(ref path) = prd_path {
            format!("PRD file: {}", path.display())
        } else if let Some(desc) = task_desc {
            format!("Task: {}", desc)
        } else {
            "No PRD or task".to_string()
        };

        let mut options_info = String::new();
        if let Some(max) = args.max_iterations {
            options_info.push_str(&format!("\n- Max iterations: {}", max));
        }
        if let Some(ref promise) = args.completion_promise {
            options_info.push_str(&format!("\n- Completion promise: {}", promise));
        }
        if args.auto_verify {
            options_info.push_str("\n- Auto verify: enabled");
        }

        ToolResult {
            call_id: String::new(),
            output: format!(
                "Ralph Loop started with {}{}\n\n{}",
                prd_info, options_info, status
            ),
            success: true,
        }
    }

    async fn do_status(&self, _args: StatusArgs, _ctx: &ToolContext) -> ToolResult {
        let guard = match self.loop_state.read() {
            Ok(g) => g,
            Err(e) => {
                return ToolResult {
                    call_id: String::new(),
                    output: format!("Lock error: {}", e),
                    success: false,
                };
            }
        };

        let state = match guard.as_ref() {
            Some(s) => s,
            None => {
                return ToolResult {
                    call_id: String::new(),
                    output: "Ralph Loop not started. Use ralph_start first.".to_string(),
                    success: false,
                };
            }
        };

        let loop_instance = &state.loop_instance;
        let (completed, total) = loop_instance.completion_status();
        let current = loop_instance.current_story().map(String::from);

        let pending: Vec<StoryInfo> = loop_instance
            .get_pending_stories()
            .iter()
            .map(|s| StoryInfo {
                id: s.id.clone(),
                title: s.title.clone(),
                notes: String::new(),
            })
            .collect();

        let completed_stories: Vec<StoryInfo> = loop_instance
            .get_completed_stories()
            .iter()
            .map(|s| StoryInfo {
                id: s.id.clone(),
                title: s.title.clone(),
                notes: s.notes.clone(),
            })
            .collect();

        let status_output = RalphStatusOutput {
            status: if loop_instance.is_complete() {
                "COMPLETED".to_string()
            } else {
                "RUNNING".to_string()
            },
            completed,
            total,
            current_story: current,
            pending_stories: pending,
            completed_stories,
            progress_summary: loop_instance.get_status_summary(),
        };

        match serde_json::to_string_pretty(&status_output) {
            Ok(json) => ToolResult {
                call_id: String::new(),
                output: json,
                success: true,
            },
            Err(e) => ToolResult {
                call_id: String::new(),
                output: format!("Failed to serialize status: {}", e),
                success: false,
            },
        }
    }

    async fn do_update(&self, args: UpdateArgs, _ctx: &ToolContext) -> ToolResult {
        let (auto_verify, working_dir, story_id_clone, args_passes, args_learnings, expected_revision) = {
            let mut guard = match self.loop_state.write() {
                Ok(g) => g,
                Err(e) => {
                    return ToolResult {
                        call_id: String::new(),
                        output: format!("Lock error: {}", e),
                        success: false,
                    };
                }
            };

            let state = match guard.as_mut() {
                Some(s) => s,
                None => {
                    return ToolResult {
                        call_id: String::new(),
                        output: "Ralph Loop not started. Use ralph_start first.".to_string(),
                        success: false,
                    };
                }
            };

            state.current_iteration += 1;
            let max_iterations = state.max_iterations;
            let current_iteration = state.current_iteration;
            let auto_verify = state.auto_verify;
            let working_dir = state.working_dir.clone();
            let expected_revision = state.revision;

            let early_exit = if let Some(max) = max_iterations {
                current_iteration >= max
            } else {
                false
            };

            let promise_triggered = state
                .completion_promise
                .as_ref()
                .is_some_and(|p| args.learnings.contains(p));

            if early_exit {
                let summary = state.loop_instance.get_status_summary();
                *guard = None;
                return ToolResult {
                    call_id: String::new(),
                    output: format!(
                        "Ralph Loop stopped: reached max iterations limit ({})!\n\n{}",
                        max_iterations.unwrap(),
                        summary
                    ),
                    success: true,
                };
            }

            if promise_triggered {
                let summary = state.loop_instance.get_status_summary();
                *guard = None;
                return ToolResult {
                    call_id: String::new(),
                    output: format!(
                        "Ralph Loop completed via completion promise!\n\n{}",
                        summary
                    ),
                    success: true,
                };
            }

            (
                auto_verify,
                working_dir,
                args.story_id.clone(),
                args.passes,
                args.learnings.clone(),
                expected_revision,
            )
        };

        let verification_result = if auto_verify && args_passes {
            let commands = if let Some((_, cmd)) = detect_project_build_command(&working_dir) {
                vec![cmd]
            } else {
                vec!["cargo build".to_string()]
            };
            run_verification(&working_dir, &commands).await
        } else {
            (true, String::new())
        };

        let passes_after_verification = if !verification_result.0 {
            false
        } else {
            args_passes
        };

        let execution_result = super::main_loop::ExecutionResult {
            story_id: story_id_clone.clone(),
            success: passes_after_verification,
            modified_files: args.modified_files,
            learnings: args_learnings.clone(),
            used_commands: args.commands,
            errors: Vec::new(),
        };

        let (is_complete_after, status_summary, next_story) = {
            let mut guard = match self.loop_state.write() {
                Ok(g) => g,
                Err(e) => {
                    return ToolResult {
                        call_id: String::new(),
                        output: format!("Lock error: {}", e),
                        success: false,
                    };
                }
            };

            let state = guard.as_mut().unwrap();

            if state.revision != expected_revision
                || state.loop_instance.current_story.as_deref() != Some(story_id_clone.as_str())
            {
                return ToolResult {
                    call_id: String::new(),
                    output: "Story state changed during verification. Update aborted to prevent TOCTOU.".to_string(),
                    success: false,
                };
            }

            let story_result = if passes_after_verification {
                state.loop_instance.mark_story_complete(&story_id_clone, &execution_result)
            } else {
                state.loop_instance.mark_story_failed(&story_id_clone, &args_learnings)
            };
            if let Err(e) = story_result {
                return ToolResult {
                    call_id: String::new(),
                    output: format!("Failed to save: {}", e),
                    success: false,
                };
            }

            state.revision += 1;

            let is_complete_after = state.loop_instance.is_complete();
            let next_story = if is_complete_after {
                None
            } else {
                state.loop_instance
                    .select_next_story()
                    .map(|s| format!("{} - {}", s.id, s.title))
            };
            let status_summary = state.loop_instance.get_status_summary();

            if is_complete_after {
                *guard = None;
            }

            (is_complete_after, status_summary, next_story)
        };

        let verification_output = if auto_verify && args_passes {
            let (success, output) = &verification_result;
            if !*success {
                format!("\n\n⚠️ Auto-verify FAILED:\n\n{}\n\nStory will be marked as FAILED.", output)
            } else {
                format!("\n\n✅ Auto-verify passed:\n\n{}", output)
            }
        } else {
            String::new()
        };

        if is_complete_after {
            ToolResult {
                call_id: String::new(),
                output: format!(
                    "Story {} marked as {}!{}\n\nAll stories completed! Ralph Loop finished.\n\n{}",
                    story_id_clone,
                    if passes_after_verification { "COMPLETED" } else { "FAILED" },
                    verification_output,
                    status_summary
                ),
                success: true,
            }
        } else {
            ToolResult {
                call_id: String::new(),
                output: format!(
                    "Story {} marked as {}!{}\n\n{}",
                    story_id_clone,
                    if passes_after_verification { "COMPLETED" } else { "FAILED" },
                    verification_output,
                    match next_story {
                        Some(n) => format!("Next story: {}", n),
                        None => "No more stories!".to_string(),
                    }
                ),
                success: true,
            }
        }
    }

    #[allow(dead_code)]
    async fn do_reset(&self) -> ToolResult {
        let mut guard = match self.loop_state.write() {
            Ok(g) => g,
            Err(e) => {
                return ToolResult {
                    call_id: String::new(),
                    output: format!("Lock error: {}", e),
                    success: false,
                };
            }
        };

        match guard.as_mut() {
            Some(state) => match state.loop_instance.reset() {
                Ok(_) => {
                    state.revision += 1;
                    ToolResult {
                        call_id: String::new(),
                        output: "Ralph Loop reset. All stories marked as pending.".to_string(),
                        success: true,
                    }
                }
                Err(e) => ToolResult {
                    call_id: String::new(),
                    output: format!("Failed to reset: {}", e),
                    success: false,
                },
            },
            None => ToolResult {
                call_id: String::new(),
                output: "No Ralph Loop to reset.".to_string(),
                success: false,
            },
        }
    }

    async fn do_pause(&self) -> ToolResult {
        let guard = match self.loop_state.read() {
            Ok(g) => g,
            Err(e) => {
                return ToolResult {
                    call_id: String::new(),
                    output: format!("Lock error: {}", e),
                    success: false,
                };
            }
        };

        match guard.as_ref() {
            Some(state) => {
                let status = state.loop_instance.get_status_summary();
                let iteration = state.current_iteration;
                ToolResult {
                    call_id: String::new(),
                    output: format!(
                        "Ralph Loop PAUSED at iteration {}.\n\nUse ralph_resume to continue.\n\n{}",
                        iteration, status
                    ),
                    success: true,
                }
            }
            None => ToolResult {
                call_id: String::new(),
                output: "No Ralph Loop to pause.".to_string(),
                success: false,
            },
        }
    }

    async fn do_resume(&self) -> ToolResult {
        let guard = match self.loop_state.read() {
            Ok(g) => g,
            Err(e) => {
                return ToolResult {
                    call_id: String::new(),
                    output: format!("Lock error: {}", e),
                    success: false,
                };
            }
        };

        match guard.as_ref() {
            Some(state) => {
                let iteration = state.current_iteration;
                let remaining = state.loop_instance.get_pending_stories().len();
                let current_story = state.loop_instance.current_story.clone();

                let story_info = if let Some(ref story_id) = current_story {
                    state.loop_instance.prd.user_stories.iter()
                        .find(|s| &s.id == story_id)
                        .map(|s| format!("Current story: {} - {}", s.id, s.title))
                        .unwrap_or_else(|| "Story not found".to_string())
                } else {
                    "No current story".to_string()
                };

                ToolResult {
                    call_id: String::new(),
                    output: format!(
                        "Ralph Loop RESUMED at iteration {}.\n\nRemaining stories: {}\n\n{}",
                        iteration,
                        remaining,
                        story_info
                    ),
                    success: true,
                }
            }
            None => ToolResult {
                call_id: String::new(),
                output: "No Ralph Loop to resume. Use ralph_start first.".to_string(),
                success: false,
            },
        }
    }
}

pub struct RalphStartTool {
    tools: Arc<RwLock<Option<RalphTools>>>,
}

impl RalphStartTool {
    pub fn new(tools: Arc<RwLock<Option<RalphTools>>>) -> Self {
        Self { tools }
    }
}

#[async_trait]
impl Tool for RalphStartTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "ralph_start",
            description:
                "Start a Ralph Loop for iterative development. Can use a PRD file or natural language task description. \
                 Ralph Loop drives development story-by-story with external verification and cross-story learning.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "prd_path": {
                        "type": "string",
                        "description": "Path to PRD file (JSON or Markdown). Use either this or task_description."
                    },
                    "task_description": {
                        "type": "string",
                        "description": "Natural language task description. Ralph will create a single story for this task. Use either this or prd_path."
                    },
                    "reset": {
                        "type": "boolean",
                        "description": "If true, reset all story completion status before starting",
                        "default": false
                    },
                    "max_iterations": {
                        "type": "integer",
                        "description": "Maximum number of iterations before auto-stop (prevents infinite loops). Example: 10"
                    },
                    "completion_promise": {
                        "type": "string",
                        "description": "Tag to detect completion. When AI outputs this string, loop stops. Example: AUTH_REFACTORED"
                    },
                    "auto_verify": {
                        "type": "boolean",
                        "description": "If true, automatically run build/test after each story",
                        "default": false
                    }
                }
            }),
        }
    }

    fn approval(&self, _args: &str) -> crate::tool::ApprovalRequirement {
        crate::tool::ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let parsed: StartArgs = serde_json::from_str(args)?;
        let tools = self.tools.read().ok().and_then(|t| t.clone());
        match tools {
            Some(t) => Ok(t.do_start(parsed, ctx).await),
            None => Ok(ToolResult {
                call_id: String::new(),
                output: "Ralph tools not initialized".to_string(),
                success: false,
            }),
        }
    }
}

pub struct RalphPauseTool {
    tools: Arc<RwLock<Option<RalphTools>>>,
}

impl RalphPauseTool {
    pub fn new(tools: Arc<RwLock<Option<RalphTools>>>) -> Self {
        Self { tools }
    }
}

#[async_trait]
impl Tool for RalphPauseTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "ralph_pause",
            description:
                "Pause the current Ralph Loop. Use ralph_resume to continue. \
                 Pausing preserves all progress and allows you to switch contexts.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {}
            }),
        }
    }

    fn approval(&self, _args: &str) -> crate::tool::ApprovalRequirement {
        crate::tool::ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, _args: &str, _ctx: &ToolContext) -> Result<ToolResult> {
        let tools = self.tools.read().ok().and_then(|t| t.clone());
        match tools {
            Some(t) => Ok(t.do_pause().await),
            None => Ok(ToolResult {
                call_id: String::new(),
                output: "Ralph tools not initialized".to_string(),
                success: false,
            }),
        }
    }
}

pub struct RalphResumeTool {
    tools: Arc<RwLock<Option<RalphTools>>>,
}

impl RalphResumeTool {
    pub fn new(tools: Arc<RwLock<Option<RalphTools>>>) -> Self {
        Self { tools }
    }
}

#[async_trait]
impl Tool for RalphResumeTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "ralph_resume",
            description:
                "Resume a paused Ralph Loop. Shows current progress and next story. \
                 Use after ralph_pause to continue development.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {}
            }),
        }
    }

    fn approval(&self, _args: &str) -> crate::tool::ApprovalRequirement {
        crate::tool::ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, _args: &str, _ctx: &ToolContext) -> Result<ToolResult> {
        let tools = self.tools.read().ok().and_then(|t| t.clone());
        match tools {
            Some(t) => Ok(t.do_resume().await),
            None => Ok(ToolResult {
                call_id: String::new(),
                output: "Ralph tools not initialized".to_string(),
                success: false,
            }),
        }
    }
}

pub struct RalphStatusTool {
    tools: Arc<RwLock<Option<RalphTools>>>,
}

impl RalphStatusTool {
    pub fn new(tools: Arc<RwLock<Option<RalphTools>>>) -> Self {
        Self { tools }
    }
}

#[async_trait]
impl Tool for RalphStatusTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "ralph_status",
            description:
                "Get the current status of a Ralph Loop. Shows completion progress, \
                 current story, and pending stories. Use this to check how much work remains.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "story_id": {
                        "type": "string",
                        "description": "Optional: get status for a specific story ID"
                    }
                }
            }),
        }
    }

    fn approval(&self, _args: &str) -> crate::tool::ApprovalRequirement {
        crate::tool::ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let parsed: StatusArgs = serde_json::from_str(args).unwrap_or_default();
        let tools = self.tools.read().ok().and_then(|t| t.clone());
        match tools {
            Some(t) => Ok(t.do_status(parsed, ctx).await),
            None => Ok(ToolResult {
                call_id: String::new(),
                output: "Ralph tools not initialized".to_string(),
                success: false,
            }),
        }
    }
}

pub struct RalphUpdateTool {
    tools: Arc<RwLock<Option<RalphTools>>>,
}

impl RalphUpdateTool {
    pub fn new(tools: Arc<RwLock<Option<RalphTools>>>) -> Self {
        Self { tools }
    }
}

#[async_trait]
impl Tool for RalphUpdateTool {
    fn definition(&self) -> ToolDef {
        ToolDef {
            name: "ralph_update",
            description:
                "Update the completion status of a story in Ralph Loop. Call this after \
                 completing or failing a story. Also handles max_iterations and completion_promise checks.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "story_id": {
                        "type": "string",
                        "description": "The story ID (e.g., 'US-001')"
                    },
                    "passes": {
                        "type": "boolean",
                        "description": "true if the story was completed successfully"
                    },
                    "learnings": {
                        "type": "string",
                        "description": "Key learnings, patterns discovered, or error notes. Include completion_promise tag here to trigger loop completion."
                    },
                    "modified_files": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "List of files modified during this story",
                        "default": []
                    },
                    "commands": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Commands that worked well (e.g., build commands)",
                        "default": []
                    }
                },
                "required": ["story_id", "passes", "learnings"]
            }),
        }
    }

    fn approval(&self, _args: &str) -> crate::tool::ApprovalRequirement {
        crate::tool::ApprovalRequirement::AutoApprove
    }

    async fn execute(&self, args: &str, ctx: &ToolContext) -> Result<ToolResult> {
        let parsed: UpdateArgs = serde_json::from_str(args)?;
        let tools = self.tools.read().ok().and_then(|t| t.clone());
        match tools {
            Some(t) => Ok(t.do_update(parsed, ctx).await),
            None => Ok(ToolResult {
                call_id: String::new(),
                output: "Ralph tools not initialized".to_string(),
                success: false,
            }),
        }
    }
}
