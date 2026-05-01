use serde::{Deserialize, Serialize};
use std::fmt;

/// Configuration for a single model within a provider.
///
/// Multiple `ModelConfig`s can be listed under a provider's `models` field
/// to support switching between models without duplicating the provider's
/// base configuration (api_key, base_url, etc.).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelConfig {
    /// Model identifier sent in API requests (e.g. "deepseek-chat", "gpt-4o").
    pub name: String,
    /// Context window size for this model.
    #[serde(default = "default_context_window")]
    pub context_window: usize,
    /// Maximum output tokens for this model.
    /// Overrides the provider-level `max_tokens` when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<usize>,
}

/// Error returned when a model name cannot be resolved against a provider's
/// configured model list.
#[derive(Debug)]
pub struct ModelNotFoundError {
    pub provider: String,
    pub requested: String,
    pub available: String,
}

impl fmt::Display for ModelNotFoundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Model '{}' not found in provider '{}'. Available models: {}",
            self.requested, self.provider, self.available
        )
    }
}

impl std::error::Error for ModelNotFoundError {}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    #[serde(rename = "type")]
    pub provider_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub model: String,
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
    /// Multi-model support.
    ///
    /// When `Some` and non-empty, the provider supports multiple models that
    /// share the same base configuration (api_key, base_url, etc.) but have
    /// different `name`, `context_window`, and `max_tokens`.
    ///
    /// **Backward compatibility**: when `models` is `None` or empty, the
    /// provider behaves exactly as before — reading `model` and `context_window`
    /// from the top-level fields. When `models` is present and non-empty, the
    /// top-level `model`/`context_window`/`max_tokens` are **ignored** in favor
    /// of the per-model config.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<ModelConfig>>,
    /// Kimi K2.5 / K2.6 thinking control — emitted as `thinking.type`
    /// in the request body. `"enabled"` | `"disabled"`. K2-thinking is
    /// always on and ignores this. Unset = don't forward the field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_type: Option<String>,
    /// Kimi K2.6 Preserved Thinking — emitted as `thinking.keep` in the
    /// request body. `"all"` to have the server reprocess historical
    /// reasoning_content (more expensive). Unset = default behavior.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_keep: Option<String>,
    /// Override the history-echo policy for `reasoning_content` on
    /// historical assistant tool_call messages. `"include"` = always echo
    /// the stored reasoning back (required by Moonshot Kimi K2 thinking,
    /// DeepSeek V4 thinking mode); `"exclude"` = never echo (required by
    /// DeepSeek V3 R1, safe default for plain OpenAI). Unset = use the
    /// built-in auto-detect heuristic based on model name / base_url.
    /// Lets users work around new provider quirks without a code change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_history: Option<String>,
    /// Whether extended thinking is enabled for this provider.
    /// For Claude: sends `thinking.type = "enabled"` in request body.
    /// Default: not set (thinking disabled).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_enabled: Option<bool>,
    /// Maximum tokens allocated to the thinking phase.
    /// Claude: sent as `thinking.budget_tokens`.
    /// Default: 10000 when thinking is enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking_budget: Option<u32>,
    /// Skip TLS certificate verification for this provider.
    /// Useful for self-signed certificates in enterprise/internal environments.
    /// Default: false (TLS verification enabled).
    /// WARNING: Setting this to true reduces security by accepting any certificate.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_tls_verify: bool,
    /// If true, this provider was added at runtime (e.g. OAuth /login)
    /// and should NOT be persisted to config.toml on save.
    #[serde(skip)]
    pub ephemeral: bool,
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

// ── Multi-model helpers on ProviderConfig ──────────────────────────

impl ProviderConfig {
    /// Return the effective `context_window` for the currently-active model.
    ///
    /// * If `self.models` is `Some` and non-empty, resolves by `self.model`.
    /// * Otherwise returns `self.context_window`.
    pub fn effective_context_window(&self) -> usize {
        self.resolve_model()
            .map(|m| m.context_window)
            .unwrap_or(self.context_window)
    }

    /// Return the effective `max_tokens` for the currently-active model.
    ///
    /// * If `self.models` is `Some` and non-empty, resolves by `self.model`.
    /// * Falls back to `self.max_tokens`, then `None`.
    pub fn effective_max_tokens(&self) -> Option<usize> {
        self.resolve_model()
            .and_then(|m| m.max_tokens)
            .or(self.max_tokens)
    }

    /// Return a list of all configured model names.
    ///
    /// * When `models` is `Some` and non-empty, returns the names from the list.
    /// * Otherwise returns a single-element slice containing `self.model`.
    pub fn model_names(&self) -> Vec<&str> {
        if let Some(ref models) = self.models {
            if !models.is_empty() {
                return models.iter().map(|m| m.name.as_str()).collect();
            }
        }
        vec![self.model.as_str()]
    }

    /// Resolve the `ModelConfig` whose `name` matches `self.model`.
    ///
    /// Returns `None` when `self.models` is `None`, empty, or the name is not
    /// found — callers fall back to the top-level fields.
    pub(crate) fn resolve_model(&self) -> Option<&ModelConfig> {
        let models = self.models.as_ref()?;
        if models.is_empty() {
            return None;
        }
        models.iter().find(|m| m.name == self.model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinking_fields_default_to_none() {
        let toml_str = r#"
            type = "claude"
            model = "claude-sonnet-4"
            base_url = "https://api.anthropic.com"
            context_window = 128000
        "#;
        let cfg: ProviderConfig = toml::from_str(toml_str).expect("parse");
        assert!(cfg.thinking_enabled.is_none());
        assert!(cfg.thinking_budget.is_none());
    }

    #[test]
    fn thinking_fields_parse_correctly() {
        let toml_str = r#"
            type = "claude"
            model = "claude-sonnet-4"
            base_url = "https://api.anthropic.com"
            context_window = 128000
            thinking_enabled = true
            thinking_budget = 20000
        "#;
        let cfg: ProviderConfig = toml::from_str(toml_str).expect("parse");
        assert_eq!(cfg.thinking_enabled, Some(true));
        assert_eq!(cfg.thinking_budget, Some(20000));
    }

    #[test]
    fn skip_tls_verify_defaults_to_false() {
        let toml_str = r#"
            type = "openai"
            model = "gpt-4o"
            api_key = "sk-test"
        "#;
        let cfg: ProviderConfig = toml::from_str(toml_str).expect("parse");
        assert!(!cfg.skip_tls_verify, "skip_tls_verify should default to false");
    }

    #[test]
    fn skip_tls_verify_can_be_set_true() {
        let toml_str = r#"
            type = "openai"
            model = "gpt-4o"
            api_key = "sk-test"
            base_url = "https://self-signed.example.com/v1"
            skip_tls_verify = true
        "#;
        let cfg: ProviderConfig = toml::from_str(toml_str).expect("parse");
        assert!(cfg.skip_tls_verify, "skip_tls_verify should be true");
    }

    #[test]
    fn skip_tls_verify_not_serialized_when_false() {
        let cfg = ProviderConfig {
            provider_type: "openai".into(),
            api_key: Some("sk-test".into()),
            model: "gpt-4o".into(),
            base_url: None,
            system_prompt: None,
            user_agent: None,
            context_window: 128000,
            max_tokens: None,
            models: None,
            thinking_type: None,
            thinking_keep: None,
            reasoning_history: None,
            thinking_enabled: None,
            thinking_budget: None,
            skip_tls_verify: false,
            ephemeral: false,
        };
        let serialized = toml::to_string(&cfg).expect("serialize");
        assert!(
            !serialized.contains("skip_tls_verify"),
            "skip_tls_verify should not be serialized when false"
        );
    }

    #[test]
    fn skip_tls_verify_serialized_when_true() {
        let cfg = ProviderConfig {
            provider_type: "openai".into(),
            api_key: Some("sk-test".into()),
            model: "gpt-4o".into(),
            base_url: Some("https://self-signed.example.com/v1".into()),
            system_prompt: None,
            user_agent: None,
            context_window: 128000,
            max_tokens: None,
            models: None,
            thinking_type: None,
            thinking_keep: None,
            reasoning_history: None,
            thinking_enabled: None,
            thinking_budget: None,
            skip_tls_verify: true,
            ephemeral: false,
        };
        let serialized = toml::to_string(&cfg).expect("serialize");
        assert!(
            serialized.contains("skip_tls_verify = true"),
            "skip_tls_verify should be serialized when true"
        );
    }
}
