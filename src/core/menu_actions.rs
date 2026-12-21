//! Shared action vocabulary for the configuration popups and browsers.
//!
//! Translates raw `KeyEvent`s and textual keybinds into semantic `MenuAction`s
//! so every widget can react consistently regardless of current context.

use crate::data::input::{KeyCode, KeyEvent};

/// All possible menu/widget actions
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    // Navigation
    NavigateUp,
    NavigateDown,
    NavigateLeft,
    NavigateRight,
    PageUp,
    PageDown,
    Home,
    End,

    // Item Navigation (browsers - alternative naming)

    // Field Navigation (forms)
    NextField,
    PreviousField,

    // Selection/Confirmation
    Select, // Enter - select item or accept dropdown
    Cancel, // Esc - close widget

    // Editing
    Save,   // Ctrl+s
    Delete, // Delete key or Ctrl+D

    // Text Editing (always available in TextAreas)
    // Ctrl+A
    // Ctrl+C
    // Ctrl+X
    // Ctrl+V

    // Toggles/Cycling
    Toggle,        // Space - toggle boolean
    ToggleFilter,  // 'F' - toggle filter in browsers
    CycleForward,  // Right arrow - cycle dropdown forward
    CycleBackward, // Left arrow - cycle dropdown backward

    // Reordering (WindowEditor)
    MoveUp,   // Shift+Up
    MoveDown, // Shift+Down

    // List Management (WindowEditor)
    Add,  // 'A'
    Edit, // 'E'

    // No action (key not bound or not applicable in this context)
    None,
}

/// Context for action resolution - determines which actions are valid
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ActionContext {
    Browser,        // In a browser widget (navigate + select/delete)
    Form,           // In a form widget (field nav + save/cancel)
    SettingsEditor, // In settings editor (hybrid navigation/editing)
    WindowEditor,   // In window editor (most complex - all actions)
}

/// Convert KeyEvent to string representation for matching against keybinds
pub fn key_event_to_string(key: KeyEvent) -> String {
    let mut parts = Vec::new();

    // Add modifiers (lowercase to match keybinds.toml convention)
    if key.modifiers.ctrl {
        parts.push("ctrl");
    }
    if key.modifiers.shift {
        parts.push("shift");
    }
    if key.modifiers.alt {
        parts.push("alt");
    }

    // Add key code (lowercase to match keybinds.toml convention)
    let key_str = match key.code {
        KeyCode::Char(c) => {
            // Always lowercase for consistent comparisons
            c.to_ascii_lowercase().to_string()
        }
        KeyCode::Up => "up".to_string(),
        KeyCode::Down => "down".to_string(),
        KeyCode::Left => "left".to_string(),
        KeyCode::Right => "right".to_string(),
        KeyCode::Enter => "enter".to_string(),
        KeyCode::Esc => "esc".to_string(),
        KeyCode::Tab => "tab".to_string(),
        KeyCode::BackTab => {
            // BackTab is Shift+Tab - return the full key string
            return "shift+tab".to_string();
        }
        KeyCode::Backspace => "backspace".to_string(),
        KeyCode::Delete => "delete".to_string(),
        KeyCode::Home => "home".to_string(),
        KeyCode::End => "end".to_string(),
        KeyCode::PageUp => "pageup".to_string(),
        KeyCode::PageDown => "pagedown".to_string(),
        KeyCode::Insert => "insert".to_string(),
        KeyCode::F(n) => format!("f{}", n),
        KeyCode::Null => return String::new(), // Null key
        // Numpad keys use the canonical word form ("num_plus"), which contains no
        // '+' and so round-trips through the modifier parser.
        code => match code.keypad_name() {
            Some(name) => name.to_string(),
            None => return String::new(),
        },
    };

    parts.push(&key_str);
    parts.join("+")
}

#[cfg(test)]
mod tests {}
