//! Agent Teams — multi-agent collaboration with a shared task list.
//!
//! A Team Lead coordinates multiple Teammates, each working from a
//! `SharedTaskList` and communicating via `Mailbox`. Each teammate runs
//! as an independent sub-agent (its own Conversation + TurnRunner) and
//! claims available tasks in parallel.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, RwLock};
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::conversation::Conversation;
use crate::tool::{ToolContext, ToolRegistry};
use crate::turn::event::TurnResult;
use crate::turn::permission::{AutoPermissionDecider, AutoPermissionMode};
use crate::turn::runner::TurnRunner;

use super::mailbox::Mailbox;
use super::AgentEvent;

// ---- Task status & task list ------------------------------------------------

/// Status of a single task in the shared list.
#[derive(Debug, Clone)]
pub enum TaskStatus {
    Pending,
    InProgress { assignee: String },
    Completed { assignee: String, summary: String },
    Failed { assignee: String, error: String },
}

/// A single task in the team's shared list.
#[derive(Debug, Clone)]
pub struct TeamTask {
    pub id: usize,
    pub description: String,
    pub status: TaskStatus,
    pub dependencies: Vec<usize>,
}

/// Thread-safe shared task list. All teammates read/write through
/// `Arc<RwLock<SharedTaskList>>`.
pub struct SharedTaskList {
    tasks: Vec<TeamTask>,
    next_id: usize,
}

impl SharedTaskList {
    pub fn new() -> Self {
        Self {
            tasks: Vec::new(),
            next_id: 1,
        }
    }

    /// Add a task. Returns the assigned id.
    pub fn add(&mut self, description: String, dependencies: Vec<usize>) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.tasks.push(TeamTask {
            id,
            description,
            status: TaskStatus::Pending,
            dependencies,
        });
        id
    }

    /// Claim a pending task for `assignee`. Returns `true` if the claim
    /// succeeded (task was pending and all dependencies are completed).
    pub fn claim(&mut self, task_id: usize, assignee: &str) -> bool {
        if !self.deps_complete(task_id) {
            return false;
        }
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
            if matches!(task.status, TaskStatus::Pending) {
                task.status = TaskStatus::InProgress {
                    assignee: assignee.to_string(),
                };
                return true;
            }
        }
        false
    }

    /// Mark a task as completed.
    pub fn complete(&mut self, task_id: usize, summary: String) {
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
            if let TaskStatus::InProgress { assignee } = &task.status {
                task.status = TaskStatus::Completed {
                    assignee: assignee.clone(),
                    summary,
                };
            }
        }
    }

    /// Mark a task as failed.
    pub fn fail(&mut self, task_id: usize, error: String) {
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == task_id) {
            if let TaskStatus::InProgress { assignee } = &task.status {
                task.status = TaskStatus::Failed {
                    assignee: assignee.clone(),
                    error,
                };
            }
        }
    }

    /// Return pending tasks whose dependencies are all completed.
    pub fn available(&self) -> Vec<&TeamTask> {
        self.tasks
            .iter()
            .filter(|t| matches!(t.status, TaskStatus::Pending) && self.deps_complete(t.id))
            .collect()
    }

    /// Return all tasks.
    pub fn all(&self) -> &[TeamTask] {
        &self.tasks
    }

    /// Human-readable summary: "N total, M completed, K failed, J in-progress".
    pub fn summary(&self) -> String {
        let total = self.tasks.len();
        let completed = self
            .tasks
            .iter()
            .filter(|t| matches!(t.status, TaskStatus::Completed { .. }))
            .count();
        let failed = self
            .tasks
            .iter()
            .filter(|t| matches!(t.status, TaskStatus::Failed { .. }))
            .count();
        let in_progress = self
            .tasks
            .iter()
            .filter(|t| matches!(t.status, TaskStatus::InProgress { .. }))
            .count();
        let pending = total - completed - failed - in_progress;
        format!(
            "{} total, {} completed, {} failed, {} in-progress, {} pending",
            total, completed, failed, in_progress, pending
        )
    }

    /// Check whether all dependencies of `task_id` are completed.
    pub fn deps_complete(&self, task_id: usize) -> bool {
        let deps = match self.tasks.iter().find(|t| t.id == task_id) {
            Some(t) => &t.dependencies,
            None => return false,
        };
        deps.iter().all(|dep_id| {
            self.tasks
                .iter()
                .find(|t| t.id == *dep_id)
                .map(|t| matches!(t.status, TaskStatus::Completed { .. }))
                .unwrap_or(false)
        })
    }
}

// ---- Teammate config --------------------------------------------------------

/// Configuration for a single teammate in the team.
#[derive(Debug, Clone)]
pub struct TeammateConfig {
    pub name: String,
    pub role: String,
    /// Optional provider override. When `None`, uses the default provider.
    pub provider: Option<String>,
}

// ---- Team result ------------------------------------------------------------

/// Result of a single team task execution.
#[derive(Debug, Clone)]
pub struct TeamTaskResult {
    pub task_id: usize,
    pub teammate: String,
    pub success: bool,
    pub summary: String,
}

// ---- AgentTeam --------------------------------------------------------------

/// An agent team: shared task list, mailbox, and teammate configs.
pub struct AgentTeam {
    pub task_list: Arc<RwLock<SharedTaskList>>,
    pub mailbox: Arc<RwLock<Mailbox>>,
    pub teammates: Vec<TeammateConfig>,
}

impl AgentTeam {
    pub fn new() -> Self {
        Self {
            task_list: Arc::new(RwLock::new(SharedTaskList::new())),
            mailbox: Arc::new(RwLock::new(Mailbox::new())),
            teammates: Vec::new(),
        }
    }

    /// Add a teammate to the team.
    pub fn add_teammate(&mut self, config: TeammateConfig) {
        self.teammates.push(config);
    }

    /// Add a task to the shared list.
    pub async fn add_task(&self, description: String, deps: Vec<usize>) -> usize {
        self.task_list.write().await.add(description, deps)
    }

    /// Run the team: dispatch teammates to work on available tasks in
    /// parallel. Each teammate loops, claiming available tasks, executing
    /// them as a sub-agent, and reporting results.
    ///
    /// Returns when all tasks are completed or failed (or no more
    /// available tasks remain).
    pub async fn run(
        &self,
        config: &Config,
        tool_context: &ToolContext,
        tools: &Arc<ToolRegistry>,
        event_tx: mpsc::UnboundedSender<AgentEvent>,
    ) -> Vec<TeamTaskResult> {
        use tokio::task::JoinSet;

        let total_tasks = self.task_list.read().await.all().len();
        let mut set = JoinSet::new();

        for tc in &self.teammates {
            let name = tc.name.clone();
            let role = tc.role.clone();
            let provider_name = tc
                .provider
                .clone()
                .unwrap_or_else(|| config.default_provider.clone());
            let task_list = self.task_list.clone();
            let config = config.clone();
            let event_tx = event_tx.clone();
            let tools = tools.clone();

            // Create an isolated tool context for this teammate
            let tool_context = tool_context.clone();

            set.spawn(async move {
                run_teammate(name, role, provider_name, task_list, config, tools, tool_context, event_tx)
                    .await
            });
        }

        let mut all_results = Vec::new();
        while let Some(join_result) = set.join_next().await {
            match join_result {
                Ok(results) => all_results.extend(results),
                Err(e) => {
                    let _ = event_tx.send(AgentEvent::Error(format!(
                        "Teammate task panicked: {}",
                        e
                    )));
                }
            }
        }

        // Emit team completion event
        let succeeded = all_results.iter().filter(|r| r.success).count();
        let failed = all_results.iter().filter(|r| !r.success).count();
        let _ = event_tx.send(AgentEvent::TeamComplete {
            total: total_tasks,
            succeeded,
            failed,
        });

        all_results
    }
}

/// Per-teammate work loop. Claims available tasks, executes each with a
/// fresh Conversation + TurnRunner, and reports results. Stops when no
/// more tasks are available (all done, failed, or blocked on deps).
async fn run_teammate(
    name: String,
    role: String,
    provider_name: String,
    task_list: Arc<RwLock<SharedTaskList>>,
    config: Config,
    tools: Arc<ToolRegistry>,
    tool_context: ToolContext,
    event_tx: mpsc::UnboundedSender<AgentEvent>,
) -> Vec<TeamTaskResult> {
    const MAX_TURNS_PER_TASK: usize = 10;
    const TASK_TIMEOUT: Duration = Duration::from_secs(300);

    let mut results = Vec::new();

    // Create provider for this teammate
    let provider_config = match config.providers.get(&provider_name) {
        Some(pc) => pc.clone(),
        None => {
            let _ = event_tx.send(AgentEvent::Error(format!(
                "Teammate '{}': provider '{}' not found in config",
                name, provider_name,
            )));
            return results;
        }
    };

    let provider: Arc<dyn crate::provider::LlmProvider> = match crate::provider::create_provider(&provider_config) {
        Ok(p) => Arc::from(p),
        Err(e) => {
            let _ = event_tx.send(AgentEvent::Error(format!(
                "Teammate '{}': failed to create provider: {}",
                name, e,
            )));
            return results;
        }
    };

    let ctx_builder = crate::ctx::for_provider(&provider_config);

    loop {
        // Try to claim a task
        let task_info = {
            let mut list = task_list.write().await;
            let available = list.available();
            if let Some(task) = available.first() {
                let id = task.id;
                let desc = task.description.clone();
                if list.claim(id, &name) {
                    Some((id, desc))
                } else {
                    None
                }
            } else {
                None
            }
        };

        let (task_id, task_desc) = match task_info {
            Some(info) => info,
            None => {
                // No available tasks — check if there are still in-progress
                // tasks (other teammates might finish and unblock deps).
                let list = task_list.read().await;
                let has_in_progress = list
                    .all()
                    .iter()
                    .any(|t| matches!(t.status, TaskStatus::InProgress { .. }));
                if has_in_progress {
                    // Wait a bit and retry
                    drop(list);
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                break;
            }
        };

        // Execute the task
        let result = tokio::time::timeout(TASK_TIMEOUT, execute_single_task(
            &name,
            &role,
            &task_desc,
            provider.clone(),
            tools.clone(),
            &tool_context,
            &config,
            ctx_builder.clone(),
            MAX_TURNS_PER_TASK,
        ))
        .await;

        let task_result = match result {
            Ok(summary) => {
                let success = !summary.starts_with("Error:");
                if success {
                    task_list.write().await.complete(task_id, summary.clone());
                } else {
                    task_list.write().await.fail(task_id, summary.clone());
                }
                TeamTaskResult {
                    task_id,
                    teammate: name.clone(),
                    success,
                    summary,
                }
            }
            Err(_timeout) => {
                let error = format!("Task timed out after {}s", TASK_TIMEOUT.as_secs());
                task_list.write().await.fail(task_id, error.clone());
                TeamTaskResult {
                    task_id,
                    teammate: name.clone(),
                    success: false,
                    summary: error,
                }
            }
        };

        let _ = event_tx.send(AgentEvent::TeamTaskComplete {
            task_id: task_result.task_id,
            teammate: task_result.teammate.clone(),
            success: task_result.success,
            summary: task_result.summary.clone(),
        });

        results.push(task_result);
    }

    results
}

/// Execute a single task as a sub-agent: independent Conversation +
/// TurnRunner, auto-approve all tools, up to `max_turns` LLM
/// round-trips. Returns a summary string.
async fn execute_single_task(
    teammate_name: &str,
    role: &str,
    task_description: &str,
    provider: Arc<dyn crate::provider::LlmProvider>,
    tools: Arc<ToolRegistry>,
    tool_context: &ToolContext,
    config: &Config,
    ctx: Arc<dyn crate::ctx::CtxBuilder>,
    max_turns: usize,
) -> String {
    let bg_context = tool_context.isolate().await;
    let permission = Box::new(AutoPermissionDecider::new(AutoPermissionMode::BypassAll));

    // Build a restricted tool registry (same as background tasks)
    let bg_tools = ToolRegistry::new();
    let essential = [
        "read_file",
        "write_file",
        "edit_file",
        "glob",
        "grep",
        "list_directory",
        "search_replace",
        "bash",
    ];
    for name in &essential {
        if let Some(tool) = tools.get(name).await {
            bg_tools.register_arc(name.to_string(), tool).await;
        }
    }

    let mut runner = TurnRunner {
        provider,
        tools: Arc::new(bg_tools),
        context: bg_context,
        config: config.clone(),
        ctx,
        permission,
        recently_edited_files: Vec::new(),
        recent_calls: Vec::new(),
        file_read_counts: std::collections::HashMap::new(),
        hook_executor: std::sync::Arc::new(crate::hook::executor::HookExecutor::empty()),
    };

    let mut conversation = Conversation::new();
    let user_message = format!(
        "You are '{}', role: {}.\n\nYour task:\n{}",
        teammate_name, role, task_description,
    );
    conversation.add_user_message(&user_message);

    let system_prompt = format!(
        "You are a team member named '{}' with the role: {}.\n\
         Complete the assigned task autonomously. You can read and edit files, \
         and run bash commands. Be concise and focused.\n\
         Report what you did when you are done.",
        teammate_name, role,
    );

    let cancel = CancellationToken::new();
    let (event_tx, mut event_rx) = mpsc::unbounded_channel();
    let mut last_text = String::new();

    for _ in 0..max_turns {
        let result = runner
            .run(&mut conversation, &system_prompt, &event_tx, cancel.clone())
            .await;

        // Drain internal events
        while event_rx.try_recv().is_ok() {}

        match result {
            TurnResult::Responded { text, .. } => {
                last_text = text;
                break;
            }
            TurnResult::UsedTools { text, .. } => {
                if let Some(t) = text {
                    last_text = t;
                }
            }
            TurnResult::Failed(e) => {
                return format!("Error: {}", e);
            }
            TurnResult::Cancelled => {
                return "Error: cancelled".to_string();
            }
        }
    }

    if last_text.is_empty() {
        "Task completed (no summary text).".to_string()
    } else if last_text.len() > 500 {
        let mut boundary = 497;
        while boundary > 0 && !last_text.is_char_boundary(boundary) {
            boundary -= 1;
        }
        format!("{}...", &last_text[..boundary])
    } else {
        last_text
    }
}

// ---- Tests ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_and_retrieve_tasks() {
        let mut list = SharedTaskList::new();
        let id1 = list.add("task 1".into(), vec![]);
        let id2 = list.add("task 2".into(), vec![]);
        assert_eq!(id1, 1);
        assert_eq!(id2, 2);
        assert_eq!(list.all().len(), 2);
    }

    #[test]
    fn claim_pending_task() {
        let mut list = SharedTaskList::new();
        let id = list.add("task".into(), vec![]);
        assert!(list.claim(id, "alice"));
        // Cannot claim again
        assert!(!list.claim(id, "bob"));
    }

    #[test]
    fn claim_rejects_unmet_deps() {
        let mut list = SharedTaskList::new();
        let id1 = list.add("task 1".into(), vec![]);
        let id2 = list.add("task 2".into(), vec![id1]);
        // id2 depends on id1 which is still pending
        assert!(!list.claim(id2, "alice"));
        // Complete id1, then claim id2
        list.claim(id1, "bob");
        list.complete(id1, "done".into());
        assert!(list.claim(id2, "alice"));
    }

    #[test]
    fn complete_and_fail() {
        let mut list = SharedTaskList::new();
        let id1 = list.add("task 1".into(), vec![]);
        let id2 = list.add("task 2".into(), vec![]);
        list.claim(id1, "alice");
        list.claim(id2, "bob");
        list.complete(id1, "all good".into());
        list.fail(id2, "oops".into());

        assert!(matches!(list.all()[0].status, TaskStatus::Completed { .. }));
        assert!(matches!(list.all()[1].status, TaskStatus::Failed { .. }));
    }

    #[test]
    fn available_filters_correctly() {
        let mut list = SharedTaskList::new();
        let id1 = list.add("task 1".into(), vec![]);
        let id2 = list.add("task 2".into(), vec![id1]);
        let id3 = list.add("task 3".into(), vec![]);

        // Initially: id1 and id3 are available (no deps), id2 is blocked
        let avail = list.available();
        assert_eq!(avail.len(), 2);
        assert!(avail.iter().any(|t| t.id == id1));
        assert!(avail.iter().any(|t| t.id == id3));

        // Claim id1 — now only id3 is available
        list.claim(id1, "alice");
        let avail = list.available();
        assert_eq!(avail.len(), 1);
        assert_eq!(avail[0].id, id3);

        // Complete id1 — id2 becomes available, id3 still available
        list.complete(id1, "done".into());
        let avail = list.available();
        assert_eq!(avail.len(), 2);
        assert!(avail.iter().any(|t| t.id == id2));
        assert!(avail.iter().any(|t| t.id == id3));
    }

    #[test]
    fn deps_complete_with_no_deps() {
        let mut list = SharedTaskList::new();
        let id = list.add("task".into(), vec![]);
        assert!(list.deps_complete(id));
    }

    #[test]
    fn deps_complete_with_chain() {
        let mut list = SharedTaskList::new();
        let id1 = list.add("task 1".into(), vec![]);
        let id2 = list.add("task 2".into(), vec![id1]);
        let id3 = list.add("task 3".into(), vec![id2]);

        assert!(!list.deps_complete(id2));
        assert!(!list.deps_complete(id3));

        list.claim(id1, "a");
        list.complete(id1, "ok".into());
        assert!(list.deps_complete(id2));
        assert!(!list.deps_complete(id3));

        list.claim(id2, "b");
        list.complete(id2, "ok".into());
        assert!(list.deps_complete(id3));
    }

    #[test]
    fn summary_counts() {
        let mut list = SharedTaskList::new();
        list.add("t1".into(), vec![]);
        list.add("t2".into(), vec![]);
        list.add("t3".into(), vec![]);
        list.add("t4".into(), vec![]);

        list.claim(1, "a");
        list.complete(1, "ok".into());
        list.claim(2, "b");
        list.fail(2, "err".into());
        list.claim(3, "c");
        // t3 in-progress, t4 pending

        let s = list.summary();
        assert!(s.contains("4 total"));
        assert!(s.contains("1 completed"));
        assert!(s.contains("1 failed"));
        assert!(s.contains("1 in-progress"));
        assert!(s.contains("1 pending"));
    }

    #[test]
    fn deps_complete_returns_false_for_unknown_task() {
        let list = SharedTaskList::new();
        assert!(!list.deps_complete(999));
    }
}
