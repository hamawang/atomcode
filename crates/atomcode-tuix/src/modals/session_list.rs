// crates/atomcode-tuix/src/modals/session_list.rs
//
// `/sessions` modal — centralized session manager.
//
// Lists all sessions for the current project with type-to-filter search.
// Up/Down navigates, Enter loads, `/` enters command mode where:
//   n = new session, r = rename, d = delete (two-press), l = clear all
// Esc cancels.

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Result;
use atomcode_core::agent::AgentCommand;
use atomcode_core::session::{SessionId, SessionMeta};
use crossterm::event::{KeyCode, KeyModifiers};

use super::{Modal, ModalAction};
use crate::event_loop::{build_status, perform_session_rename, reset_to_new_session, Buffer, LoopCtx};
use crate::render::{MenuKind, MenuPayload, Renderer, UiLine};
use crate::state::UiState;

// ── Command-mode key bindings (single source of truth) ──
/// Trigger to enter command mode
const CMD_TRIGGER: char = '/';
/// Start a new session
const CMD_NEW: char = 'n';
/// Rename selected session
const CMD_RENAME: char = 'r';
/// Delete selected session (two-press)
const CMD_DELETE: char = 'd';
/// Clear all sessions (two-press)
const CMD_CLEAR_ALL: char = 'l';
/// Key to cancel / escape
const CMD_CANCEL: &str = "Esc";
/// String equivalents for i18n parameters (must match the char constants above).
const CMD_TRIGGER_STR: &str = "/";
const CMD_NEW_STR: &str = "n";
const CMD_RENAME_STR: &str = "r";
const CMD_DELETE_STR: &str = "d";
const CMD_CLEAR_ALL_STR: &str = "l";

/// Input mode for the session list modal.
#[derive(PartialEq)]
pub enum InputMode {
    /// Normal filter mode — typing filters sessions, Up/Down navigates.
    Normal,
    /// Command mode — single letters trigger actions (n/r/d/l).
    Command,
    /// Rename editing — typing edits the session name, Enter confirms.
    Rename,
}

pub struct SessionList {
    /// All sessions for the project (including empty ones).
    pub sessions: Vec<SessionMeta>,
    /// User-typed filter text. Empty string = show all.
    pub query: String,
    /// Indices into `sessions` that match `query` (case-insensitive substring).
    /// Always points to valid `sessions` entries; rebuilt on filter or data change.
    pub filtered: Vec<usize>,
    /// Index into the displayed menu items (0 = header, 1 = blank separator, 2+ = sessions).
    pub selected: usize,
    /// Index into `sessions` awaiting delete confirmation, or None.
    pub confirm_delete: Option<usize>,
    /// Awaiting clear-all confirmation.
    pub confirm_clear_all: bool,
    /// Status message shown in the footer (overwrites previous status).
    pub status_msg: Option<String>,
    /// Current input mode.
    pub mode: InputMode,
    /// The new name being edited for rename.
    pub rename_buffer: String,
    /// The current active session id (for displaying the * marker).
    pub current_session_id: Option<SessionId>,
    /// Cached menu items — rebuilt on mutation, cloned on draw.
    pub menu_items: Vec<(String, String)>,
}

impl SessionList {
    /// Open the session list modal with all available sessions.
    pub fn open(sessions: Vec<SessionMeta>, current_session_id: Option<SessionId>) -> Self {
        let filtered: Vec<usize> = (0..sessions.len()).collect();
        let mut slf = Self {
            sessions,
            query: String::new(),
            filtered,
            selected: 2,
            confirm_delete: None,
            confirm_clear_all: false,
            status_msg: None,
            mode: InputMode::Normal,
            rename_buffer: String::new(),
            current_session_id,
            menu_items: Vec::new(),
        };
        // items = header(0) + blank(1) + sessions(2..)
        slf.reset_selection();
        slf.rebuild_menu();
        slf
    }

    /// Recompute `filtered` indices from `query` and reset selection.
    fn recompute_filter(&mut self) {
        let q = self.query.to_lowercase();
        let len = self.sessions.len();
        self.filtered = (0..len)
            .filter(|&i| q.is_empty() || self.sessions[i].name.to_lowercase().contains(&q))
            .collect();
        self.reset_selection();
    }

    /// Reset the selection to the first session or blank separator if empty.
    fn reset_selection(&mut self) {
        self.selected = if self.filtered.is_empty() { 1 } else { 2 };
    }

    /// Rebuild the cached `menu_items` vector from the current state.
    /// Called by every mutation so `draw()` just clones the cache.
    fn rebuild_menu(&mut self) {
        // Empty state — no sessions at all
        if self.sessions.is_empty() {
            let label = if self.query.is_empty() {
                crate::i18n::t(crate::i18n::Msg::SessionEmpty).into_owned()
            } else {
                crate::i18n::t(crate::i18n::Msg::SessionNoMatch { query: &self.query })
                    .into_owned()
            };
            self.menu_items = vec![(label, String::new())];
            return;
        }

        // Filtered empty — sessions exist but query matches none
        if self.filtered.is_empty() {
            let label = crate::i18n::t(crate::i18n::Msg::SessionNoMatch { query: &self.query });
            self.menu_items = vec![(label.into_owned(), String::new())];
            return;
        }

        let total_items = self.filtered.len();
        // items = header(0) + blank(1) + sessions(2..)
        let mut items: Vec<(String, String)> = Vec::with_capacity(total_items + 2);

        // Shortcut-hint header row (index 0) — right-aligned via empty name + desc
        items.push((
            String::new(),
            crate::i18n::t(crate::i18n::Msg::SessionListHeader {
                cmd: CMD_TRIGGER_STR,
                new: CMD_NEW_STR,
                rename: CMD_RENAME_STR,
                delete: CMD_DELETE_STR,
                clear: CMD_CLEAR_ALL_STR,
                esc: CMD_CANCEL,
            })
            .into_owned(),
        ));
        // Blank separator row (index 1)
        items.push((String::new(), String::new()));

        for &session_idx in &self.filtered {
            let s = &self.sessions[session_idx];
            let msgs = crate::i18n::t(crate::i18n::Msg::SessionMsgCount {
                count: s.message_count,
            });
            let desc = format!("{} · {}", msgs, humanize_age(s.updated_at));

            let is_active = self.current_session_id.as_ref().is_some_and(|id| id == &s.id);
            let prefix = if is_active { "* " } else { "" };

            // If in rename editing mode and this is the selected item, show buffer
            if self.mode == InputMode::Rename
                && self.selected > 1
                && self.filtered.get(self.selected - 2) == Some(&session_idx)
            {
                items.push((
                    format!(
                        "{}{}",
                        prefix,
                        crate::i18n::t(crate::i18n::Msg::SessionRenameEditing {
                            buffer: &self.rename_buffer,
                        })
                    ),
                    desc,
                ));
            } else {
                items.push((format!("{}{}", prefix, s.name), desc));
            }
        }

        self.menu_items = items;
    }

    /// Move selection up one item, cancel any pending confirmation.
    pub fn up(&mut self) {
        if self.filtered.is_empty() {
            self.selected = 1;
            return;
        }
        if self.selected > 2 {
            self.selected -= 1;
        }
        self.clear_confirmations();
    }

    /// Move selection down one item, cancel any pending confirmation.
    pub fn down(&mut self) {
        if self.filtered.is_empty() {
            self.selected = 1;
            return;
        }
        // items = header(0) + blank(1) + N sessions, so max valid index = filtered.len() + 1
        let max = self.filtered.len() + 1;
        if self.selected < max {
            self.selected += 1;
        }
        self.clear_confirmations();
    }

    /// Cancel any pending delete / clear-all confirmation.
    fn clear_confirmations(&mut self) {
        self.confirm_delete = None;
        self.confirm_clear_all = false;
    }

    /// Rebuild filtered menu and redraw after a filter query change.
    fn apply_filter(&mut self, buf: &Buffer, state: &UiState, ctx: &LoopCtx, renderer: &mut dyn Renderer) {
        self.recompute_filter();
        self.rebuild_menu();
        self.clear_confirmations();
        self.status_msg = None;
        self.draw(buf, state, ctx, renderer);
    }

    /// Returns the `sessions` index corresponding to the current menu selection,
    /// or `None` if the shortcut-hint header is selected or there is no match.
    pub fn chosen_session_idx(&self) -> Option<usize> {
        if self.selected <= 1 {
            return None;
        }
        self.filtered.get(self.selected - 2).copied()
    }

    /// Return the `SessionId` of the currently selected session, if any.
    pub fn chosen_id(&self) -> Option<SessionId> {
        let i = self.chosen_session_idx()?;
        self.sessions.get(i).map(|s| s.id.clone())
    }

    /// If a session is selected, returns its `sessions` index.
    /// Otherwise sets a "none selected" status message, redraws, and returns `None`.
    fn require_selected_session(
        &mut self,
        buf: &Buffer,
        state: &UiState,
        ctx: &LoopCtx,
        renderer: &mut dyn Renderer,
    ) -> Option<usize> {
        let Some(idx) = self.chosen_session_idx() else {
            self.status_msg = Some(
                crate::i18n::t(crate::i18n::Msg::SessionNoneSelected).into_owned(),
            );
            self.draw(buf, state, ctx, renderer);
            return None;
        };
        Some(idx)
    }

    /// Refresh `sessions` from disk so another process's rename/delete is visible.
    /// Preserves the current selection by session ID.
    fn refresh(&mut self, ctx: &LoopCtx) {
        let prev_id = self.chosen_id();
        // Re-read all metadata from disk (reads *.meta files on every call).
        // On I/O failure, preserve the existing sessions instead of silently clearing.
        if let Ok(fresh) = ctx.session_manager.list() {
            self.sessions = fresh;
        }
        self.recompute_filter();
        // Re-target the selection to the previously selected session (if still present).
        if let Some(ref pid) = prev_id {
            if let Some(pos) = self
                .filtered
                .iter()
                .position(|&fi| self.sessions.get(fi).map(|s| &s.id) == Some(pid))
            {
                self.selected = pos + 2;
            }
        }
        self.clear_confirmations();
        self.rebuild_menu();
    }

    /// Handle rename editing mode — input frozen, Esc/Enter/Backspace/Char
    fn handle_rename_editing(
        &mut self,
        code: KeyCode,
        mods: KeyModifiers,
        buf: &mut Buffer,
        state: &mut UiState,
        ctx: &mut LoopCtx,
        renderer: &mut dyn Renderer,
    ) -> Result<ModalAction> {
        self.clear_confirmations();
        match code {
            KeyCode::Esc => {
                self.mode = InputMode::Normal;
                self.rename_buffer.clear();
                self.status_msg = None;
                self.rebuild_menu();
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Enter => {
                if let Some(idx) = self.chosen_session_idx() {
                    if let Some(session_meta) = self.sessions.get(idx) {
                        let id = session_meta.id.clone();
                        // Reject name `/` exactly (conflicts with command-mode `/` key)
                        if self.rename_buffer.trim() == "/" {
                            self.status_msg = Some(
                                crate::i18n::t(crate::i18n::Msg::SessionNameReserved {
                                    name: "/",
                                })
                                .into_owned(),
                            );
                        } else {
                            match perform_session_rename(
                                &ctx.session_manager,
                                &id,
                                &self.rename_buffer,
                            ) {
                                Ok((old_name, new_name)) => {
                                    // Exit edit mode before refresh() so rebuild_menu builds correct items.
                                    self.mode = InputMode::Normal;
                                    self.rename_buffer.clear();
                                    self.refresh(ctx);
                                    renderer.render(UiLine::CommandOutput(
                                        crate::i18n::t(crate::i18n::Msg::SessionRenamed {
                                            old: &old_name,
                                            new: &new_name,
                                        })
                                        .into_owned(),
                                    ));
                                    renderer.flush();
                                }
                                Err(err) => {
                                    self.refresh(ctx);
                                    self.status_msg = Some(err);
                                }
                            }
                        }
                    }
                }
                self.rebuild_menu();
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Backspace => {
                self.rename_buffer.pop();
                self.rebuild_menu();
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) => {
                self.rename_buffer.push(c);
                self.rebuild_menu();
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            _ => {
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
        }
    }

    /// Execute the confirmed delete for a session, refresh state, and set status.
    fn execute_delete(&mut self, idx: usize, ctx: &mut LoopCtx) {
        if let Some(session) = self.sessions.get(idx) {
            let id = session.id.clone();
            let name = session.name.clone();
            match ctx.session_manager.delete(&id) {
                Ok(()) => {
                    self.refresh(ctx);
                    self.status_msg = Some(
                        crate::i18n::t(crate::i18n::Msg::SessionDeleted { name: &name })
                            .into_owned(),
                    );
                }
                Err(e) => {
                    self.refresh(ctx);
                    self.status_msg = Some(
                        crate::i18n::t(crate::i18n::Msg::SessionDeleteFailed {
                            error: &e.to_string(),
                        })
                        .into_owned(),
                    );
                }
            }
        }
    }

    /// Show the first-press delete confirmation message.
    fn prompt_delete(&mut self, idx: usize) {
        self.confirm_delete = Some(idx);
        self.confirm_clear_all = false;
        if let Some(session) = self.sessions.get(idx) {
            let delete_key = String::from(CMD_DELETE);
            self.status_msg = Some(
                crate::i18n::t(crate::i18n::Msg::SessionConfirmDoubleCheck {
                    key: &delete_key,
                    name: &session.name,
                    cancel: CMD_CANCEL,
                })
                .into_owned(),
            );
        }
    }

    /// Execute the confirmed clear-all: delete every session, reset state, render feedback.
    fn execute_clear_all(
        &mut self,
        ctx: &mut LoopCtx,
        state: &mut UiState,
        renderer: &mut dyn Renderer,
    ) -> Result<ModalAction> {
        let ids: Vec<SessionId> = self.sessions.iter().map(|s| s.id.clone()).collect();
        let count = ids.len();
        let mut fail_count = 0;
        for id in &ids {
            if ctx.session_manager.delete(id).is_err() {
                fail_count += 1;
            }
        }
        reset_to_new_session(ctx, state, renderer);
        if fail_count > 0 {
            if count > fail_count {
                renderer.render(UiLine::CommandOutput(
                    crate::i18n::t(crate::i18n::Msg::SessionClearAllDone {
                        count: count - fail_count,
                    })
                    .into_owned(),
                ));
            }
            renderer.render(UiLine::Error(
                crate::i18n::t(crate::i18n::Msg::SessionClearAllFailCount {
                    count: fail_count,
                })
                .into_owned(),
            ));
        } else {
            renderer.render(UiLine::CommandOutput(
                crate::i18n::t(crate::i18n::Msg::SessionClearAllDone { count })
                    .into_owned(),
            ));
        }
        renderer.flush();
        self.clear_confirmations();
        Ok(ModalAction::Close)
    }

    /// Show the first-press clear-all confirmation message.
    fn prompt_clear_all(&mut self) {
        self.confirm_clear_all = true;
        self.confirm_delete = None;
        let clear_key = String::from(CMD_CLEAR_ALL);
        self.status_msg = Some(
            crate::i18n::t(crate::i18n::Msg::SessionConfirmDoubleCheck {
                key: &clear_key,
                name: "",
                cancel: CMD_CANCEL,
            })
            .into_owned(),
        );
    }

    /// Command mode: input frozen, single letters trigger actions (Esc/n/r/d/l/Up/Down).
    fn handle_command_key(
        &mut self,
        code: KeyCode,
        buf: &mut Buffer,
        state: &mut UiState,
        ctx: &mut LoopCtx,
        renderer: &mut dyn Renderer,
    ) -> Result<ModalAction> {
        match code {
            KeyCode::Esc => {
                self.mode = InputMode::Normal;
                self.status_msg = None;
                self.clear_confirmations();
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Char(CMD_NEW) => {
                // Start a new session (same as `/session` command)
                reset_to_new_session(ctx, state, renderer);
                Ok(ModalAction::Close)
            }
            KeyCode::Char(CMD_RENAME) => {
                // Start rename editing for selected session
                let Some(idx) = self.require_selected_session(buf, state, ctx, renderer) else {
                    return Ok(ModalAction::Continue);
                };
                if let Some(session) = self.sessions.get(idx) {
                    self.rename_buffer = session.name.clone();
                    self.mode = InputMode::Rename;
                    self.rebuild_menu();
                    self.draw(buf, state, ctx, renderer);
                }
                Ok(ModalAction::Continue)
            }
            KeyCode::Char(CMD_DELETE) => {
                // Delete selected session (with confirmation)
                let Some(idx) = self.require_selected_session(buf, state, ctx, renderer) else {
                    return Ok(ModalAction::Continue);
                };
                if self.confirm_delete == Some(idx) {
                    self.execute_delete(idx, ctx);
                } else {
                    self.prompt_delete(idx);
                }
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Char(CMD_CLEAR_ALL) => {
                if self.confirm_clear_all {
                    return self.execute_clear_all(ctx, state, renderer);
                }
                self.prompt_clear_all();
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Up => {
                self.up();
                self.status_msg = None;
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Down => {
                self.down();
                self.status_msg = None;
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            // Enter in command mode: exit back to filter mode
            KeyCode::Enter => {
                self.mode = InputMode::Normal;
                self.status_msg = None;
                self.clear_confirmations();
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            _ => {
                Ok(ModalAction::Continue)
            }
        }
    }

    /// Load the currently selected session and set up the conversation context.
    fn load_selected_session(
        &mut self,
        state: &mut UiState,
        ctx: &mut LoopCtx,
        renderer: &mut dyn Renderer,
    ) -> Result<ModalAction> {
        // No session selected or filter matched nothing
        if self.filtered.is_empty() {
            return Ok(ModalAction::Continue);
        }
        let Some(id) = self.chosen_id() else {
            return Ok(ModalAction::Continue);
        };
        // If the selected session is already the active one, just close
        if self.current_session_id.as_ref() == Some(&id) {
            return Ok(ModalAction::Close);
        }
        match ctx.session_manager.load(&id) {
            Ok(session) => {
                ctx.current_session_id = Some(id);
                crate::modals::session_picker::replay_session(renderer, &session, true);
                if let Err(e) = ctx.agent.cmd_tx.send(AgentCommand::SetConversation(
                    session.to_conversation_snapshot(),
                )) {
                    // Agent channel closed (shutdown / restart). Session is still loaded
                    // locally; the agent will sync on its next cycle.
                    renderer.render(UiLine::Error(
                        crate::i18n::t(crate::i18n::Msg::SessionSetConversationFailed {
                            error: &e.to_string(),
                        })
                        .into_owned(),
                    ));
                    renderer.flush();
                }
                crate::event_loop::commands::bind_telemetry_to_session(ctx, &session);
                ctx.current_session = session;
                ctx.bg_manager
                    .set_foreground_session(ctx.current_session.clone());
                state.on_turn_complete();
                self.clear_confirmations();
                Ok(ModalAction::Close)
            }
            Err(e) => {
                // Reset session state on load failure
                ctx.current_session_id = None;
                state.total_tokens = 0;
                state.thinking_idx = 0;
                state.on_turn_complete();
                let msg = format!("{}", e);
                renderer.render(UiLine::Error(
                    crate::i18n::t(crate::i18n::Msg::SessionLoadFailed { error: &msg })
                        .into_owned(),
                ));
                renderer.flush();
                self.clear_confirmations();
                Ok(ModalAction::Close)
            }
        }
    }
}

impl Modal for SessionList {
    fn handle_key(
        &mut self,
        code: KeyCode,
        mods: KeyModifiers,
        buf: &mut Buffer,
        state: &mut UiState,
        ctx: &mut LoopCtx,
        renderer: &mut dyn Renderer,
    ) -> Result<ModalAction> {
        // Handle rename editing mode — no refresh needed during buffer editing.
        if self.mode == InputMode::Rename {
            return self.handle_rename_editing(code, mods, buf, state, ctx, renderer);
        }

        // Command mode: input frozen, single letters trigger actions.
        // Check BEFORE refresh() so confirm_delete/confirm_clear_all survive.
        if self.mode == InputMode::Command {
            return self.handle_command_key(code, buf, state, ctx, renderer);
        }

        // Refresh sessions from disk so cross-process rename/delete is visible.
        // Skip when the key will close or cancel the modal — Esc handles
        // both confirmation cancellation and modal close in the match below,
        // so refresh (which clears confirm state) must not run before it.
        // Also skip for Backspace and Char — those call apply_filter() below,
        // which handles recompute + rebuild + draw on its own.
        let needs_refresh = code != KeyCode::Enter
            && code != KeyCode::Esc
            && code != KeyCode::Backspace
            && !matches!(code, KeyCode::Char(_));
        if needs_refresh {
            self.refresh(ctx);
        }

        match code {
            KeyCode::Up => {
                self.up();
                self.status_msg = None;
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Down => {
                self.down();
                self.status_msg = None;
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Backspace => {
                self.query.pop();
                self.apply_filter(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            // / → enter command mode (always)
            KeyCode::Char(CMD_TRIGGER) if !mods.contains(KeyModifiers::CONTROL) => {
                self.mode = InputMode::Command;
                self.status_msg = None;
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            // Plain chars (no Ctrl) → filter input only
            KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) => {
                self.query.push(c);
                self.apply_filter(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Enter => self.load_selected_session(state, ctx, renderer),
            KeyCode::Esc => {
                if self.confirm_delete.is_some() || self.confirm_clear_all {
                    self.clear_confirmations();
                    self.status_msg = None;
                    self.draw(buf, state, ctx, renderer);
                    Ok(ModalAction::Continue)
                } else {
                    Ok(ModalAction::Close)
                }
            }
            _ => Ok(ModalAction::Continue),
        }
    }

    fn handle_paste(
        &mut self,
        text: &str,
        buf: &mut Buffer,
        state: &mut UiState,
        ctx: &mut LoopCtx,
        renderer: &mut dyn Renderer,
    ) -> Result<ModalAction> {
        match self.mode {
            InputMode::Rename => {
                self.rename_buffer.push_str(text);
                buf.insert_paste(text.to_string());
                self.rebuild_menu();
                self.draw(buf, state, ctx, renderer);
            }
            InputMode::Normal => {
                self.query.push_str(text);
                buf.insert_paste(text.to_string());
                self.apply_filter(buf, state, ctx, renderer);
            }
            InputMode::Command => {
                // Command mode ignores pasted text
            }
        }
        Ok(ModalAction::Continue)
    }

    fn draw(&self, buf: &Buffer, state: &UiState, ctx: &LoopCtx, renderer: &mut dyn Renderer) {
        let payload = build_menu_payload(self);
        let mut status = build_status(state, ctx);
        if self.mode == InputMode::Command {
            status.session_name =
                Some(crate::i18n::t(crate::i18n::Msg::SessionCommandMode).into_owned());
        }
        if let Some(msg) = &self.status_msg {
            // Warning for confirmation states
            let severity = if self.confirm_delete.is_some() || self.confirm_clear_all {
                crate::render::HintSeverity::Warning
            } else {
                crate::render::HintSeverity::Info
            };
            status.hint = Some((msg.clone(), severity));
        }
        renderer.render(UiLine::InputPrompt {
            buf: buf.text.clone(),
            cursor_byte: buf.cursor,
            menu: Some(payload),
            status,
            attachments: Vec::new(),
        });
        renderer.flush();
    }
}

fn build_menu_payload(p: &SessionList) -> MenuPayload {
    MenuPayload {
        items: p.menu_items.clone(),
        selected: if p.sessions.is_empty() || p.filtered.is_empty() {
            0
        } else {
            p.selected
        },
        kind: MenuKind::TwoColumn {
            row_prefix: "",
            selected_marker: "▸",
        },
    }
}

fn humanize_age(ts: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(ts);
    let d = now.saturating_sub(ts);
    if d < 60 {
        crate::i18n::t(crate::i18n::Msg::SessionTimeJustNow).into_owned()
    } else if d < 3600 {
        crate::i18n::t(crate::i18n::Msg::SessionTimeMinAgo { n: d / 60 }).into_owned()
    } else if d < 86400 {
        crate::i18n::t(crate::i18n::Msg::SessionTimeHourAgo { n: d / 3600 }).into_owned()
    } else {
        crate::i18n::t(crate::i18n::Msg::SessionTimeDayAgo { n: d / 86400 }).into_owned()
    }
}
