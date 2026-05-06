// crates/atomcode-tuix/src/modals/rewind_modal.rs
//
// `/rewind` modal — conversation/code rewind picker.
//
// Lists all turns in the current conversation with their first user
// message (truncated) and message count. Up/Down navigates, Enter
// rewinds both conversation and code, 'c' rewinds code only,
// 'd' rewinds dialog (conversation) only, Esc cancels.

use anyhow::Result;
use atomcode_core::agent::AgentCommand;
use crossterm::event::{KeyCode, KeyModifiers};

use super::turn_picker::TurnInfo;
use super::{Modal, ModalAction};
use crate::event_loop::{build_status, Buffer, LoopCtx};
use crate::render::{MenuPayload, Renderer, UiLine};
use crate::state::UiState;

pub struct RewindModal {
    pub turns: Vec<TurnInfo>,
    pub selected: usize,
}

impl RewindModal {
    pub fn open(turns: Vec<TurnInfo>) -> Self {
        Self {
            turns,
            selected: 0,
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

    fn chosen_turn_index(&self) -> usize {
        self.turns
            .get(self.selected)
            .map(|t| t.turn_index)
            .unwrap_or(0)
    }
}

impl Modal for RewindModal {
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
                // Full rewind: both conversation and code.
                let turn_index = self.chosen_turn_index();
                ctx.agent
                    .cmd_tx
                    .send(AgentCommand::BranchSession {
                        name: String::new(),
                        turn_index,
                    })
                    .ok();
                Ok(ModalAction::Close)
            }
            KeyCode::Char('c') => {
                // Code-only rewind: revert code changes, keep conversation.
                let turn_index = self.chosen_turn_index();
                ctx.agent
                    .cmd_tx
                    .send(AgentCommand::RewindCode { turn_index })
                    .ok();
                Ok(ModalAction::Close)
            }
            KeyCode::Char('d') => {
                // Dialog-only rewind: truncate conversation, keep code.
                let turn_index = self.chosen_turn_index();
                ctx.agent
                    .cmd_tx
                    .send(AgentCommand::RewindDialog { turn_index })
                    .ok();
                Ok(ModalAction::Close)
            }
            KeyCode::Esc => Ok(ModalAction::Close),
            _ => Ok(ModalAction::Continue),
        }
    }

    fn draw(&self, buf: &Buffer, state: &UiState, ctx: &LoopCtx, renderer: &mut dyn Renderer) {
        let items: Vec<(String, String)> = self
            .turns
            .iter()
            .map(|t| {
                let name = format!("Turn {}: {}", t.turn_index + 1, t.preview);
                let desc = format!("{} msgs", t.msg_count);
                (name, desc)
            })
            .collect();
        let payload = MenuPayload {
            items,
            selected: self.selected,
        };
        renderer.render(UiLine::InputPrompt {
            buf: buf.text.clone(),
            cursor_byte: buf.cursor,
            menu: Some(payload),
            status: build_status(state, ctx),
        });
        renderer.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atomcode_core::conversation::message::Role;
    use atomcode_core::conversation::message::Message;

    fn user_msg(text: &str) -> Message {
        Message::new(Role::User, text)
    }

    fn assistant_msg(text: &str) -> Message {
        Message::new(Role::Assistant, text)
    }

    #[test]
    fn open_starts_at_zero() {
        let turns = vec![
            TurnInfo { turn_index: 0, preview: "a".into(), msg_count: 2 },
            TurnInfo { turn_index: 1, preview: "b".into(), msg_count: 2 },
        ];
        let modal = RewindModal::open(turns);
        assert_eq!(modal.selected, 0);
    }

    #[test]
    fn up_stays_at_zero() {
        let turns = vec![
            TurnInfo { turn_index: 0, preview: "a".into(), msg_count: 2 },
            TurnInfo { turn_index: 1, preview: "b".into(), msg_count: 2 },
        ];
        let mut modal = RewindModal::open(turns);
        modal.up();
        assert_eq!(modal.selected, 0);
    }

    #[test]
    fn down_moves_within_bounds() {
        let turns = vec![
            TurnInfo { turn_index: 0, preview: "a".into(), msg_count: 2 },
            TurnInfo { turn_index: 1, preview: "b".into(), msg_count: 3 },
        ];
        let mut modal = RewindModal::open(turns);
        modal.down();
        assert_eq!(modal.selected, 1);
        modal.down();
        assert_eq!(modal.selected, 1); // stays at max
    }

    #[test]
    fn chosen_turn_index_returns_correct_value() {
        let turns = vec![
            TurnInfo { turn_index: 0, preview: "a".into(), msg_count: 2 },
            TurnInfo { turn_index: 1, preview: "b".into(), msg_count: 3 },
        ];
        let mut modal = RewindModal::open(turns);
        assert_eq!(modal.chosen_turn_index(), 0);
        modal.down();
        assert_eq!(modal.chosen_turn_index(), 1);
    }

    #[test]
    fn build_turns_reuses_turn_picker() {
        // Verify that the build_turns import from turn_picker works correctly.
        let msgs = vec![user_msg("hello"), assistant_msg("hi"), user_msg("world"), assistant_msg("there")];
        let turns = super::turn_picker::build_turns(&msgs);
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].preview, "hello");
        assert_eq!(turns[1].preview, "world");
    }
}
