//! Bridge between crossterm events and frontend-agnostic input types.
//!
//! This module translates crossterm-specific event types into our UI-agnostic types
//! defined in `data::input`. This allows the rest of the application to
//! work with platform-independent input representations.
//!
//! NOTE: Also provides reverse conversion (frontend -> crossterm) for legacy code
//! that still expects crossterm types. This is temporary until Phase 2 (Core Decoupling)
//! removes crossterm from core.

use crate::data::input::*;
use crate::frontend::common::*;
use crossterm::event as ct;
use ratatui::style as ratatui_style;

/// Convert crossterm KeyCode to frontend-agnostic KeyCode
pub fn convert_keycode(code: ct::KeyCode) -> Option<KeyCode> {
    match code {
        ct::KeyCode::Char(c) => Some(KeyCode::Char(c)),
        ct::KeyCode::Backspace => Some(KeyCode::Backspace),
        ct::KeyCode::Enter => Some(KeyCode::Enter),
        ct::KeyCode::Left => Some(KeyCode::Left),
        ct::KeyCode::Right => Some(KeyCode::Right),
        ct::KeyCode::Up => Some(KeyCode::Up),
        ct::KeyCode::Down => Some(KeyCode::Down),
        ct::KeyCode::Home => Some(KeyCode::Home),
        ct::KeyCode::End => Some(KeyCode::End),
        ct::KeyCode::PageUp => Some(KeyCode::PageUp),
        ct::KeyCode::PageDown => Some(KeyCode::PageDown),
        ct::KeyCode::Tab => Some(KeyCode::Tab),
        ct::KeyCode::BackTab => Some(KeyCode::BackTab),
        ct::KeyCode::Delete => Some(KeyCode::Delete),
        ct::KeyCode::Insert => Some(KeyCode::Insert),
        ct::KeyCode::F(n) => Some(KeyCode::F(n)),
        ct::KeyCode::Esc => Some(KeyCode::Esc),
        ct::KeyCode::Null => Some(KeyCode::Null),
        // Keypad variants (from justinpopa/crossterm custom fork)
        // KeypadBegin is numpad-5 with NumLock off. It has no navigation-block twin,
        // so dropping it made the key dead; treat it as the numpad-5 it physically is.
        ct::KeyCode::KeypadBegin => Some(KeyCode::Keypad5),
        ct::KeyCode::KeypadEnter => Some(KeyCode::KeypadEnter),
        // Keypad number keys (numlock on)
        ct::KeyCode::Keypad0 => Some(KeyCode::Keypad0),
        ct::KeyCode::Keypad1 => Some(KeyCode::Keypad1),
        ct::KeyCode::Keypad2 => Some(KeyCode::Keypad2),
        ct::KeyCode::Keypad3 => Some(KeyCode::Keypad3),
        ct::KeyCode::Keypad4 => Some(KeyCode::Keypad4),
        ct::KeyCode::Keypad5 => Some(KeyCode::Keypad5),
        ct::KeyCode::Keypad6 => Some(KeyCode::Keypad6),
        ct::KeyCode::Keypad7 => Some(KeyCode::Keypad7),
        ct::KeyCode::Keypad8 => Some(KeyCode::Keypad8),
        ct::KeyCode::Keypad9 => Some(KeyCode::Keypad9),
        ct::KeyCode::KeypadPeriod => Some(KeyCode::KeypadPeriod),
        ct::KeyCode::KeypadPlus => Some(KeyCode::KeypadPlus),
        ct::KeyCode::KeypadMinus => Some(KeyCode::KeypadMinus),
        ct::KeyCode::KeypadMultiply => Some(KeyCode::KeypadMultiply),
        ct::KeyCode::KeypadDivide => Some(KeyCode::KeypadDivide),
        _ => None, // Ignore unsupported keys
    }
}

/// Convert a crossterm KeyCode plus its event state. The kitty keyboard
/// protocol reports keypad keys as their plain equivalents tagged with
/// `KeyEventState::KEYPAD` (mainline crossterm semantics); promote those to
/// the dedicated Keypad* codes so numpad keybinds work in VT terminals that
/// speak the protocol (Alacritty, kitty, WezTerm, ...) exactly like they do
/// under the Windows VK_NUMPAD path. Keypad navigation keys (NumLock off)
/// deliberately stay on their plain codes — they should act as Home/arrows.
pub fn convert_keycode_with_state(code: ct::KeyCode, state: ct::KeyEventState) -> Option<KeyCode> {
    if state.contains(ct::KeyEventState::KEYPAD) {
        let promoted = match code {
            ct::KeyCode::Char('0') => Some(KeyCode::Keypad0),
            ct::KeyCode::Char('1') => Some(KeyCode::Keypad1),
            ct::KeyCode::Char('2') => Some(KeyCode::Keypad2),
            ct::KeyCode::Char('3') => Some(KeyCode::Keypad3),
            ct::KeyCode::Char('4') => Some(KeyCode::Keypad4),
            ct::KeyCode::Char('5') => Some(KeyCode::Keypad5),
            ct::KeyCode::Char('6') => Some(KeyCode::Keypad6),
            ct::KeyCode::Char('7') => Some(KeyCode::Keypad7),
            ct::KeyCode::Char('8') => Some(KeyCode::Keypad8),
            ct::KeyCode::Char('9') => Some(KeyCode::Keypad9),
            ct::KeyCode::Char('.') => Some(KeyCode::KeypadPeriod),
            ct::KeyCode::Char('+') => Some(KeyCode::KeypadPlus),
            ct::KeyCode::Char('-') => Some(KeyCode::KeypadMinus),
            ct::KeyCode::Char('*') => Some(KeyCode::KeypadMultiply),
            ct::KeyCode::Char('/') => Some(KeyCode::KeypadDivide),
            ct::KeyCode::Enter => Some(KeyCode::KeypadEnter),
            _ => None,
        };
        if promoted.is_some() {
            return promoted;
        }
    }
    convert_keycode(code)
}

/// Convert crossterm KeyModifiers to frontend-agnostic KeyModifiers
pub fn convert_modifiers(mods: ct::KeyModifiers) -> KeyModifiers {
    KeyModifiers {
        ctrl: mods.contains(ct::KeyModifiers::CONTROL),
        shift: mods.contains(ct::KeyModifiers::SHIFT),
        alt: mods.contains(ct::KeyModifiers::ALT),
    }
}

/// Convert crossterm MouseEventKind to frontend-agnostic MouseEventKind
pub fn convert_mouse_kind(kind: ct::MouseEventKind) -> Option<MouseEventKind> {
    match kind {
        ct::MouseEventKind::Down(btn) => convert_mouse_button(btn).map(MouseEventKind::Down),
        ct::MouseEventKind::Up(btn) => convert_mouse_button(btn).map(MouseEventKind::Up),
        ct::MouseEventKind::Drag(btn) => convert_mouse_button(btn).map(MouseEventKind::Drag),
        ct::MouseEventKind::Moved => Some(MouseEventKind::Moved),
        ct::MouseEventKind::ScrollUp => Some(MouseEventKind::ScrollUp),
        ct::MouseEventKind::ScrollDown => Some(MouseEventKind::ScrollDown),
        _ => None,
    }
}

/// Convert crossterm MouseButton to frontend-agnostic MouseButton
pub fn convert_mouse_button(btn: ct::MouseButton) -> Option<MouseButton> {
    match btn {
        ct::MouseButton::Left => Some(MouseButton::Left),
        ct::MouseButton::Right => Some(MouseButton::Right),
        ct::MouseButton::Middle => Some(MouseButton::Middle),
    }
}

// ============================================================================
// REVERSE CONVERSIONS (Frontend -> Crossterm)
// These are temporary during Phase 1 to support legacy code that expects
// crossterm types. Will be removed in Phase 2 when core is fully decoupled.
// ============================================================================

/// Convert frontend-agnostic KeyCode back to crossterm KeyCode
/// Used by legacy code that still expects crossterm types
pub fn to_crossterm_keycode(code: KeyCode) -> ct::KeyCode {
    match code {
        KeyCode::Char(c) => ct::KeyCode::Char(c),
        KeyCode::Backspace => ct::KeyCode::Backspace,
        KeyCode::Enter => ct::KeyCode::Enter,
        KeyCode::Left => ct::KeyCode::Left,
        KeyCode::Right => ct::KeyCode::Right,
        KeyCode::Up => ct::KeyCode::Up,
        KeyCode::Down => ct::KeyCode::Down,
        KeyCode::Home => ct::KeyCode::Home,
        KeyCode::End => ct::KeyCode::End,
        KeyCode::PageUp => ct::KeyCode::PageUp,
        KeyCode::PageDown => ct::KeyCode::PageDown,
        KeyCode::Tab => ct::KeyCode::Tab,
        KeyCode::BackTab => ct::KeyCode::BackTab,
        KeyCode::Delete => ct::KeyCode::Delete,
        KeyCode::Insert => ct::KeyCode::Insert,
        KeyCode::F(n) => ct::KeyCode::F(n),
        KeyCode::Esc => ct::KeyCode::Esc,
        KeyCode::Null => ct::KeyCode::Null,
        // Keypad keys - map to char equivalents if crossterm doesn't have dedicated variants
        // This assumes numlock is on. If the custom fork has Keypad variants, update these.
        KeyCode::Keypad0 => ct::KeyCode::Char('0'),
        KeyCode::Keypad1 => ct::KeyCode::Char('1'),
        KeyCode::Keypad2 => ct::KeyCode::Char('2'),
        KeyCode::Keypad3 => ct::KeyCode::Char('3'),
        KeyCode::Keypad4 => ct::KeyCode::Char('4'),
        KeyCode::Keypad5 => ct::KeyCode::Char('5'),
        KeyCode::Keypad6 => ct::KeyCode::Char('6'),
        KeyCode::Keypad7 => ct::KeyCode::Char('7'),
        KeyCode::Keypad8 => ct::KeyCode::Char('8'),
        KeyCode::Keypad9 => ct::KeyCode::Char('9'),
        KeyCode::KeypadPeriod => ct::KeyCode::Char('.'),
        KeyCode::KeypadPlus => ct::KeyCode::Char('+'),
        KeyCode::KeypadMinus => ct::KeyCode::Char('-'),
        KeyCode::KeypadMultiply => ct::KeyCode::Char('*'),
        KeyCode::KeypadDivide => ct::KeyCode::Char('/'),
        KeyCode::KeypadEnter => ct::KeyCode::Enter,
    }
}

/// Convert frontend-agnostic KeyModifiers back to crossterm KeyModifiers
/// Used by legacy code that still expects crossterm types
pub fn to_crossterm_modifiers(mods: KeyModifiers) -> ct::KeyModifiers {
    let mut result = ct::KeyModifiers::empty();
    if mods.ctrl {
        result |= ct::KeyModifiers::CONTROL;
    }
    if mods.shift {
        result |= ct::KeyModifiers::SHIFT;
    }
    if mods.alt {
        result |= ct::KeyModifiers::ALT;
    }
    result
}

// ============================================================================
// COLOR CONVERSIONS (Frontend <-> Ratatui)
// ============================================================================

/// Convert frontend-agnostic Color to ratatui Color
/// Respects global color mode (Direct = true color RGB, Slot = 256-color indexed)
pub fn to_ratatui_color(color: Color) -> ratatui_style::Color {
    super::colors::rgb_to_ratatui_color(color.r, color.g, color.b)
}

// ============================================================================
// BORDER CONVERSIONS (Config -> Ratatui)
// ============================================================================

/// Convert BorderSides config to ratatui Borders bitflags
/// This is a TUI-specific conversion that belongs in the bridge layer.
pub fn to_ratatui_borders(sides: &crate::config::BorderSides) -> ratatui::widgets::Borders {
    use ratatui::widgets::Borders;

    let mut borders = Borders::empty();
    if sides.top {
        borders |= Borders::TOP;
    }
    if sides.bottom {
        borders |= Borders::BOTTOM;
    }
    if sides.left {
        borders |= Borders::LEFT;
    }
    if sides.right {
        borders |= Borders::RIGHT;
    }

    if borders.is_empty() {
        Borders::ALL // Fallback if somehow all are false
    } else {
        borders
    }
}

// ============================================================================
// RECT CONVERSIONS (Frontend <-> Ratatui)
// ============================================================================
