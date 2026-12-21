//! Frontend-agnostic input events used by both the TUI and GUI layers.
//!
//! Individual frontends translate their native event streams (crossterm, egui,
//! etc.) into this enum so the core logic only handles one event shape.

use crate::data::input::{KeyCode, KeyModifiers, MouseEvent};

/// Frontend-agnostic event system
/// Events emitted by frontends (TUI, GUI) are converted to this unified format
#[derive(Debug, Clone, PartialEq)]
pub enum FrontendEvent {
    /// Keyboard input
    Key {
        code: KeyCode,
        modifiers: KeyModifiers,
    },
    /// Mouse input
    Mouse(MouseEvent),
    /// Terminal/window resize
    Resize { width: u16, height: u16 },
    /// Paste event (text from clipboard)
    Paste { text: String },
}

#[cfg(test)]
mod tests {}
