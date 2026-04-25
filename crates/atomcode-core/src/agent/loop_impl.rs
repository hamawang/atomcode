//! Agent loop implementation — main entry point
//!
//! 核心 run() 和 handle_send_message() 方法，协调命令分发、
//! turn 初始化和 turn loop 执行。

use super::*;

impl AgentLoop {
    /// Set an optional hard cap on the number of LLM turns.
    pub fn set_max_turns(&mut self, max: Option<usize>) {
        self.max_turns = max;
    }

    /// Run the agent loop. Main entry point — call from a tokio task.
    pub async fn run(mut self) {
        // Detect already-running dev servers on startup.
        self.detect_running_services().await;

        // Spawn background code graph indexer
        {
            let working_dir = self.turn_runner.context.working_dir.read().await.clone();
            let graph = self.turn_runner.context.graph.clone();
            let (reindex_tx, mut reindex_rx) = mpsc::unbounded_channel::<PathBuf>();
            let wd_for_indexer = working_dir.clone();
            let cancel = self.indexer_cancel.clone();
            tokio::spawn(async move {
                let mut indexer =
                    crate::graph::indexer::GraphIndexer::new(graph.clone(), wd_for_indexer.clone());
                indexer.index_all(cancel).await;
                let gp = wd_for_indexer.join(".atomcode").join("graph.bin");
                if let Ok(g) = graph.try_read() {
                    let _ = crate::graph::persist::save(&g, &gp);
                }
                while let Some(path) = reindex_rx.recv().await {
                    indexer.reindex_file(&path).await;
                }
            });
            self.reindex_tx = Some(reindex_tx);
        }

        // Command processing loop
        while let Some(cmd) = self.cmd_rx.recv().await {
            match cmd {
                AgentCommand::SendMessage(content) => {
                    self.handle_send_message(content).await;
                }
                AgentCommand::Cancel => {
                    self.handle_cancel();
                }
                AgentCommand::ApproveTool | AgentCommand::ApproveToolAlways => {
                    // Approval handled inside run_turn_loop via channels
                }
                AgentCommand::DenyTool => {
                    // Denial handled inside run_turn_loop via channels
                }
                AgentCommand::ReloadConfig(new_config) => {
                    self.handle_reload_config(new_config).await;
                }
                AgentCommand::ChangeDir(path) => {
                    self.change_dir(&path).await;
                }
                AgentCommand::AppendInput(text) => {
                    self.handle_append_input(text);
                }
                AgentCommand::ClearConversation => {
                    self.conversation = Conversation::new();
                    self.datalog.clear();
                }
                AgentCommand::SetMessages(messages) => {
                    self.conversation.messages = messages;
                }
                AgentCommand::SetPlanMode(enabled) => {
                    self.plan_mode = enabled;
                }
                AgentCommand::Compact { prompt } => {
                    self.run_compact(prompt);
                }
                AgentCommand::Shutdown => break,
            }
        }
    }

    // ─────────────────────────────────────────────────────────────
    // Core: handle_send_message — entry point for each user message
    // ─────────────────────────────────────────────────────────────

    async fn handle_send_message(&mut self, content: String) {
        self.current_task = content.clone();

        // Provider availability check
        if let Some(reason) = self.turn_runner.provider.availability_error() {
            let _ = self.event_tx.send(AgentEvent::Error(reason.to_string()));
            self.finish_turn(TurnStopReason::Error);
            return;
        }

        // ── Phase 1: Detect negative feedback ──
        self.detect_negative_feedback(&content);

        // Git checkpoint before agent starts editing
        let wd = self.turn_runner.context.working_dir.try_read()
            .map(|g| g.clone())
            .unwrap_or_default();
        self.last_checkpoint = git_checkpoint::create_checkpoint(&wd);

        // ── Phase 2: Auto-diagnose errors ──
        let enriched = self.auto_diagnose_errors(&content).await;
        if let Some(pos) = enriched.find("<!-- diag_exception:") {
            let rest = &enriched[pos + 20..];
            if let Some(end) = rest.find(" -->") {
                self.discipline_state.last_diagnosed_error = rest[..end].to_string();
            }
        }
        let clean = if let Some(pos) = enriched.find("\n<!-- diag_exception:") {
            enriched[..pos].to_string()
        } else {
            enriched
        };

        // ── Phase 3: Task boundary cleanup ──
        if self.conversation.messages.len() > 12 {
            if let Some((content, n_msgs)) = self.ctx.compression_plan(&self.conversation) {
                self.conversation.apply_compression(n_msgs, content);
            }
        }

        self.conversation.add_user_message(&clean);

        // ── Phase 4: Reset all state ──
        self.reset_turn_state();

        // ── Phase 5: Context detection ──
        let has_file_context =
            !self.files_read_this_turn.is_empty() || !self.files_edited_this_turn.is_empty();
        self.diagnosis_read_only_turns = if has_file_context { 0 } else { 1 };
        self.planning_phase = !has_file_context;

        // ── Phase 6: Run the turn loop ──
        let _ = self.event_tx.send(AgentEvent::PhaseChange(AgentPhase::Thinking));
        self.run_turn_loop().await;
    }

    // ─────────────────────────────────────────────────────────────
    // Command handlers (extracted for clarity)
    // ─────────────────────────────────────────────────────────────

    /// Handle Cancel command — cancel the current turn and notify TUI.
    fn handle_cancel(&mut self) {
        self.cancel_token.cancel();
        self.cancel_token = CancellationToken::new();
        self.phase = AgentPhase::Idle;
        self.conversation.cancel_current_turn();
        let messages = self.conversation.messages.clone();
        let _ = self.event_tx.send(AgentEvent::TurnCancelled { messages });
    }

    /// Handle AppendInput command — queue user input before next LLM call.
    fn handle_append_input(&mut self, text: String) {
        if let Some(ref mut existing) = self.pending_input {
            existing.push('\n');
            existing.push_str(&text);
        } else {
            self.pending_input = Some(text);
        }
    }

    /// Handle ReloadConfig command — update provider and config.
    async fn handle_reload_config(&mut self, new_config: crate::config::Config) {
        let old_provider_name = self.config.default_provider.clone();
        let old_type = self.config.providers.get(&old_provider_name)
            .map(|p| p.provider_type.clone());
        self.config = new_config;
        let new_provider_name = self.config.default_provider.clone();
        let new_type = self.config.providers.get(&new_provider_name)
            .map(|p| p.provider_type.clone());

        let should_clear = reload_should_clear_conversation(
            &old_provider_name, old_type.as_deref(),
            &new_provider_name, new_type.as_deref(),
        );
        if should_clear {
            self.conversation.messages.clear();
            self.conversation.turn_tracker = crate::conversation::turn::TurnTracker::new();
            self.session_files.clear();
        }

        if let Some(provider_config) = self.config.providers.get(&new_provider_name) {
            let new_ctx = crate::ctx::for_provider(provider_config);
            self.ctx = new_ctx.clone();
            self.turn_runner.ctx = new_ctx;
            match crate::provider::create_provider(provider_config) {
                Ok(new_provider) => {
                    self.turn_runner.provider = std::sync::Arc::from(new_provider);
                    self.turn_runner.config = self.config.clone();
                }
                Err(e) => {
                    let msg = format!("{:#}", e);
                    let is_auth_gap = msg.contains("Not logged in")
                        || msg.contains("Invalid auth.toml")
                        || msg.contains("Token expired")
                        || msg.contains("Token refresh failed");
                    if is_auth_gap {
                        self.turn_runner.provider = std::sync::Arc::from(
                            crate::provider::unavailable_provider(format!(
                                "Provider 凭证不可用：{}。请使用 /login 或 /codingplan 完成配置后再试。",
                                msg
                            )),
                        );
                        self.turn_runner.config = self.config.clone();
                    } else {
                        let _ = self.event_tx.send(AgentEvent::TextDelta(format!(
                            "**Warning: failed to reload provider: {}**\n\n", e
                        )));
                    }
                }
            }
        } else {
            self.turn_runner.provider = std::sync::Arc::from(
                crate::provider::unavailable_provider(
                    "未配置 provider。请使用 /provider 添加 provider 后再试。"
                ),
            );
            self.turn_runner.config = self.config.clone();
        }
    }

    // ─────────────────────────────────────────────────────────────
    // Turn state reset logic (extracted for clarity)
    // ─────────────────────────────────────────────────────────────

    /// Detect if the user message indicates negative feedback.
    fn detect_negative_feedback(&mut self, content: &str) {
        let lower = content.to_lowercase();
        let negative_keywords = [
            "改错", "不对", "错了", "还是不行", "没用", "不是这样",
            "搞错", "又错", "白做", "越改越差", "恢复", "回滚", "撤销", "不行",
            "wrong", "not right", "still broken", "doesn't work",
            "undo", "revert", "go back", "that's worse", "stop", "broken",
        ];
        self.discipline_state.is_negative_feedback =
            content.chars().count() < 80 && negative_keywords.iter().any(|kw| lower.contains(kw));
    }

    /// Reset all state for a new turn.
    fn reset_turn_state(&mut self) {
        self.turn_tokens = 0;
        self.turn_count = 0;
        self.tool_call_count = 0;
        self.retry_count = 0;
        self.turn_start = Some(Instant::now());
        self.cancel_token = CancellationToken::new();
        self.phase = AgentPhase::Thinking;

        // Reset ctx_budget_hint to full window
        self.turn_runner.context.ctx_budget_hint
            .store(self.ctx.ctx_window(), std::sync::atomic::Ordering::Relaxed);

        // Reset discipline state
        self.discipline_state.last_reflection_at_tool_count = 0;
        self.discipline_state.consecutive_reads = 0;
        self.discipline_state.consecutive_edits_count = 0;
        self.discipline_state.silent_tool_rounds = 0;
        self.discipline_state.recent_calls.clear();
        self.discipline_state.recent_errors.clear();
        self.discipline_state.executed_cmds.clear();
        self.discipline_state.category_fail_streak.clear();
        self.discipline_state.stagnant_turns = 0;
        self.discipline_state.last_known_files = 0;
        self.discipline_state.last_targeted_reads = 0;
        self.discipline_state.targeted_read_count = 0;
        self.discipline_state.build_fail_count = 0;
        self.discipline_state.api_confirmed_working = false;
        self.discipline_state.consecutive_edits_file = None;
        self.discipline_state.sleep_count = 0;
        self.discipline_state.consecutive_verify_count = 0;
        self.discipline_state.scouting_count = 0;
        self.discipline_state.file_read_counts.clear();

        self.files_read_this_turn.clear();
        self.files_edited_this_turn.clear();
        self.turn_runner.recently_edited_files.clear();

        self.subtask_driver = subtask_driver::SubtaskDriver::new();
        self.plan_text = None;
        self.session_files.clear();

        // Initialize datalog for this turn
        let model_name = self.turn_runner.provider.model_name().to_string();
        self.datalog.begin_turn(&self.current_task, &model_name, self.ctx.ctx_window());
    }

    /// Manual `/compact` entry point. Mechanical only.
    fn run_compact(&mut self, prompt: Option<String>) {
        if prompt.is_some() {
            let _ = self.event_tx.send(AgentEvent::TextDelta(
                "(note: custom compaction prompt accepted but not yet implemented — running mechanical compact)\n"
                    .to_string(),
            ));
        }
        let before = self.conversation.messages.len();
        let Some((content, n_msgs)) = self.ctx.compression_plan(&self.conversation) else {
            let _ = self.event_tx.send(AgentEvent::TextDelta(
                "(nothing to compact — conversation is short)\n".to_string(),
            ));
            return;
        };
        self.conversation.apply_compression(n_msgs, content);
        self.inject_post_compress_state();
        let removed = before.saturating_sub(self.conversation.messages.len());
        let _ = self.event_tx.send(AgentEvent::TextDelta(format!(
            "(compacted — dropped {} message{})\n",
            removed,
            if removed == 1 { "" } else { "s" },
        )));

        // Refresh cached ContextStats
        let system_prompt = self.build_system_prompt();
        let (msgs, _) = self.ctx.build_messages(&self.conversation, &system_prompt, "");
        self.emit_rich_context_stats(&self.conversation, &msgs);
    }
}
