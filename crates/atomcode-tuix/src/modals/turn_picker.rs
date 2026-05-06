// crates/atomcode-tuix/src/modals/turn_picker.rs
//
// `/branch` modal — conversation turn picker.
//
// Lists all turns in the current conversation with their first user
// message (truncated) and message count. Up/Down navigates, Enter
// forks the session at the selected turn via
// `AgentCommand::BranchSession`, Esc cancels.

use anyhow::Result;
use atomcode_core::agent::AgentCommand;
use atomcode_core::conversation::message::{Message, MessageContent, Role};
use crossterm::event::{KeyCode, KeyModifiers};

use super::{Modal, ModalAction};
use crate::event_loop::{build_status, Buffer, LoopCtx};
use crate::render::{MenuPayload, Renderer, UiLine};
use crate::state::UiState;

/// Summary of one conversation turn, built from the session's messages.
#[derive(Debug, Clone)]
pub struct TurnInfo {
    /// Index of this turn (0-based), used as the branch point.
    pub turn_index: usize,
    /// First 40 chars of the first user message in this turn.
    pub preview: String,
    /// Number of messages in this turn (user + assistant + tool calls/results).
    pub msg_count: usize,
}

/// Build a list of `TurnInfo` from the session's messages.
///
/// A "turn" starts at each `Role::User` message and extends until the
/// next `Role::User` message (or end of messages).
pub fn build_turns(messages: &[Message]) -> Vec<TurnInfo> {
    let mut turns = Vec::new();
    let mut turn_start: Option<usize> = None;

    for (i, msg) in messages.iter().enumerate() {
        if matches!(msg.role, Role::User) {
            // Close previous turn if any
            if let Some(start) = turn_start {
                turns.push(TurnInfo {
                    turn_index: turns.len(),
                    preview: extract_preview(&messages[start]),
                    msg_count: i - start,
                });
            }
            turn_start = Some(i);
        }
    }
    // Close last turn
    if let Some(start) = turn_start {
        turns.push(TurnInfo {
            turn_index: turns.len(),
            preview: extract_preview(&messages[start]),
            msg_count: messages.len() - start,
        });
    }

    turns
}

/// Extract a preview string from a message (first 40 chars of user text).
fn extract_preview(msg: &Message) -> String {
    let text = match &msg.content {
        MessageContent::Text(s) => s.clone(),
        MessageContent::AssistantWithToolCalls { text, .. } => {
            text.clone().unwrap_or_default()
        }
        MessageContent::ToolResult(r) => r.output.clone(),
        MessageContent::ToolResultRef(r) => r.summary.clone(),
    };
    if text.chars().count() <= 40 {
        text
    } else {
        let truncated: String = text.chars().take(40).collect();
        format!("{}...", truncated)
    }
}

pub struct TurnPicker {
    /// All turns in the current conversation.
    pub turns: Vec<TurnInfo>,
    /// Index into `turns` for the currently selected item.
    pub selected: usize,
    /// Optional branch name parsed from `/branch <name>`.
    pub name: String,
}

impl TurnPicker {
    pub fn open(turns: Vec<TurnInfo>, name: String) -> Self {
        Self {
            turns,
            selected: 0,
            name,
        }
    }

    pub fn up(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    pub fn down(&mut self) {
        if self.turns.is_empty() {
            self.selected = 0;
            return;
        }
        let max = self.turns.len() - 1;
        if self.selected < max {
            self.selected += 1;
        }
    }

    pub fn chosen_index(&self) -> Option<usize> {
        self.turns.get(self.selected).map(|t| t.turn_index)
    }
}

impl Modal for TurnPicker {
    fn handle_key(
        &mut self,
        code: KeyCode,
        _mods: KeyModifiers,
        buf: &mut Buffer,
        state: &mut UiState,
        ctx: &mut LoopCtx,
        renderer: &mut dyn Renderer,
    ) -> Result<ModalAction> {
        match code {
            KeyCode::Up => {
                self.up();
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Down => {
                self.down();
                self.draw(buf, state, ctx, renderer);
                Ok(ModalAction::Continue)
            }
            KeyCode::Enter => {
                let Some(turn_index) = self.chosen_index() else {
                    return Ok(ModalAction::Continue);
                };
                ctx.agent
                    .cmd_tx
                    .send(AgentCommand::BranchSession {
                        name: self.name.clone(),
                        turn_index,
                    })
                    .ok();
                Ok(ModalAction::Close)
            }
            KeyCode::Esc => Ok(ModalAction::Close),
            _ => Ok(ModalAction::Continue),
        }
    }

    fn draw(&self, buf: &Buffer, state: &UiState, ctx: &LoopCtx, renderer: &mut dyn Renderer) {
        let payload = build_menu_payload(self);
        renderer.render(UiLine::InputPrompt {
            buf: buf.text.clone(),
            cursor_byte: buf.cursor,
            menu: Some(payload),
            status: build_status(state, ctx),
        });
        renderer.flush();
    }
}

fn build_menu_payload(p: &TurnPicker) -> MenuPayload {
    let items: Vec<(String, String)> = p
        .turns
        .iter()
        .map(|t| {
            let name = format!("Turn {}: {}", t.turn_index + 1, t.preview);
            let desc = format!("{} msgs", t.msg_count);
            (name, desc)
        })
        .collect();
    MenuPayload {
        items,
        selected: p.selected,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atomcode_core::conversation::message::Role;

    fn user_msg(text: &str) -> Message {
        Message::new(Role::User, text)
    }

    fn assistant_msg(text: &str) -> Message {
        Message::new(Role::Assistant, text)
    }

    #[test]
    fn build_turns_empty() {
        let turns = build_turns(&[]);
        assert!(turns.is_empty());
    }

    #[test]
    fn build_turns_single_turn() {
        let msgs = vec![user_msg("hello"), assistant_msg("hi there")];
        let turns = build_turns(&msgs);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].turn_index, 0);
        assert_eq!(turns[0].preview, "hello");
        assert_eq!(turns[0].msg_count, 2);
    }

    #[test]
    fn build_turns_multiple_turns() {
        let msgs = vec![
            user_msg("task 1"),
            assistant_msg("done 1"),
            user_msg("task 2"),
            assistant_msg("done 2"),
        ];
        let turns = build_turns(&msgs);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].preview, "task 1");
        assert_eq!(turns[0].msg_count, 2);
        assert_eq!(turns[1].preview, "task 2");
        assert_eq!(turns[1].msg_count, 2);
    }

    #[test]
    fn extract_preview_truncates_long_text() {
        let long_text = "a".repeat(60);
        let msg = user_msg(&long_text);
        let preview = extract_preview(&msg);
        assert_eq!(preview.len(), 43); // 40 + "..."
        assert!(preview.ends_with("..."));
    }

    #[test]
    fn extract_preview_keeps_short_text() {
        let msg = user_msg("hello");
        let preview = extract_preview(&msg);
        assert_eq!(preview, "hello");
    }

    #[test]
    fn up_stays_at_zero() {
        let mut picker = TurnPicker::open(
            vec![
                TurnInfo { turn_index: 0, preview: "a".into(), msg_count: 2 },
                TurnInfo { turn_index: 1, preview: "b".into(), msg_count: 2 },
            ],
            String::new(),
        );
        picker.up();
        assert_eq!(picker.selected, 0);
    }

    #[test]
    fn down_stays_at_max() {
        let mut picker = TurnPicker::open(
            vec![
                TurnInfo { turn_index: 0, preview: "a".into(), msg_count: 2 },
                TurnInfo { turn_index: 1, preview: "b".into(), msg_count: 2 },
            ],
            String::new(),
        );
        picker.down();
        picker.down();
        assert_eq!(picker.selected, 1);
    }

    #[test]
    fn chosen_index_returns_correct_turn() {
        let picker = TurnPicker::open(
            vec![
                TurnInfo { turn_index: 0, preview: "a".into(), msg_count: 2 },
                TurnInfo { turn_index: 1, preview: "b".into(), msg_count: 3 },
            ],
            String::new(),
        );
        // selected defaults to 0
        assert_eq!(picker.chosen_index(), Some(0));
    }
}
