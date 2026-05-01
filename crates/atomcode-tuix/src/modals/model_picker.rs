// crates/atomcode-tuix/src/modals/model_picker.rs
//
// `/model` modal — provider list picker with optional sub-model selection.
//
// First level shows providers alphabetically with the current default first.
// If the chosen provider has multiple `models` entries, a second level shows
// available sub-models. Up/Down navigates, Enter selects, Esc goes back
// (or cancels at the top level). Renders as a MenuPayload above the input box.

use anyhow::Result;
use atomcode_core::config::Config;
use crossterm::event::{KeyCode, KeyModifiers};

use super::{Modal, ModalAction};
use crate::event_loop::{build_status, save_and_reload, Buffer, LoopCtx};
use crate::render::{MenuPayload, Renderer, UiLine};
use crate::state::UiState;

enum PickerLevel {
    Provider,
    SubModel {
        provider: String,
        models: Vec<(String, String)>, // (model_name, display)
    },
}

pub struct ModelPicker {
    providers: Vec<String>,
    selected: usize,
    sub_selected: usize,
    level: PickerLevel,
}

impl ModelPicker {
    pub fn open(config: &Config) -> Self {
        let mut providers: Vec<String> = config.providers.keys().cloned().collect();
        providers.sort();
        // Put the current default at top for quick re-confirmation.
        let cur = config.default_provider.clone();
        if let Some(idx) = providers.iter().position(|p| *p == cur) {
            providers.swap(0, idx);
        }
        Self {
            providers,
            selected: 0,
            sub_selected: 0,
            level: PickerLevel::Provider,
        }
    }

    fn apply_switch(
        &self,
        provider: &str,
        model: &str,
        display: &str,
        ctx: &mut LoopCtx,
        renderer: &mut dyn Renderer,
    ) -> Result<ModalAction> {
        ctx.config.default_provider = provider.to_string();
        // Update the provider's active model so resolve_model() picks it up.
        if let Some(cfg) = ctx.config.providers.get_mut(provider) {
            cfg.model = model.to_string();
        }
        ctx.model_name = display.to_string();
        save_and_reload(ctx, renderer);
        if let Ok(mut g) = ctx.monitor_warning.lock() {
            *g = None;
        }
        if crate::event_loop::monitor::is_codingplan_provider(provider) {
            ctx.monitor_last_check_at = Some(std::time::Instant::now());
            crate::event_loop::monitor::spawn_check(
                ctx.config.clone(),
                ctx.model_name.clone(),
                ctx.monitor_warning.clone(),
                ctx.wake_tx.clone(),
            );
        }
        renderer.render(UiLine::CommandOutput(format!(
            "  Switched to {} · {}\n",
            provider, display
        )));
        renderer.flush();
        Ok(ModalAction::Close)
    }

    /// Build sub-model entries for a provider. Returns `None` when the provider
    /// has no `models` list or the list has 0 or 1 entry (no choice needed).
    fn sub_model_entries(config: &Config, provider: &str) -> Option<Vec<(String, String)>> {
        let p = config.providers.get(provider)?;
        let models = p.models.as_ref()?;
        if models.len() <= 1 {
            return None;
        }
        let cur = p.model.clone();
        // Sort alphabetically with current at top.
        let mut entries: Vec<_> = models
            .iter()
            .map(|m| {
                let display = if m.context_window > 0 {
                    format!("{} · {}K ctx", m.name, m.context_window / 1024)
                } else {
                    m.name.clone()
                };
                (m.name.clone(), display)
            })
            .collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        if let Some(idx) = entries.iter().position(|(name, _)| *name == cur) {
            entries.swap(0, idx);
        }
        Some(entries)
    }
}

impl Modal for ModelPicker {
    fn handle_key(
        &mut self,
        code: KeyCode,
        _mods: KeyModifiers,
        buf: &mut Buffer,
        state: &mut UiState,
        ctx: &mut LoopCtx,
        renderer: &mut dyn Renderer,
    ) -> Result<ModalAction> {
        match &self.level {
            PickerLevel::Provider => match code {
                KeyCode::Up => {
                    self.selected = self.selected.saturating_sub(1);
                    self.draw(buf, state, ctx, renderer);
                    Ok(ModalAction::Continue)
                }
                KeyCode::Down => {
                    let max = self.providers.len().saturating_sub(1);
                    if self.selected < max {
                        self.selected += 1;
                    }
                    self.draw(buf, state, ctx, renderer);
                    Ok(ModalAction::Continue)
                }
                KeyCode::Enter => {
                    let chosen = self.providers[self.selected].clone();
                    // Check if this provider has multiple sub-models to pick from.
                    if let Some(models) = Self::sub_model_entries(&ctx.config, &chosen) {
                        self.sub_selected = 0;
                        self.level = PickerLevel::SubModel {
                            provider: chosen,
                            models,
                        };
                        self.draw(buf, state, ctx, renderer);
                        Ok(ModalAction::Continue)
                    } else {
                        // No sub-models — direct switch as before.
                        let display = ctx
                            .config
                            .providers
                            .get(&chosen)
                            .map(|p| p.model.clone())
                            .unwrap_or_else(|| chosen.clone());
                        self.apply_switch(&chosen, &display, &display, ctx, renderer)
                    }
                }
                KeyCode::Esc => Ok(ModalAction::Close),
                _ => Ok(ModalAction::Continue),
            },
            PickerLevel::SubModel {
                ref provider,
                ref models,
            } => match code {
                KeyCode::Up => {
                    self.sub_selected = self.sub_selected.saturating_sub(1);
                    self.draw(buf, state, ctx, renderer);
                    Ok(ModalAction::Continue)
                }
                KeyCode::Down => {
                    let max = models.len().saturating_sub(1);
                    if self.sub_selected < max {
                        self.sub_selected += 1;
                    }
                    self.draw(buf, state, ctx, renderer);
                    Ok(ModalAction::Continue)
                }
                KeyCode::Enter => {
                    let (model_name, display) = &models[self.sub_selected];
                    self.apply_switch(provider, model_name, display, ctx, renderer)
                }
                KeyCode::Esc => {
                    // Go back to provider level.
                    self.level = PickerLevel::Provider;
                    self.draw(buf, state, ctx, renderer);
                    Ok(ModalAction::Continue)
                }
                _ => Ok(ModalAction::Continue),
            },
        }
    }

    fn draw(&self, buf: &Buffer, state: &UiState, ctx: &LoopCtx, renderer: &mut dyn Renderer) {
        let payload = match &self.level {
            PickerLevel::Provider => {
                let items: Vec<(String, String)> = self
                    .providers
                    .iter()
                    .map(|name| {
                        let desc = ctx
                            .config
                            .providers
                            .get(name)
                            .map(|c| format!("{} · {}", c.provider_type, c.model))
                            .unwrap_or_default();
                        (name.clone(), desc)
                    })
                    .collect();
                MenuPayload {
                    items,
                    selected: self.selected,
                }
            }
            PickerLevel::SubModel { ref models, .. } => {
                let items: Vec<(String, String)> = models
                    .iter()
                    .map(|(name, display)| (name.clone(), display.clone()))
                    .collect();
                MenuPayload {
                    items,
                    selected: self.sub_selected,
                }
            }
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
