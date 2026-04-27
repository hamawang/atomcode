// crates/atomcode-tuix/src/input/keybinding.rs
//
// Keybinding configuration: maps user-defined action names to the
// `Action` enum used by the event loop. The config struct mirrors
// the TOML `[keybindings]` section in atomcode-core; this module
// lives in tuix because it depends on `Action` (which is tuix-local).

use std::collections::HashMap;

use super::key_action::Action;

/// Runtime keybinding configuration. Constructed from the core
/// `Config::keybindings` fields forwarded at startup.
#[derive(Debug, Clone)]
pub struct KeybindingConfig {
    pub preset: String,
    pub custom: HashMap<String, String>,
}

impl Default for KeybindingConfig {
    fn default() -> Self {
        Self {
            preset: "emacs".into(),
            custom: HashMap::new(),
        }
    }
}

impl KeybindingConfig {
    /// True when the user selected the Vim preset.
    pub fn is_vim(&self) -> bool {
        self.preset == "vim"
    }
}

/// Resolve a human-readable action name to its `Action` variant.
/// Names are lower_snake_case and intentionally lenient — multiple
/// aliases map to the same variant so users don't have to memorise
/// one exact spelling.
pub fn action_from_name(name: &str) -> Option<Action> {
    match name {
        "submit" => Some(Action::Submit),
        "newline" | "insert_newline" => Some(Action::InsertNewline),
        "cancel" => Some(Action::Cancel),
        "clear_line" => Some(Action::ClearLine),
        "delete_word" | "delete_word_backward" => Some(Action::DeleteWordBackward),
        "delete_to_end" => Some(Action::DeleteToEnd),
        "complete" => Some(Action::Complete),
        "cursor_left" => Some(Action::CursorLeft),
        "cursor_right" => Some(Action::CursorRight),
        "line_start" => Some(Action::LineStart),
        "line_end" => Some(Action::LineEnd),
        "history_prev" => Some(Action::HistoryPrev),
        "history_next" => Some(Action::HistoryNext),
        "backspace" => Some(Action::Backspace),
        "delete_forward" => Some(Action::DeleteForward),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_emacs() {
        let cfg = KeybindingConfig::default();
        assert_eq!(cfg.preset, "emacs");
        assert!(!cfg.is_vim());
    }

    #[test]
    fn vim_preset_detected() {
        let cfg = KeybindingConfig {
            preset: "vim".into(),
            custom: HashMap::new(),
        };
        assert!(cfg.is_vim());
    }

    #[test]
    fn action_from_name_roundtrip() {
        // Every documented name should resolve to Some.
        let names = [
            "submit",
            "newline",
            "insert_newline",
            "cancel",
            "clear_line",
            "delete_word",
            "delete_word_backward",
            "delete_to_end",
            "complete",
            "cursor_left",
            "cursor_right",
            "line_start",
            "line_end",
            "history_prev",
            "history_next",
            "backspace",
            "delete_forward",
        ];
        for name in &names {
            assert!(
                action_from_name(name).is_some(),
                "action_from_name({}) should be Some",
                name
            );
        }
        // Unknown name returns None.
        assert!(action_from_name("fly_to_moon").is_none());
    }

    #[test]
    fn config_from_fields() {
        let mut custom = HashMap::new();
        custom.insert("ctrl+x".into(), "cancel".into());
        let cfg = KeybindingConfig {
            preset: "vim".into(),
            custom,
        };
        assert!(cfg.is_vim());
        assert_eq!(cfg.custom.get("ctrl+x").unwrap(), "cancel");
        assert_eq!(
            action_from_name(cfg.custom.get("ctrl+x").unwrap()),
            Some(Action::Cancel)
        );
    }
}
