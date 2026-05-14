//! Pure helper functions used by the ACP server.
//!
//! Kept free of `AcpServer` to keep the dispatch logic small and to make
//! the helpers easy to unit-test.

use crate::agent::AgentEvent;
use crate::config::Config;

use super::protocol::*;
use super::state::{
    ACCEPT_EDITS_MODE_ID, AUTO_MODE_ID, BYPASS_MODE_ID, DEFAULT_MODE_ID, LEGACY_CODE_MODE_ID,
    PLAN_MODE_ID,
};

pub(super) fn event_debug_name(event: &AgentEvent) -> &'static str {
    match event {
        AgentEvent::TextDelta(_) => "TextDelta",
        AgentEvent::ReasoningDelta(_) => "ReasoningDelta",
        AgentEvent::ToolCallStarted { .. } => "ToolCallStarted",
        AgentEvent::ToolOutputChunk { .. } => "ToolOutputChunk",
        AgentEvent::ToolCallResult { .. } => "ToolCallResult",
        AgentEvent::ToolCallStreaming { .. } => "ToolCallStreaming",
        AgentEvent::ApprovalNeeded { .. } => "ApprovalNeeded",
        AgentEvent::TurnComplete { .. } => "TurnComplete",
        AgentEvent::TurnCancelled { .. } => "TurnCancelled",
        AgentEvent::Error(_) => "Error",
        AgentEvent::BackgroundComplete { .. } => "BackgroundComplete",
        AgentEvent::TokenUsage(_) => "TokenUsage",
        AgentEvent::PhaseChange(_) => "PhaseChange",
        AgentEvent::SubAgentProgress { .. } => "SubAgentProgress",
        AgentEvent::WorkingDirChanged(_) => "WorkingDirChanged",
        AgentEvent::ContextStats { .. } => "ContextStats",
    }
}

pub(super) fn prompt_block_to_text(block: &ContentBlock) -> Option<String> {
    match block {
        ContentBlock::Text { text } => Some(text.clone()),
        ContentBlock::ResourceLink {
            uri,
            name,
            title,
            description,
            ..
        } => {
            let label = title.as_deref().unwrap_or(name);
            let mut text = format!("[context: {label}]\n{uri}");
            if let Some(description) = description {
                text.push_str(&format!("\n{description}"));
            }
            Some(text)
        }
        ContentBlock::Resource { resource } => match resource {
            EmbeddedResource::Text { uri, text, .. } => Some(format!("[context: {uri}]\n{text}")),
            EmbeddedResource::Blob { uri, mime_type, .. } => {
                Some(format!("[context: {uri}]\n(binary resource: {mime_type})"))
            }
        },
        ContentBlock::Image { uri, url, .. } => uri
            .as_ref()
            .or(url.as_ref())
            .map(|image_uri| format!("[image: {image_uri}]")),
    }
}

pub(super) fn generate_session_title(user_text: &str) -> String {
    let trimmed = user_text.trim();
    let first_line = trimmed.lines().next().unwrap_or(trimmed);
    let chars: Vec<char> = first_line.chars().collect();
    if chars.len() <= 30 {
        first_line.to_owned()
    } else {
        chars[..27].iter().collect::<String>() + "..."
    }
}

pub(super) fn normalize_mode_id(mode_id: &str) -> Result<&'static str, AcpError> {
    match mode_id {
        DEFAULT_MODE_ID | LEGACY_CODE_MODE_ID => Ok(DEFAULT_MODE_ID),
        PLAN_MODE_ID => Ok(PLAN_MODE_ID),
        AUTO_MODE_ID => Ok(AUTO_MODE_ID),
        ACCEPT_EDITS_MODE_ID => Ok(ACCEPT_EDITS_MODE_ID),
        BYPASS_MODE_ID => Ok(BYPASS_MODE_ID),
        other => Err(AcpError::Protocol(format!("unknown mode: {other}"))),
    }
}

pub(super) fn build_modes(current_mode_id: &str) -> Modes {
    let current_mode_id = normalize_mode_id(current_mode_id).unwrap_or(DEFAULT_MODE_ID);

    Modes {
        available_modes: vec![
            Mode {
                id: DEFAULT_MODE_ID.into(),
                name: "Default".into(),
                description: Some("Normal coding mode — read, write, and execute.".into()),
            },
            Mode {
                id: PLAN_MODE_ID.into(),
                name: "Plan".into(),
                description: Some(
                    "Read-only exploration mode — no file edits or commands.".into(),
                ),
            },
            Mode {
                id: AUTO_MODE_ID.into(),
                name: "Auto".into(),
                description: Some("Autonomous mode — all tool calls auto-approved.".into()),
            },
            Mode {
                id: ACCEPT_EDITS_MODE_ID.into(),
                name: "Accept Edits".into(),
                description: Some(
                    "File edits auto-approved, other tools require confirmation.".into(),
                ),
            },
            Mode {
                id: BYPASS_MODE_ID.into(),
                name: "Bypass Permissions".into(),
                description: Some(
                    "All tool calls auto-approved — no permission prompts.".into(),
                ),
            },
        ],
        current_mode_id: current_mode_id.into(),
    }
}

/// Parse `/command args...` or `//command args...` from user input.
/// Happy uses `//` prefix for agent commands (vs `/` for client commands).
pub(super) fn parse_slash_command(text: &str) -> Option<(String, String)> {
    let trimmed = text.trim();
    if !trimmed.starts_with('/') {
        return None;
    }
    let stripped = trimmed.trim_start_matches('/');
    if stripped.is_empty() {
        return None;
    }
    // Reject file paths: if the first segment looks like a directory.
    let first_char = stripped.chars().next()?;
    if first_char.is_uppercase()
        || stripped.starts_with("tmp/")
        || stripped.starts_with("var/")
        || stripped.starts_with("home/")
        || stripped.starts_with("etc/")
        || stripped.starts_with("opt/")
    {
        return None;
    }
    let (cmd, args) = match stripped.find(|c: char| c.is_whitespace()) {
        Some(pos) => (&stripped[..pos], stripped[pos..].trim()),
        None => (stripped, ""),
    };
    if cmd.is_empty()
        || !cmd
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ':')
    {
        return None;
    }
    Some((cmd.to_owned(), args.to_owned()))
}

pub(super) fn build_config_options(config: &Config, current_mode_id: &str) -> Vec<ConfigOption> {
    let current_mode_id = normalize_mode_id(current_mode_id).unwrap_or(DEFAULT_MODE_ID);
    let mut model_options = Vec::new();
    let mut current_model = String::new();

    for (name, pc) in &config.providers {
        let display = if name == &config.default_provider {
            current_model = format!("{}/{}", name, pc.model);
            format!("{} (default)", pc.model)
        } else {
            pc.model.clone()
        };
        model_options.push(ConfigSelectOption {
            value: format!("{}/{}", name, pc.model),
            name: display,
            description: Some(format!("Provider: {}", name)),
        });
    }

    if current_model.is_empty() {
        if let Some(opt) = model_options.first() {
            current_model = opt.value.clone();
        }
    }

    vec![
        ConfigOption {
            id: "mode".into(),
            name: "Mode".into(),
            option_type: "select".into(),
            category: Some("mode".into()),
            options: Some(
                build_modes(current_mode_id)
                    .available_modes
                    .into_iter()
                    .map(|mode| ConfigSelectOption {
                        value: mode.id,
                        name: mode.name,
                        description: mode.description,
                    })
                    .collect(),
            ),
            current_value: current_mode_id.into(),
        },
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            option_type: "select".into(),
            category: Some("model".into()),
            options: Some(model_options),
            current_value: current_model,
        },
    ]
}

pub(super) fn build_model_state(config: &Config) -> ModelState {
    let mut models = Vec::new();
    let mut current = String::new();

    for (name, pc) in &config.providers {
        let model_id = format!("{}/{}", name, pc.model);
        if name == &config.default_provider {
            current = model_id.clone();
        }
        models.push(ModelInfo {
            model_id,
            name: pc.model.clone(),
            description: Some(format!("Provider: {}", name)),
        });
    }

    if current.is_empty() {
        if let Some(m) = models.first() {
            current = m.model_id.clone();
        }
    }

    ModelState {
        available_models: models,
        current_model_id: current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> Config {
        toml::from_str(
            r#"
            default_provider = "openai"

            [providers.openai]
            type = "openai"
            api_key = "sk-test"
            model = "gpt-4o"

            [providers.local]
            type = "openai"
            api_key = "local-test"
            model = "mimo-v2.5-pro"
            "#,
        )
        .unwrap()
    }

    #[test]
    fn build_config_options_includes_mode_selector() {
        let options = build_config_options(&test_config(), "default");
        assert!(options.iter().any(|option| {
            option.id == "mode"
                && option.category.as_deref() == Some("mode")
                && option.current_value == "default"
        }));
    }

    #[test]
    fn build_modes_uses_happy_default_mode_id() {
        let modes = build_modes("default");
        let ids = modes
            .available_modes
            .iter()
            .map(|mode| mode.id.as_str())
            .collect::<Vec<_>>();

        assert_eq!(modes.current_mode_id, "default");
        assert_eq!(
            ids,
            vec!["default", "plan", "auto", "accept-edits", "bypass-permissions"]
        );
    }

    #[test]
    fn normalize_mode_id_accepts_extended_modes() {
        assert_eq!(normalize_mode_id("auto").unwrap(), "auto");
        assert_eq!(normalize_mode_id("accept-edits").unwrap(), "accept-edits");
        assert_eq!(
            normalize_mode_id("bypass-permissions").unwrap(),
            "bypass-permissions"
        );
        assert!(normalize_mode_id("unknown").is_err());
    }

    #[test]
    fn normalize_mode_id_legacy_code_maps_to_default() {
        assert_eq!(normalize_mode_id("code").unwrap(), "default");
    }

    #[test]
    fn parse_slash_command_basic() {
        let (cmd, args) = parse_slash_command("/compact").unwrap();
        assert_eq!(cmd, "compact");
        assert_eq!(args, "");
    }

    #[test]
    fn parse_slash_command_with_args() {
        let (cmd, args) = parse_slash_command("/remember hello world").unwrap();
        assert_eq!(cmd, "remember");
        assert_eq!(args, "hello world");
    }

    #[test]
    fn parse_slash_command_double_slash() {
        let (cmd, args) = parse_slash_command("//cost").unwrap();
        assert_eq!(cmd, "cost");
        assert_eq!(args, "");
    }

    #[test]
    fn parse_slash_command_rejects_paths() {
        assert!(parse_slash_command("/Users/me/file.txt").is_none());
        assert!(parse_slash_command("/tmp/test").is_none());
    }

    #[test]
    fn parse_slash_command_rejects_non_slash() {
        assert!(parse_slash_command("hello world").is_none());
    }
}
