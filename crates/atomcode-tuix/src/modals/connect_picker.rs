use anyhow::Result;
use crossterm::event::{KeyCode, KeyModifiers};

use super::{Modal, ModalAction};
use crate::event_loop::{build_status, Buffer, LoopCtx};
use crate::render::{MenuPayload, Renderer, UiLine};
use crate::state::UiState;

pub struct ConnectPicker {
    pub providers: Vec<ConnectProvider>,
    pub selected: usize,
}

pub struct ConnectProvider {
    pub id: String,
    pub display_name: String,
    pub description: String,
    pub connected: bool,
}

impl ConnectPicker {
    pub fn open(ctx: &LoopCtx) -> Self {
        let atomcode_connected = atomcode_core::auth::is_logged_in();
        let codearts_connected = atomcode_core::auth::codearts::is_codearts_logged_in();

        let has_codearts = ctx.config.providers.keys().any(|k| k == "CodeArts" || k.starts_with("CodeArts-"));

        let providers = vec![
            ConnectProvider {
                id: "atomcode".to_string(),
                display_name: "AtomCode".to_string(),
                description: "AtomGit CodingPlan (Claude, Kimi, DeepSeek, Llama, etc.)".to_string(),
                connected: atomcode_connected,
            },
            ConnectProvider {
                id: "CodeArts".to_string(),
                display_name: "CodeArts".to_string(),
                description: "Huawei Cloud CodeArts Snap (GLM-5.1, DeepSeek V3.2, etc.)".to_string(),
                connected: codearts_connected && has_codearts,
            },
        ];
        Self {
            providers,
            selected: 0,
        }
    }

    pub fn up(&mut self) {
        if self.providers.is_empty() { return; }
        self.selected = self.selected.saturating_sub(1);
    }

    pub fn down(&mut self) {
        if self.providers.is_empty() { return; }
        let max = self.providers.len().saturating_sub(1);
        if self.selected < max {
            self.selected += 1;
        }
    }

    pub fn chosen(&self) -> Option<&str> {
        self.providers.get(self.selected).map(|p| p.id.as_str())
    }
}

impl Modal for ConnectPicker {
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
                let chosen = match self.chosen() {
                    Some(p) => p.to_string(),
                    None => return Ok(ModalAction::Close),
                };
                match chosen.as_str() {
                    "atomcode" => {
                        crate::event_loop::commands::run_login_flow(renderer, ctx)?;
                        return Ok(ModalAction::CloseAndOpenModelPicker);
                    }
                    "CodeArts" => {
                        crate::event_loop::commands::run_codearts_connect(renderer, ctx)?;
                        return Ok(ModalAction::CloseAndOpenModelPicker);
                    }
                    _ => {}
                }
                Ok(ModalAction::Close)
            }
            KeyCode::Esc => Ok(ModalAction::Close),
            _ => Ok(ModalAction::Continue),
        }
    }

    fn draw(&self, buf: &Buffer, state: &UiState, ctx: &LoopCtx, renderer: &mut dyn Renderer) {
        let items: Vec<(String, String)> = self
            .providers
            .iter()
            .map(|p| {
                let status = if p.connected { " ●" } else { "" };
                (format!("{}{}", p.display_name, status), p.description.clone())
            })
            .collect();
        let payload = MenuPayload {
            items,
            selected: self.selected,
            kind: crate::render::MenuKind::TwoColumn { row_prefix: "", selected_marker: "▸" },
        };
        renderer.render(UiLine::InputPrompt {
            buf: buf.text.clone(),
            cursor_byte: buf.cursor,
            menu: Some(payload),
            status: build_status(state, ctx),
            attachments: Vec::new(),
        });
        renderer.flush();
    }
}
