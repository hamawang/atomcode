// crates/atomcode-tuix/src/input/vim.rs
//
// Vim-style modal key handling. When the `[keybindings] preset = "vim"`
// config is active, the event loop routes keystrokes through `VimState`
// instead of the default Emacs-style `key_action::classify`.
//
// Modes:
//   Normal — movement, deletion, mode-switch keys. Non-editing.
//   Insert — passthrough to the buffer, like Emacs mode but with Esc→Normal.

use crossterm::event::{KeyCode, KeyModifiers};

use super::key_action::Action;

/// Which mode the Vim state machine is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VimMode {
    Normal,
    Insert,
}

impl VimMode {
    /// Human-readable label for the status bar indicator.
    pub fn label(&self) -> &'static str {
        match self {
            VimMode::Normal => "NORMAL",
            VimMode::Insert => "INSERT",
        }
    }
}

/// Vim modal state machine. Owns the current mode and classifies
/// each keystroke into an `Action` (the same enum used by the
/// Emacs-style `classify`).
pub struct VimState {
    pub mode: VimMode,
}

impl VimState {
    pub fn new() -> Self {
        Self {
            mode: VimMode::Normal,
        }
    }

    /// Map a keystroke to an `Action`, potentially switching modes
    /// as a side effect.
    pub fn classify(&mut self, code: KeyCode, modifiers: KeyModifiers) -> Action {
        match self.mode {
            VimMode::Normal => self.classify_normal(code, modifiers),
            VimMode::Insert => self.classify_insert(code, modifiers),
        }
    }

    fn classify_normal(&mut self, code: KeyCode, modifiers: KeyModifiers) -> Action {
        let ctrl = modifiers.contains(KeyModifiers::CONTROL);
        match (code, ctrl) {
            // Ctrl+C is the universal escape hatch in both modes.
            (KeyCode::Char('c'), true) => Action::Cancel,
            // ── Enter insert mode ──
            (KeyCode::Char('i'), false) => {
                self.mode = VimMode::Insert;
                Action::NoOp
            }
            (KeyCode::Char('a'), false) => {
                self.mode = VimMode::Insert;
                Action::CursorRight
            }
            (KeyCode::Char('I'), false) => {
                self.mode = VimMode::Insert;
                Action::LineStart
            }
            (KeyCode::Char('A'), false) => {
                self.mode = VimMode::Insert;
                Action::LineEnd
            }
            (KeyCode::Char('o'), false) => {
                self.mode = VimMode::Insert;
                Action::InsertNewline
            }
            // ── Navigation ──
            (KeyCode::Char('h'), false) | (KeyCode::Left, _) => Action::CursorLeft,
            (KeyCode::Char('l'), false) | (KeyCode::Right, _) => Action::CursorRight,
            (KeyCode::Char('k'), false) | (KeyCode::Up, _) => Action::HistoryPrev,
            (KeyCode::Char('j'), false) | (KeyCode::Down, _) => Action::HistoryNext,
            (KeyCode::Char('0'), false) | (KeyCode::Home, _) => Action::LineStart,
            (KeyCode::Char('$'), false) | (KeyCode::End, _) => Action::LineEnd,
            // ── Editing ──
            (KeyCode::Char('x'), false) => Action::DeleteForward,
            // Simplified: single `d` clears line (real Vim uses `dd`).
            (KeyCode::Char('d'), false) => Action::ClearLine,
            // ── Slash commands — typing `/` enters insert mode so the
            // user can compose a slash command naturally. ──
            (KeyCode::Char('/'), false) => {
                self.mode = VimMode::Insert;
                Action::Insert('/')
            }
            _ => Action::NoOp,
        }
    }

    fn classify_insert(&mut self, code: KeyCode, modifiers: KeyModifiers) -> Action {
        let ctrl = modifiers.contains(KeyModifiers::CONTROL);
        let shift = modifiers.contains(KeyModifiers::SHIFT);
        let alt = modifiers.contains(KeyModifiers::ALT);
        match (code, ctrl) {
            // Esc returns to Normal mode.
            (KeyCode::Esc, _) => {
                self.mode = VimMode::Normal;
                Action::NoOp
            }
            // Enter semantics: plain → Submit, with modifier → newline.
            (KeyCode::Enter, c) if c || shift || alt => Action::InsertNewline,
            (KeyCode::Enter, _) => Action::Submit,
            // Ctrl shortcuts (same as Emacs mode).
            (KeyCode::Char('c'), true) => Action::Cancel,
            (KeyCode::Char('u'), true) => Action::ClearLine,
            (KeyCode::Char('w'), true) => Action::DeleteWordBackward,
            (KeyCode::Char('k'), true) => Action::DeleteToEnd,
            (KeyCode::Char('a'), true) => Action::LineStart,
            (KeyCode::Char('e'), true) => Action::LineEnd,
            (KeyCode::Char('h'), true) => Action::Backspace,
            // Plain character insertion.
            (KeyCode::Char(c), false) => Action::Insert(c),
            // Tab, arrows, backspace, delete.
            (KeyCode::Tab, _) => Action::Complete,
            (KeyCode::Left, _) => Action::CursorLeft,
            (KeyCode::Right, _) => Action::CursorRight,
            (KeyCode::Up, _) => Action::HistoryPrev,
            (KeyCode::Down, _) => Action::HistoryNext,
            (KeyCode::Backspace, _) => Action::Backspace,
            (KeyCode::Delete, _) => Action::DeleteForward,
            _ => Action::NoOp,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};

    #[test]
    fn starts_normal() {
        let vim = VimState::new();
        assert_eq!(vim.mode, VimMode::Normal);
    }

    #[test]
    fn i_enters_insert() {
        let mut vim = VimState::new();
        let action = vim.classify(KeyCode::Char('i'), KeyModifiers::NONE);
        assert_eq!(action, Action::NoOp);
        assert_eq!(vim.mode, VimMode::Insert);
    }

    #[test]
    fn esc_returns_normal() {
        let mut vim = VimState::new();
        vim.mode = VimMode::Insert;
        let action = vim.classify(KeyCode::Esc, KeyModifiers::NONE);
        assert_eq!(action, Action::NoOp);
        assert_eq!(vim.mode, VimMode::Normal);
    }

    #[test]
    fn insert_enter_submits() {
        let mut vim = VimState::new();
        vim.mode = VimMode::Insert;
        assert_eq!(
            vim.classify(KeyCode::Enter, KeyModifiers::NONE),
            Action::Submit
        );
    }

    #[test]
    fn normal_hjkl() {
        let mut vim = VimState::new();
        assert_eq!(
            vim.classify(KeyCode::Char('h'), KeyModifiers::NONE),
            Action::CursorLeft
        );
        assert_eq!(
            vim.classify(KeyCode::Char('j'), KeyModifiers::NONE),
            Action::HistoryNext
        );
        assert_eq!(
            vim.classify(KeyCode::Char('k'), KeyModifiers::NONE),
            Action::HistoryPrev
        );
        assert_eq!(
            vim.classify(KeyCode::Char('l'), KeyModifiers::NONE),
            Action::CursorRight
        );
    }

    #[test]
    fn slash_enters_insert() {
        let mut vim = VimState::new();
        let action = vim.classify(KeyCode::Char('/'), KeyModifiers::NONE);
        assert_eq!(action, Action::Insert('/'));
        assert_eq!(vim.mode, VimMode::Insert);
    }

    #[test]
    fn ctrl_c_both_modes() {
        // Normal mode
        let mut vim = VimState::new();
        assert_eq!(
            vim.classify(KeyCode::Char('c'), KeyModifiers::CONTROL),
            Action::Cancel
        );
        // Insert mode
        vim.mode = VimMode::Insert;
        assert_eq!(
            vim.classify(KeyCode::Char('c'), KeyModifiers::CONTROL),
            Action::Cancel
        );
    }

    #[test]
    fn mode_labels() {
        assert_eq!(VimMode::Normal.label(), "NORMAL");
        assert_eq!(VimMode::Insert.label(), "INSERT");
    }
}
