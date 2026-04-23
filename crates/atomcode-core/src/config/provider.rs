use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    #[serde(rename = "type")]
    pub provider_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// Deprecated: use `models` instead (takes first entry).
    /// Kept for backward compat — single `model = "..."` in toml reads here.
    pub model: String,
    /// Multiple models supported by this provider.
    /// First model is the default. TOML example: `models = ["gpt-4o", "gpt-4o-mini"]`.
    /// When set, overrides `model` field for the provider selection logic.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    pub base_url: Option<String>,
    pub system_prompt: Option<String>,
    /// Override User-Agent for this provider (useful when the upstream blocks generic UAs).
    /// Defaults to `atomcode/<version>` if not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Maximum tokens to use for context (system prompt + messages).
    /// The windowing algorithm fits messages within this budget,
    /// condensing old tool results to save space.
    /// Defaults vary by provider type; use `default_context_window_for` after deserialization.
    #[serde(default = "default_context_window")]
    pub context_window: usize,
    /// Maximum tokens the model can output per response.
    /// Larger values allow batching multiple write_file calls in one turn.
    /// If not set, defaults to context_window / 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<usize>,
    /// If true, this provider was added at runtime (e.g. OAuth /login)
    /// and should NOT be persisted to config.toml on save.
    #[serde(skip)]
    pub ephemeral: bool,
    /// Runtime override for the active model. Set by `create_provider` when
    /// `default_model` specifies "provider/model". Not persisted.
    #[serde(skip)]
    pub selected_model: Option<String>,
}

fn default_context_window() -> usize {
    128000
}

pub fn default_context_window_for(provider_type: &str) -> usize {
    match provider_type {
        "ollama" => 8000,
        _ => 128000,
    }
}

impl ProviderConfig {
    /// Returns the active model for this provider.
    /// Priority: `selected_model` (runtime override) > `models[0]` > `model` (legacy).
    pub fn model(&self) -> &str {
        self.selected_model.as_deref()
            .or_else(|| self.models.first().map(|s| s.as_str()))
            .unwrap_or(&self.model)
    }
}