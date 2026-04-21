use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use anyhow::Result;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::main_loop::RalphLoop;
use super::prd::Prd;
use super::progress::ProgressLog;
use crate::tool::{Tool, ToolContext, ToolDef, ToolResult};

#[derive(Clone)]
pub struct RalphTools {
    pub loop_state: Arc<RwLock<Option<RalphLoopState>>>,
}

#[derive(Clone)]
struct RalphLoopState {
    loop_instance: RalphLoop,
    working_dir: PathBuf,
}

#[derive(Deserialize)]
struct StartArgs {
    prd_path: String,
    #[serde(default)]
    reset: bool,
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
struct StatusArgs {
    #[serde(default)]
    story_id: String,
}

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

    fn get_loop(&self) -> Option<RalphLoop> {
        self.loop_state
            .read()
            .ok()
            .and_then(|guard| guard.as_ref().cloned())
            .map(|state| state.loop_instance)
    }

    async fn do_start(&self, args: StartArgs, ctx: &ToolContext) -> ToolResult {
        let working_dir = ctx.working_dir.read().await.clone();
        let prd_path = if PathBuf::from(&args.prd_path).is_absolute() {
            PathBuf::from(&args.prd_path)
        } else {
            working_dir.join(&args.prd_path)
        };

        if !prd_path.exists() {
            return ToolResult {
                call_id: String::new(),
                output: format!("PRD file not found: {}", prd_path.display()),
                success: false,
            };
        }

        match RalphLoop::from_prd_file(&prd_path, working_dir.clone()) {
            Ok(loop_instance) => {
                let mut state = RalphLoopState {
                    loop_instance,
                    working_dir: working_dir.clone(),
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

                ToolResult {
                    call_id: String::new(),
                    output: format!(
                        "Ralph Loop started with PRD: {}\n\n{}",
                        args.prd_path, status
                    ),
                    success: true,
                }
            }
            Err(e) => ToolResult {
                call_id: String::new(),
                output: format!("Failed to load PRD: {}", e),
                success: false,
            },
        }
    }

    async fn do_status(&self, _args: StatusArgs, ctx: &ToolContext) -> ToolResult {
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

    async fn do_update(&self, args: UpdateArgs, ctx: &ToolContext) -> ToolResult {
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

        let loop_instance = &mut state.loop_instance;

        if args.passes {
            let execution_result = super::main_loop::ExecutionResult {
                story_id: args.story_id.clone(),
                success: true,
                modified_files: args.modified_files,
                learnings: args.learnings.clone(),
                used_commands: args.commands,
                errors: Vec::new(),
            };

            if let Err(e) = loop_instance.mark_story_complete(&args.story_id, &execution_result)
            {
                return ToolResult {
                    call_id: String::new(),
                    output: format!("Failed to save: {}", e),
                    success: false,
                };
            }

            let status_summary = loop_instance.get_status_summary();
            if loop_instance.is_complete() {
                *guard = None;
                ToolResult {
                    call_id: String::new(),
                    output: format!(
                        "Story {} marked as COMPLETED!\n\nAll stories completed! Ralph Loop finished.\n\n{}",
                        args.story_id,
                        status_summary
                    ),
                    success: true,
                }
            } else {
                let next = loop_instance
                    .select_next_story()
                    .map(|s| format!("{} - {}", s.id, s.title));

                ToolResult {
                    call_id: String::new(),
                    output: format!(
                        "Story {} marked as COMPLETED!\n\n{}",
                        args.story_id,
                        match next {
                            Some(n) => format!("Next story: {}", n),
                            None => "No more stories!".to_string(),
                        }
                    ),
                    success: true,
                }
            }
        } else {
            if let Err(e) = loop_instance.mark_story_failed(&args.story_id, &args.learnings) {
                return ToolResult {
                    call_id: String::new(),
                    output: format!("Failed to save: {}", e),
                    success: false,
                };
            }

            ToolResult {
                call_id: String::new(),
                output: format!(
                    "Story {} marked as FAILED.\n\nNotes: {}\n\nUse ralph_status to check progress.",
                    args.story_id, args.learnings
                ),
                success: true,
            }
        }
    }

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
                Ok(_) => ToolResult {
                    call_id: String::new(),
                    output: "Ralph Loop reset. All stories marked as pending.".to_string(),
                    success: true,
                },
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
                "Start a Ralph Loop with a PRD file. Ralph Loop is a PRD-driven iterative \
                 development pattern where each user story is completed one at a time with \
                 cross-story learning. Use this when starting a complex feature that can be \
                 broken into user stories.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "prd_path": {
                        "type": "string",
                        "description": "Path to the PRD file (JSON or Markdown). If relative, resolved from working directory."
                    },
                    "reset": {
                        "type": "boolean",
                        "description": "If true, reset all story completion status before starting",
                        "default": false
                    }
                },
                "required": ["prd_path"]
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
                 completing or failing a story. Successive calls to ralph_update will advance \
                 through the PRD's user stories.".to_string(),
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
                        "description": "Key learnings, patterns discovered, or error notes"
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
