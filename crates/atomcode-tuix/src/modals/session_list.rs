// crates/atomcode-tuix/src/modals/session_list.rs
//
// `/sessions` modal — centralized session manager.
//
// Lists all sessions for the current project with type-to-filter search.
// Up/Down navigates, Enter loads, `/` enters command mode where:
//   n = new session, r = rename, d = delete (two-press), l = clear all
// Esc cancels.

use anyhow::Result;
use atomcode_core::agent::AgentCommand;
use atomcode_core::session::{SessionId, SessionMeta};
use crossterm::event::{KeyCode, KeyModifiers};

use super::{Modal, ModalAction};
use crate::event_loop::{build_status, perform_session_rename, Buffer, LoopCtx};
use crate::render::{MenuKind, MenuPayload, Renderer, UiLine};
use crate::state::UiState;

pub struct SessionList {
    /// All sessions for the project (including empty ones).
    pub sessions: Vec<SessionMeta>,
    /// User-typed filter text. Empty string = show all.
    pub query: String,
    /// Indices into `sessions` that match `query` (case-insensitive substring).
    pub filtered: Vec<usize>,
    /// Index into the displayed menu items (0 = header, 1 = blank separator, 2+ = sessions).
    pub selected: usize,
    /// Index into `sessions` awaiting delete confirmation, or None.
    pub confirm_delete: Option<usize>,
    /// Awaiting clear-all confirmation.
    pub confirm_clear_all: bool,
    /// Status message shown in the footer (overwrites previous status).
    pub status_msg: Option<String>,
    /// Whether we are in rename editing mode.
    pub rename_editing: bool,
    /// The new name being edited for rename.
    pub rename_buffer: String,
    /// The current active session id (for displaying the ▶ marker).
    pub current_session_id: Option<SessionId>,
    /// Whether the modal is in command mode (`/` triggered, input frozen).
    pub command_mode: bool,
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
            rename_editing: false,
            rename_buffer: String::new(),
            current_session_id,
            command_mode: false,
            menu_items: Vec::new(),
        };
        // items = header(0) + blank(1) + sessions(2..)
        slf.reset_selection();
        slf.rebuild_menu();
        slf
    }

    /// Re-filter the session list against `query` and rebuild cached menu items.
    pub fn update_filter(&mut self) {
        let q = self.query.to_lowercase();
        let len = self.sessions.len();
        self.filtered = (0..len)
            .filter(|&i| q.is_empty() || self.sessions[i].name.to_lowercase().contains(&q))
            .collect();
        // items = header(0) + blank(1) + sessions(2..)
        self.reset_selection();
        self.rebuild_menu();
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
            crate::i18n::t(crate::i18n::Msg::SessionListHeader).into_owned(),
        ));
        // Blank separator row (index 1)
        items.push((String::new(), String::new()));

        for &session_idx in &self.filtered {
            let s = &self.sessions[session_idx];
            let msgs = crate::i18n::t(crate::i18n::Msg::SessionMsgCount {
                count: s.message_count,
            });
            let desc = format!("{} · {}", msgs, humanize_age(s.updated_at));

            // Show ▶ prefix for the current active session
            let is_active = self.current_session_id.as_ref().is_some_and(|id| id == &s.id);
            let prefix = if is_active { "▶ " } else { "" };

            // If in rename editing mode and this is the selected item, show buffer
            // `self.selected` is menu-item index — subtract 2 to get filtered index (header+blank).
            if self.rename_editing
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
        self.confirm_delete = None;
        self.confirm_clear_all = false;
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
        self.confirm_delete = None;
        self.confirm_clear_all = false;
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

    /// Refresh `sessions` from disk so another process's rename/delete is visible.
    /// Preserves the current selection by session ID.
    fn refresh(&mut self, ctx: &LoopCtx) {
        let prev_id = self.chosen_id();
        // Re-read all metadata from disk (reads *.meta files on every call).
        // On I/O failure, preserve the existing sessions instead of silently clearing.
        if let Ok(fresh) = ctx.session_manager.list() {
            self.sessions = fresh;
        }
        self.update_filter();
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
        self.confirm_delete = None;
        self.confirm_clear_all = false;
        match code {
            KeyCode::Esc => {
                self.rename_editing = false;
                self.rename_buffer.clear();
                self.rebuild_menu();
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Enter => {
                let renamed = 'inner: {
                    let Some(idx) = self.chosen_session_idx() else {
                        break 'inner false;
                    };
                    let Some(session_meta) = self.sessions.get(idx) else {
                        break 'inner false;
                    };
                    let id = session_meta.id.clone();
                    // Reject name `/` exactly (conflicts with command-mode `/` key)
                    if self.rename_buffer.trim() == "/" {
                        self.status_msg = Some(
                            crate::i18n::t(crate::i18n::Msg::SessionNameControlChars)
                                .into_owned(),
                        );
                        break 'inner false;
                    }
                    match perform_session_rename(
                        &ctx.session_manager,
                        &id,
                        &self.rename_buffer,
                    ) {
                        Ok((old_name, new_name)) => {
                            if let Some(s) = self.sessions.get_mut(idx) {
                                s.name = new_name.clone();
                            }
                            let prev_id = id.clone();
                            self.update_filter();
                            // selected was reset by update_filter; re-target the
                            // renamed session in menu-item space (+2 for header+blank).
                            self.selected = self
                                .filtered
                                .iter()
                                .position(|&fi| self.sessions.get(fi).map(|s| &s.id) == Some(&prev_id))
                                .map(|p| p + 2)
                                .unwrap_or(2);
                            renderer.render(UiLine::CommandOutput(
                                crate::i18n::t(crate::i18n::Msg::SessionRenamed {
                                    old: &old_name,
                                    new: &new_name,
                                })
                                .into_owned(),
                            ));
                            renderer.flush();
                            true
                        }
                        Err(err) => {
                            self.status_msg = Some(err);
                            false
                        }
                    }
                };
                if renamed {
                    self.rename_editing = false;
                    self.rename_buffer.clear();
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
                self.command_mode = false;
                self.status_msg = None;
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Char('n') => {
                // Start a new session (same as the `/session` CLI command)
                crate::event_loop::commands::reset_to_new_session(ctx, state, renderer);
                Ok(ModalAction::Close)
            }
            KeyCode::Char('r') => {
                // Start rename editing for selected session
                let Some(idx) = self.chosen_session_idx() else {
                    self.status_msg = Some(
                        crate::i18n::t(crate::i18n::Msg::SessionNoneSelected).into_owned(),
                    );
                    self.draw(buf, state, ctx, renderer);
                    return Ok(ModalAction::Continue);
                };
                if let Some(session) = self.sessions.get(idx) {
                    self.rename_buffer = session.name.clone();
                    self.rename_editing = true;
                    self.command_mode = false;
                    self.rebuild_menu();
                    self.draw(buf, state, ctx, renderer);
                }
                Ok(ModalAction::Continue)
            }
            KeyCode::Char('d') => {
                // Delete selected session (with confirmation)
                let Some(idx) = self.chosen_session_idx() else {
                    self.status_msg = Some(
                        crate::i18n::t(crate::i18n::Msg::SessionNoneSelected).into_owned(),
                    );
                    self.draw(buf, state, ctx, renderer);
                    return Ok(ModalAction::Continue);
                };
                if self.confirm_delete == Some(idx) {
                    // Second press: confirm delete
                    if let Some(session) = self.sessions.get(idx) {
                        let id = session.id.clone();
                        match ctx.session_manager.delete(&id) {
                            Ok(()) => {
                                let name = session.name.clone();
                                self.sessions.remove(idx);
                                self.confirm_delete = None;
                                self.update_filter();
                                // If filtered is empty after deletion, move to blank row
                                if self.filtered.is_empty() {
                                    self.selected = 1;
                                } else {
                                    self.selected = self
                                        .filtered
                                        .iter()
                                        .position(|&fi| fi >= idx)
                                        .map(|p| p + 2)
                                        .unwrap_or(2)
                                        .clamp(2, self.filtered.len() + 1);
                                }
                                self.status_msg = Some(
                                    crate::i18n::t(crate::i18n::Msg::SessionDeleted {
                                        name: &name,
                                    })
                                    .into_owned(),
                                );
                            }
                            Err(e) => {
                                self.confirm_delete = None;
                                self.status_msg = Some(
                                    crate::i18n::t(crate::i18n::Msg::SessionDeleteFailed {
                                        error: &e.to_string(),
                                    })
                                    .into_owned(),
                                );
                            }
                        }
                    }
                } else {
                    // First press: ask for confirmation
                    self.confirm_delete = Some(idx);
                    self.confirm_clear_all = false;
                    if let Some(session) = self.sessions.get(idx) {
                        self.status_msg = Some(
                            crate::i18n::t(crate::i18n::Msg::SessionConfirmDoubleCheck {
                                key: "d",
                                name: &session.name,
                                cancel: "Esc",
                            })
                            .into_owned(),
                        );
                    }
                }
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Char('l') => {
                // Delete ALL sessions then create a new one
                if self.confirm_clear_all {
                    // Second press: confirm delete all
                    let ids: Vec<SessionId> =
                        self.sessions.iter().map(|s| s.id.clone()).collect();
                    let count = ids.len();
                    let mut fail_count = 0;
                    for id in &ids {
                        if ctx.session_manager.delete(id).is_err() {
                            fail_count += 1;
                        }
                    }
                    crate::event_loop::commands::reset_to_new_session(ctx, state, renderer);
                    if count > 0 {
                        if fail_count > 0 {
                            renderer.render(UiLine::CommandOutput(
                                crate::i18n::t(crate::i18n::Msg::SessionClearAllDone {
                                    count: count - fail_count,
                                })
                                .into_owned(),
                            ));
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
                    }
                    Ok(ModalAction::Close)
                } else {
                    // First press: ask for confirmation
                    self.confirm_clear_all = true;
                    self.confirm_delete = None;
                    self.status_msg = Some(
                        crate::i18n::t(crate::i18n::Msg::SessionConfirmDoubleCheck {
                            key: "l",
                            name: "",
                            cancel: "Esc",
                        })
                        .into_owned(),
                    );
                    self.draw(buf, state, ctx, renderer);
                    Ok(ModalAction::Continue)
                }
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
            _ => {
                // Other keys ignored in command mode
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
                ctx.agent
                    .cmd_tx
                    .send(AgentCommand::SetConversation(
                        session.to_conversation_snapshot(),
                    ))
                    .unwrap_or_else(|e| {
                        // Agent channel closed (shutdown / restart). Session is still loaded
                        // locally; the agent will sync on its next cycle.
                        eprintln!("[session_list] failed to send SetConversation: {e}");
                    });
                crate::event_loop::commands::bind_telemetry_to_session(ctx, &session);
                ctx.current_session = session;
                ctx.bg_manager
                    .set_foreground_session(ctx.current_session.clone());
                state.on_turn_complete();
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
        if self.rename_editing {
            return self.handle_rename_editing(code, mods, buf, state, ctx, renderer);
        }

        // Refresh sessions from disk so cross-process rename/delete is visible.
        self.refresh(ctx);

        // Command mode: input frozen, single letters trigger actions
        if self.command_mode {
            return self.handle_command_key(code, buf, state, ctx, renderer);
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
                self.update_filter();
                self.confirm_delete = None;
                self.confirm_clear_all = false;
                self.status_msg = None;
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            // / → enter command mode (always)
            KeyCode::Char('/') if !mods.contains(KeyModifiers::CONTROL) => {
                self.command_mode = true;
                self.status_msg = None;
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            // Plain chars (no Ctrl) → filter input only
            KeyCode::Char(c) if !mods.contains(KeyModifiers::CONTROL) => {
                self.query.push(c);
                self.update_filter();
                self.confirm_delete = None;
                self.confirm_clear_all = false;
                self.status_msg = None;
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Enter => self.load_selected_session(state, ctx, renderer),
            KeyCode::Esc => {
                if self.confirm_delete.is_some() || self.confirm_clear_all {
                    self.confirm_delete = None;
                    self.confirm_clear_all = false;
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

    fn draw(&self, buf: &Buffer, state: &UiState, ctx: &LoopCtx, renderer: &mut dyn Renderer) {
        let payload = build_menu_payload(self);
        let mut status = build_status(state, ctx);
        if self.command_mode {
            status.session_name =
                Some(crate::i18n::t(crate::i18n::Msg::SessionCommandMode).into_owned());
        }
        if let Some(msg) = &self.status_msg {
            // Dangerous operations (delete / clear all) use Warning → red text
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
    use std::time::{SystemTime, UNIX_EPOCH};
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
