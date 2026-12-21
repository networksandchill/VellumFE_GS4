use super::*;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeyBindAction {
    Action(String),     // Just an action: "cursor_word_left"
    Macro(MacroAction), // A macro with text
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroAction {
    pub macro_text: String, // e.g., "sw\r" for southwest movement
}

/// GUI-frontend reserved key combos: the OS/winit layer synthesizes
/// Copy/Cut/Paste EVENTS for these beneath the key layer, and the GUI cannot
/// reliably consume them. Binding a DIFFERENT action there would make one
/// key do two things, so both keybind editors refuse the bind and show the
/// returned reason. Binding the matching clipboard action itself is allowed
/// (same behavior, just stated explicitly). The TUI has no such floor — a
/// raw-mode terminal owns its keys — so this check is GUI-scoped; the combos
/// are refused outright because a saved bind applies to both frontends.
pub fn reserved_combo_conflict(key: &str, action: &KeyBindAction) -> Option<String> {
    let normalized: String = key
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let (natural, event_name) = match normalized.as_str() {
        "ctrl+c" | "cmd+c" => ("copy", "copy"),
        // No `cut` action exists in the vocabulary, so ctrl+x is always
        // refused — anything bound there would double with the OS cut.
        "ctrl+x" | "cmd+x" => ("", "cut"),
        "ctrl+v" | "cmd+v" => ("paste", "paste"),
        _ => return None,
    };
    if let KeyBindAction::Action(name) = action {
        if !natural.is_empty() && name.eq_ignore_ascii_case(natural) {
            return None;
        }
    }
    Some(format!(
        "'{key}' is reserved in the GUI frontend: the OS delivers it as a {event_name} event \
         beneath the key layer, so this binding would make one key do two things there. Pick \
         another combo{}.",
        if natural.is_empty() {
            String::new()
        } else {
            format!(" (binding the '{natural}' action to an additional key is fine)")
        }
    ))
}

/// Actions that only function inside the controller layer — the gamepad
/// runtime interprets them directly, and the keyboard dispatch path routes
/// them into arms no frontend implements. Bound to a keyboard key they would
/// be silently dead, so the keybind editors refuse them with this reason.
/// (Distinct from `ActionScope::Controller`, which keyboard-functional
/// actions like the scroll set also use for editor grouping.)
pub fn keyboard_dead_action_reason(action: &KeyBindAction) -> Option<String> {
    let KeyBindAction::Action(name) = action else {
        return None;
    };
    let dead = matches!(
        name.as_str(),
        "interact_select"
            | "menu_up"
            | "menu_down"
            | "menu_left"
            | "menu_right"
            | "menu_cancel"
            | "controller_shift"
            | "controller_modifier"
    ) || name.starts_with("controller_wheel");
    dead.then(|| {
        format!(
            "'{name}' only works from a controller (the gamepad layer interprets it directly) — \
             a keyboard bind would do nothing. Configure it in the Controller editor instead."
        )
    })
}

/// Canonical controller button order, used to sort a modifier set so that
/// `l2+r1` and `r1+l2` collapse to one key. Mirrors the frontend's
/// `GAMEPAD_BUTTON_NAMES`; kept here so the `config` layer stays free of any
/// `frontend` import (see `tests/architecture.rs`). Buttons not listed sort
/// after all listed ones, alphabetically, so an unknown name never panics.
pub const CONTROLLER_BUTTON_ORDER: [&str; 17] = [
    "south",
    "east",
    "north",
    "west",
    "dpad_up",
    "dpad_down",
    "dpad_left",
    "dpad_right",
    "l1",
    "r1",
    "l2",
    "r2",
    "l3",
    "r3",
    "select",
    "start",
    "guide",
];

fn controller_button_rank(name: &str) -> usize {
    CONTROLLER_BUTTON_ORDER
        .iter()
        .position(|b| *b == name)
        .unwrap_or(CONTROLLER_BUTTON_ORDER.len())
}

/// A controller binding key: a (possibly empty) set of held modifier buttons
/// plus the button being pressed. The canonical string form is the modifiers
/// in [`CONTROLLER_BUTTON_ORDER`] order joined by `+`, followed by the button
/// — e.g. `"l2+r1+dpad_down"`. A bare binding (no modifiers) is just the
/// button name, so pre-modifier configs (`south`, `l2`, …) parse unchanged.
///
/// This type is the single source of truth for that string form: both the
/// runtime resolver and the TOML serializer build/parse keys through it, so
/// the two can never disagree on ordering or separator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerBindKey {
    /// Held modifier buttons, stored in canonical order, deduplicated.
    pub mods: Vec<String>,
    /// The button being pressed.
    pub button: String,
}

impl ControllerBindKey {
    /// Build a key from a pressed button and an unordered modifier set,
    /// canonicalizing the modifiers (sort by [`CONTROLLER_BUTTON_ORDER`],
    /// dedup, and drop any modifier equal to the pressed button).
    pub fn new(button: impl Into<String>, mods: impl IntoIterator<Item = String>) -> Self {
        let button = button.into();
        let mut mods: Vec<String> = mods.into_iter().filter(|m| *m != button).collect();
        mods.sort_by(|a, b| {
            controller_button_rank(a)
                .cmp(&controller_button_rank(b))
                .then_with(|| a.cmp(b))
        });
        mods.dedup();
        Self { button, mods }
    }

    /// The canonical string form (modifiers in canonical order, then button).
    pub fn canonical(&self) -> String {
        if self.mods.is_empty() {
            self.button.clone()
        } else {
            format!("{}+{}", self.mods.join("+"), self.button)
        }
    }
}

impl KeyBindAction {
    /// Returns the type name of this keybind action
    pub fn type_name(&self) -> &'static str {
        match self {
            KeyBindAction::Action(_) => "Action",
            KeyBindAction::Macro(_) => "Macro",
        }
    }

    /// Returns the display value for this keybind action
    pub fn display_value(&self) -> String {
        match self {
            KeyBindAction::Action(a) => a.clone(),
            KeyBindAction::Macro(m) => m.macro_text.clone(),
        }
    }
}

/// Application keybinds that work across all modes or are mode-specific
/// These are checked in Layer 1 of the keybind dispatch system (before menu and game keybinds)
/// Note: Previously called GlobalKeybinds, renamed to avoid confusion with "global" folder
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppKeybinds {
    /// Quit the application (default: "ctrl+c")
    #[serde(default = "default_quit_keybind")]
    pub quit: String,

    /// Start search mode (default: "ctrl+f")
    #[serde(default = "default_start_search_keybind")]
    pub start_search: String,

    /// Next search match - only works in Search mode (default: "ctrl+pagedown")
    #[serde(default = "default_next_search_match_keybind")]
    pub next_search_match: String,

    /// Previous search match - only works in Search mode (default: "ctrl+pageup")
    #[serde(default = "default_prev_search_match_keybind")]
    pub prev_search_match: String,

    /// Close priority windows (menus, browsers, forms) and exit modes (default: "esc")
    #[serde(default = "default_close_window_keybind")]
    pub close_window: String,
}

fn default_quit_keybind() -> String {
    "ctrl+c".to_string()
}

fn default_start_search_keybind() -> String {
    "ctrl+f".to_string()
}

fn default_next_search_match_keybind() -> String {
    "ctrl+pagedown".to_string()
}

fn default_prev_search_match_keybind() -> String {
    "ctrl+pageup".to_string()
}

fn default_close_window_keybind() -> String {
    "esc".to_string()
}

impl Default for AppKeybinds {
    fn default() -> Self {
        Self {
            quit: default_quit_keybind(),
            start_search: default_start_search_keybind(),
            next_search_match: default_next_search_match_keybind(),
            prev_search_match: default_prev_search_match_keybind(),
            close_window: default_close_window_keybind(),
        }
    }
}

/// Actions that can be bound to keys
#[derive(Debug, Clone, PartialEq)]
pub enum KeyAction {
    // Command input actions
    SendCommand,
    CursorLeft,
    CursorRight,
    CursorWordLeft,
    CursorWordRight,
    CursorHome,
    CursorEnd,
    CursorBackspace,
    CursorDelete,
    CursorDeleteWord, // Delete from cursor to end of word
    CursorClearLine,  // Clear entire command line

    // History actions
    PreviousCommand,
    NextCommand,
    SendLastCommand,
    SendSecondLastCommand,

    // Window actions
    SwitchCurrentWindow,
    ScrollCurrentWindowUpOne,
    ScrollCurrentWindowDownOne,
    ScrollCurrentWindowUpPage,
    ScrollCurrentWindowDownPage,
    ScrollCurrentWindowHome, // Scroll to top of window
    ScrollCurrentWindowEnd,  // Scroll to bottom of window
    ScrollAllWindowsEnd,     // Scroll every text window to bottom
    ScrollWindowEnd,         // "scroll_window_end:<names>" - named windows to bottom

    // Search actions (already implemented)
    StartSearch,
    NextSearchMatch,
    PrevSearchMatch,
    ClearSearch,

    // Tab navigation (for TabbedText widgets)
    NextTab,       // Switch to next tab
    PrevTab,       // Switch to previous tab
    NextUnreadTab, // Jump to next tab with unread messages

    // GUI layout history and navigation (routed to the frontend)
    UndoLayout,
    RedoLayout,
    QuickSwitcher,

    // Clipboard actions
    Copy,      // Copy selected text to clipboard
    Paste,     // Paste from clipboard
    SelectAll, // Select all text in command input

    // System toggles
    TogglePerformanceStats, // Show/hide performance overlay
    ToggleSounds,           // Enable/disable sound system

    // Travel
    StopTravel, // Cancel the active .go2 trip (Esc does this by default)

    // Targeting: step the reticule across the creature field in drawn
    // (left→right screen) order and emit an explicit `target #<exist_id>`.
    // Deliberately NOT the game's TARGET NEXT, whose room order is a
    // newest-first stack unrelated to screen position — and which has no
    // PREVIOUS counterpart at all.
    TargetNext,
    TargetPrevious,

    // Interact mode: pointer-free entity focus cycling (controller-friendly)
    InteractMode, // Toggle interact mode on/off

    // Activate the focused entity in interact mode (walk an exit, open a
    // creature/object menu) AND confirm the highlighted item in a popup
    // menu. Bindable so "select" isn't hardwired to South; the gamepad
    // layer resolves it. No-op from a keyboard key.
    InteractSelect,

    // Popup-menu navigation as bindable controller actions (so nothing in
    // menus is hardwired). Fed to the modal-nav handler as arrow keys.
    // East always cancels as a hard fallback even if MenuCancel is rebound.
    MenuUp,
    MenuDown,
    MenuLeft,
    MenuRight,
    MenuCancel,

    // Controller shift modifier: while the bound button is held, other
    // buttons resolve against [controller_shift]. Handled entirely by the
    // gamepad layer; a no-op from a keyboard key.
    //
    // Legacy: superseded by ControllerModifier + composite keys. Retained so
    // pre-migration configs still parse; auto-migration rewrites these on
    // load (see migrate_controller_shift_text).
    ControllerShift,

    // Controller modifier button: a button declared as a modifier has no
    // action of its own; while held it becomes part of the modifier set that
    // other buttons resolve against (e.g. `l2+dpad_down`). Handled entirely
    // by the gamepad layer; a no-op from a keyboard key.
    ControllerModifier,

    // Controller radial wheel: hold the bound button to show the command
    // wheel, pick a slice with the left stick, release to fire. Handled
    // by the gamepad layer; a no-op from a keyboard key.
    ControllerWheel,

    // Toggle the controller binding-legend overlay (curated via the
    // HUD checkboxes in the .controller editor). GUI-handled.
    ControllerOverlay,

    // TTS (Text-to-Speech) actions - Accessibility
    TtsNext,           // Next message (sequential, includes read)
    TtsPrevious,       // Previous message (sequential, includes read)
    TtsNextUnread,     // Skip to next unread message
    TtsStop,           // Stop current speech (keeps position)
    TtsMuteToggle,     // Toggle TTS mute on/off
    TtsIncreaseRate,   // Increase speech rate by 0.1
    TtsDecreaseRate,   // Decrease speech rate by 0.1
    TtsIncreaseVolume, // Increase volume by 0.1
    TtsDecreaseVolume, // Decrease volume by 0.1

                       // Macro - send literal text
}

/// One canonical bindable action. This table is THE single source of truth for
/// keybind actions: [`KeyAction::from_str`] resolves against it, the controller
/// editor's dropdown is generated from its `Controller`-scoped rows
/// ([`KeyAction::controller_action_names`]), and the TUI keybind form offers
/// exactly [`KeyAction::offered_action_names`]. A parity test
/// (`keybind_action_table_is_the_single_source_of_truth`) fails the build if any
/// consumer drifts from this table or a `KeyAction` variant is neither listed
/// here nor on `EXEMPT_ACTIONS`.
///
/// Order is meaningful — dropdowns render in table order, so keep related
/// actions grouped and do not sort.
pub struct ActionDef {
    /// Wire name written to keybinds.toml (e.g. "cursor_word_left").
    pub name: &'static str,
    /// The variant `name` parses to.
    pub action: KeyAction,
}

impl KeyAction {
    /// THE canonical action catalog. Every exact-match name `from_str` accepts
    /// lives here (the only exceptions are the `controller_wheel:` prefix form
    /// and the `tts_pause_resume` legacy alias, both handled explicitly in
    /// `from_str` and listed in `EXEMPT_ACTIONS`).
    pub const ACTIONS: &'static [ActionDef] = &[
        // ---- Command input ----
        ActionDef {
            name: "send_command",
            action: KeyAction::SendCommand,
        },
        ActionDef {
            name: "cursor_left",
            action: KeyAction::CursorLeft,
        },
        ActionDef {
            name: "cursor_right",
            action: KeyAction::CursorRight,
        },
        ActionDef {
            name: "cursor_word_left",
            action: KeyAction::CursorWordLeft,
        },
        ActionDef {
            name: "cursor_word_right",
            action: KeyAction::CursorWordRight,
        },
        ActionDef {
            name: "cursor_home",
            action: KeyAction::CursorHome,
        },
        ActionDef {
            name: "cursor_end",
            action: KeyAction::CursorEnd,
        },
        ActionDef {
            name: "cursor_backspace",
            action: KeyAction::CursorBackspace,
        },
        ActionDef {
            name: "cursor_delete",
            action: KeyAction::CursorDelete,
        },
        ActionDef {
            name: "cursor_delete_word",
            action: KeyAction::CursorDeleteWord,
        },
        ActionDef {
            name: "cursor_clear_line",
            action: KeyAction::CursorClearLine,
        },
        // ---- History ----
        ActionDef {
            name: "previous_command",
            action: KeyAction::PreviousCommand,
        },
        ActionDef {
            name: "next_command",
            action: KeyAction::NextCommand,
        },
        ActionDef {
            name: "send_last_command",
            action: KeyAction::SendLastCommand,
        },
        ActionDef {
            name: "send_second_last_command",
            action: KeyAction::SendSecondLastCommand,
        },
        // ---- Windows / scrolling ----
        ActionDef {
            name: "switch_current_window",
            action: KeyAction::SwitchCurrentWindow,
        },
        ActionDef {
            name: "scroll_current_window_up_one",
            action: KeyAction::ScrollCurrentWindowUpOne,
        },
        ActionDef {
            name: "scroll_current_window_down_one",
            action: KeyAction::ScrollCurrentWindowDownOne,
        },
        ActionDef {
            name: "scroll_current_window_up_page",
            action: KeyAction::ScrollCurrentWindowUpPage,
        },
        ActionDef {
            name: "scroll_current_window_down_page",
            action: KeyAction::ScrollCurrentWindowDownPage,
        },
        ActionDef {
            name: "scroll_current_window_home",
            action: KeyAction::ScrollCurrentWindowHome,
        },
        ActionDef {
            name: "scroll_current_window_end",
            action: KeyAction::ScrollCurrentWindowEnd,
        },
        ActionDef {
            name: "scroll_all_windows_end",
            action: KeyAction::ScrollAllWindowsEnd,
        }, // ---- Search ----
        ActionDef {
            name: "start_search",
            action: KeyAction::StartSearch,
        },
        ActionDef {
            name: "next_search_match",
            action: KeyAction::NextSearchMatch,
        },
        ActionDef {
            name: "prev_search_match",
            action: KeyAction::PrevSearchMatch,
        },
        ActionDef {
            name: "clear_search",
            action: KeyAction::ClearSearch,
        },
        // ---- Tabs ----
        ActionDef {
            name: "next_tab",
            action: KeyAction::NextTab,
        },
        ActionDef {
            name: "prev_tab",
            action: KeyAction::PrevTab,
        },
        ActionDef {
            name: "undo_layout",
            action: KeyAction::UndoLayout,
        },
        ActionDef {
            name: "redo_layout",
            action: KeyAction::RedoLayout,
        },
        ActionDef {
            name: "quick_switcher",
            action: KeyAction::QuickSwitcher,
        },
        ActionDef {
            name: "next_unread_tab",
            action: KeyAction::NextUnreadTab,
        },
        // ---- Clipboard ----
        ActionDef {
            name: "copy",
            action: KeyAction::Copy,
        },
        ActionDef {
            name: "paste",
            action: KeyAction::Paste,
        },
        ActionDef {
            name: "select_all",
            action: KeyAction::SelectAll,
        },
        // ---- System toggles ----
        ActionDef {
            name: "toggle_performance_stats",
            action: KeyAction::TogglePerformanceStats,
        },
        ActionDef {
            name: "toggle_sounds",
            action: KeyAction::ToggleSounds,
        },
        // ---- Travel ----
        ActionDef {
            name: "stop_travel",
            action: KeyAction::StopTravel,
        },
        // ---- Targeting ----
        // "(field, ...)" in the labels is load-bearing: this cycles the
        // creature field's screen order, which visits different creatures
        // than the native verb's room order. Corpses are always skipped —
        // the game cannot target dead creatures, so a cycle that included
        // them would only emit commands the server rejects.
        ActionDef {
            name: "target_next",
            action: KeyAction::TargetNext,
        },
        ActionDef {
            name: "target_previous",
            action: KeyAction::TargetPrevious,
        },
        // ---- Interact / menu navigation (controller-friendly) ----
        ActionDef {
            name: "interact_mode",
            action: KeyAction::InteractMode,
        },
        ActionDef {
            name: "interact_select",
            action: KeyAction::InteractSelect,
        },
        ActionDef {
            name: "menu_up",
            action: KeyAction::MenuUp,
        },
        ActionDef {
            name: "menu_down",
            action: KeyAction::MenuDown,
        },
        ActionDef {
            name: "menu_left",
            action: KeyAction::MenuLeft,
        },
        ActionDef {
            name: "menu_right",
            action: KeyAction::MenuRight,
        },
        ActionDef {
            name: "menu_cancel",
            action: KeyAction::MenuCancel,
        },
        // ---- Controller layers ----
        // controller_wheel is configured per-wheel in the Wheels tab, so it is
        // intentionally NOT offered in the generic action dropdown (see
        // controller_action_names); it still parses via from_str's prefix arm.
        ActionDef {
            name: "controller_shift",
            action: KeyAction::ControllerShift,
        },
        ActionDef {
            name: "controller_modifier",
            action: KeyAction::ControllerModifier,
        },
        ActionDef {
            name: "controller_overlay",
            action: KeyAction::ControllerOverlay,
        },
        // ---- TTS / accessibility ----
        ActionDef {
            name: "tts_next",
            action: KeyAction::TtsNext,
        },
        ActionDef {
            name: "tts_previous",
            action: KeyAction::TtsPrevious,
        },
        ActionDef {
            name: "tts_next_unread",
            action: KeyAction::TtsNextUnread,
        },
        ActionDef {
            name: "tts_stop",
            action: KeyAction::TtsStop,
        },
        ActionDef {
            name: "tts_mute_toggle",
            action: KeyAction::TtsMuteToggle,
        },
        ActionDef {
            name: "tts_increase_rate",
            action: KeyAction::TtsIncreaseRate,
        },
        ActionDef {
            name: "tts_decrease_rate",
            action: KeyAction::TtsDecreaseRate,
        },
        ActionDef {
            name: "tts_increase_volume",
            action: KeyAction::TtsIncreaseVolume,
        },
        ActionDef {
            name: "tts_decrease_volume",
            action: KeyAction::TtsDecreaseVolume,
        },
    ];

    /// Names offered by the TUI keybind form's action dropdown — every
    /// exact-match action a keyboard key can bind (i.e. the whole table; the
    /// keyboard editor can bind controller-scoped actions too, they simply
    /// no-op from a keyboard key). Returned in table order.
    pub fn offered_action_names() -> impl Iterator<Item = &'static str> {
        Self::ACTIONS.iter().map(|d| d.name)
    }
}

/// One slice of the controller radial wheel: a label drawn on the wheel
/// and either a command to fire (game text or dot-command) or a child
/// ring of slices (a folder — opened with South while the wheel is held).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WheelSlice {
    pub label: String,
    #[serde(default)]
    pub command: String,
    /// Optional client-side action for the touch wheel (`open:room`,
    /// `open:map`, `focus:input`, …). Unlike `command` (a game command that
    /// resolves server-side by index and never ships), a client action is a
    /// safe UI verb that DOES ship to the phone, which runs it locally. The
    /// gamepad wheel ignores this; only the touch wheel uses it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// Optional wedge tint (hex or palette name) — dim normally, bright
    /// while aimed, so wheels can be color-coded by function.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// Optional wedge width in degrees. Slices with a span take exactly
    /// that; whatever remains of the 360° splits evenly among span-less
    /// slices, so a config with no spans keeps today's even ring. Sums
    /// over 360 and sub-30° results warn and auto-normalize at load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<f32>,
    /// Optional per-slice aim floor, percent of full deflection: below it
    /// this slice can't be aimed or committed (a destructive action can
    /// demand a deliberate throw). None falls back to the global
    /// `[controller_tuning] deadzone`. Gates aiming only — firing stays
    /// with the active fire mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub slices: Vec<WheelSlice>,
    /// An explicit "go up one level" seat: placed, sized, colored, and
    /// floored like any other slice, but dwelling it ascends instead of
    /// firing. When a folder ring contains one, the runtime uses the ring
    /// verbatim and skips the synthesized Back seat and its anchor
    /// rotation entirely — the user owns the geometry.
    #[serde(default, skip_serializing_if = "wheel_flag_is_false")]
    pub back: bool,
    /// Per-slice fire type (wheel v2): `none` (dead-zone slice — holds its
    /// seat but can't be aimed or fired), `release`, `edge`, or `retract`.
    /// Absent = inherit the global `[controller_tuning] fire_mode`, so
    /// configs from before this key behave exactly as they did (F3a).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fire_type: Option<String>,
    /// Designer-session lock: while set, whole-ring operations (even out)
    /// leave this slice's width alone. Never persisted — locks are an
    /// editing aid, not wheel config — but kept on the slice so structural
    /// edits (move, mirror, delete) carry them along for free.
    #[serde(skip)]
    pub locked: bool,
}

/// The reserved wheel key the phone's touch wheel ships and fires under.
/// It is not a `[controller_wheels.<name>]` entry — it rides along as a
/// named wheel on the wire while living in `Config::touch_wheel`, so both
/// the wire payload and `wheel_level_slices` must agree on this spelling.
pub const TOUCH_WHEEL_KEY: &str = "touch";

/// The client-action vocabulary a touch-wheel slice's `client` field may
/// use, shipped to the editor UIs so they render the same picker the runtime
/// understands (a field added here surfaces in both frontends without a
/// client edit, and can't silently drift). Each entry is (action, label).
pub const TOUCH_WHEEL_CLIENT_ACTIONS: &[(&str, &str)] = &[
    ("open:room", "Open Room panel"),
    ("open:players", "Open Players panel"),
    ("open:spells", "Open Spells panel"),
    ("open:inv", "Open Inventory"),
    ("open:map", "Open Map"),
    ("focus:input", "Focus command input"),
    // In the phone app this slice becomes a folder listing the shell's
    // saved characters (plus "This phone"); in a plain browser it toasts.
    ("shell:characters", "Characters (switch session)"),
];

/// The touch-wheel action catalog as wire JSON for the editor UIs:
/// `{ client_actions: [{action,label}], slice_kinds: [...] }`.
pub fn touch_wheel_action_catalog() -> serde_json::Value {
    let client_actions: Vec<serde_json::Value> = TOUCH_WHEEL_CLIENT_ACTIONS
        .iter()
        .map(|(action, label)| serde_json::json!({ "action": action, "label": label }))
        .collect();
    serde_json::json!({
        "client_actions": client_actions,
        // A slice is one of: a client action, a game command, or a folder
        // (nested slices). The editors branch on these.
        "slice_kinds": ["client", "command", "folder"],
    })
}

impl WheelSlice {
    pub fn is_folder(&self) -> bool {
        !self.slices.is_empty()
    }

    /// A dead-zone slice (`fire_type = "none"`): holds its seat on the
    /// ring but can never be aimed or fired, on any frontend.
    pub fn is_none_type(&self) -> bool {
        self.fire_type.as_deref() == Some("none")
    }
}

fn wheel_flag_is_false(v: &bool) -> bool {
    !*v
}

/// The minimum sensible wedge width in degrees. Explicit spans below this
/// are hard to hit; the layout resolver clamps up to it and the validator
/// warns. The single source shared by the frontend layout (`resolve_spans`)
/// and the load-time validator.
pub const WHEEL_MIN_SPAN_DEG: f32 = 30.0;

/// A problem with one ring's `span` numbers, surfaced as an advisory (the
/// runtime resolver always produces a usable ring anyway — it clamps and
/// scales to 360). `wheel` is the display name of the ring ("default" or a
/// named wheel, with " > folder" appended for a sub-ring).
#[derive(Debug, Clone, PartialEq)]
pub enum WheelSpanIssue {
    /// Explicit spans (each floored at the minimum) sum past 360°.
    SumOver { wheel: String, sum_deg: f32 },
    /// A slice's span resolves below the minimum and will be hard to hit.
    TooNarrow {
        wheel: String,
        label: String,
        span_deg: f32,
    },
    /// No span-less slice to absorb the remainder, and the explicit spans
    /// don't already fill 360° — the ring gets scaled to close.
    DoesNotClose { wheel: String, sum_deg: f32 },
    /// A `back` slice sits on the top-level ring, which has no parent to
    /// ascend to — it will never do anything.
    BackAtTopLevel { wheel: String, label: String },
    /// More than one `back` slice in a ring — only the ascend behavior is
    /// shared; extras are redundant.
    MultipleBack { wheel: String, count: usize },
}

/// Check one ring's slices for span problems, recursing into folders.
/// Pure and frontend-free so both the load-time validator (core) and the
/// editor (frontend) can call it. Mirrors the resolver's remainder-split so
/// the warnings match what the wheel will actually do.
pub fn validate_wheel_spans(wheel: &str, slices: &[WheelSlice]) -> Vec<WheelSpanIssue> {
    let mut issues = Vec::new();
    validate_ring(wheel, slices, false, &mut issues);
    issues
}

fn validate_ring(
    wheel: &str,
    slices: &[WheelSlice],
    in_folder: bool,
    issues: &mut Vec<WheelSpanIssue>,
) {
    // Back-slice sanity: a Back on the top ring has nothing to ascend to,
    // and more than one Back in a ring is redundant.
    let back_count = slices.iter().filter(|s| s.back).count();
    if !in_folder {
        for slice in slices.iter().filter(|s| s.back) {
            issues.push(WheelSpanIssue::BackAtTopLevel {
                wheel: wheel.to_string(),
                label: slice.label.clone(),
            });
        }
    }
    if back_count > 1 {
        issues.push(WheelSpanIssue::MultipleBack {
            wheel: wheel.to_string(),
            count: back_count,
        });
    }
    if !slices.is_empty() {
        // Explicit spans, each floored at the minimum (the resolver does the
        // same before splitting the remainder).
        let explicit: Vec<Option<f32>> = slices
            .iter()
            .map(|s| s.span.map(|v| v.max(WHEEL_MIN_SPAN_DEG)))
            .collect();
        let explicit_sum: f32 = explicit.iter().flatten().sum();
        let free_count = explicit.iter().filter(|s| s.is_none()).count();

        if explicit_sum > 360.0 + 1e-3 {
            issues.push(WheelSpanIssue::SumOver {
                wheel: wheel.to_string(),
                sum_deg: explicit_sum,
            });
        } else if free_count == 0 && (explicit_sum - 360.0).abs() > 0.5 {
            issues.push(WheelSpanIssue::DoesNotClose {
                wheel: wheel.to_string(),
                sum_deg: explicit_sum,
            });
        } else if free_count > 0 {
            // Each free slice's resolved share; warn if it lands sub-minimum.
            let free_each = (360.0 - explicit_sum) / free_count as f32;
            if free_each < WHEEL_MIN_SPAN_DEG - 1e-3 {
                for slice in slices.iter().filter(|s| s.span.is_none()) {
                    issues.push(WheelSpanIssue::TooNarrow {
                        wheel: wheel.to_string(),
                        label: slice.label.clone(),
                        span_deg: free_each.max(0.0),
                    });
                }
            }
        }
        // An explicit span written below the minimum is clamped up by the
        // resolver — warn so the user knows their number was adjusted.
        for slice in slices {
            if let Some(span) = slice.span {
                if span < WHEEL_MIN_SPAN_DEG - 1e-3 {
                    issues.push(WheelSpanIssue::TooNarrow {
                        wheel: wheel.to_string(),
                        label: slice.label.clone(),
                        span_deg: span,
                    });
                }
            }
        }
    }
    // Recurse into folders, naming the sub-ring by its folder label.
    for slice in slices {
        if slice.is_folder() {
            let sub = format!("{wheel} > {}", slice.label);
            validate_ring(&sub, &slice.slices, true, issues);
        }
    }
}

impl WheelSpanIssue {
    /// One-line advisory for a system message / editor status.
    pub fn message(&self) -> String {
        match self {
            WheelSpanIssue::SumOver { wheel, sum_deg } => format!(
                "Wheel '{wheel}' slice spans sum to {:.0}° (over 360) — the wheel will scale them to fit.",
                sum_deg
            ),
            WheelSpanIssue::TooNarrow { wheel, label, span_deg } => format!(
                "Wheel '{wheel}' slice '{label}' is {:.0}° (under the {:.0}° minimum) — it may be hard to hit.",
                span_deg, WHEEL_MIN_SPAN_DEG
            ),
            WheelSpanIssue::DoesNotClose { wheel, sum_deg } => format!(
                "Wheel '{wheel}' spans sum to {:.0}° with no flexible slice — the wheel will scale them to fill 360°.",
                sum_deg
            ),
            WheelSpanIssue::BackAtTopLevel { wheel, label } => format!(
                "Wheel '{wheel}' has a Back slice '{label}' at the top level — there's no level to go up to, so it does nothing.",
            ),
            WheelSpanIssue::MultipleBack { wheel, count } => format!(
                "Wheel '{wheel}' has {count} Back slices — only one is needed; the extras just take up seats.",
            ),
        }
    }
}

/// Rumble (haptics) event map: pattern per game event. Patterns:
/// "off", the built-ins ("short", "long", "double"), or the name of a
/// user-defined entry in `patterns`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RumbleConfig {
    #[serde(default = "default_rumble_enabled")]
    pub enabled: bool,
    #[serde(default = "default_rumble_short")]
    pub roundtime_end: String,
    #[serde(default = "default_rumble_long")]
    pub stunned: String,
    #[serde(default = "default_rumble_double")]
    pub death: String,
    /// User-defined patterns, selectable anywhere a pattern name is
    /// (event rows, highlight rules). Built-in names win on collision.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patterns: Vec<RumblePattern>,
}

impl RumbleConfig {
    /// The built-in rumble pattern names, always selectable.
    pub const BUILTIN_PATTERNS: &'static [&'static str] = &["short", "long", "double"];

    /// Every selectable rumble pattern name — the built-ins followed by any
    /// user-defined patterns — for editor picklists (highlight rules, event
    /// rows). Single source shared by the TUI and GUI highlight forms so the
    /// two can't offer different sets.
    pub fn pattern_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Self::BUILTIN_PATTERNS
            .iter()
            .map(|s| s.to_string())
            .collect();
        names.extend(self.patterns.iter().map(|p| p.name.clone()));
        names
    }
}

/// A user-defined vibration pattern: `pulses` buzzes of `strength`
/// lasting `pulse_ms` each, separated by `gap_ms` of silence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RumblePattern {
    pub name: String,
    #[serde(default = "default_pattern_strength")]
    pub strength: f32,
    #[serde(default = "default_pattern_pulse_ms")]
    pub pulse_ms: u32,
    #[serde(default = "default_pattern_pulses")]
    pub pulses: u32,
    #[serde(default = "default_pattern_gap_ms")]
    pub gap_ms: u32,
}

fn default_pattern_strength() -> f32 {
    0.7
}
fn default_pattern_pulse_ms() -> u32 {
    200
}
fn default_pattern_pulses() -> u32 {
    1
}
fn default_pattern_gap_ms() -> u32 {
    120
}

impl Default for RumblePattern {
    fn default() -> Self {
        Self {
            name: String::new(),
            strength: default_pattern_strength(),
            pulse_ms: default_pattern_pulse_ms(),
            pulses: default_pattern_pulses(),
            gap_ms: default_pattern_gap_ms(),
        }
    }
}

fn default_rumble_enabled() -> bool {
    true
}
fn default_rumble_short() -> String {
    "short".to_string()
}
fn default_rumble_long() -> String {
    "long".to_string()
}
fn default_rumble_double() -> String {
    "double".to_string()
}

impl Default for RumbleConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            roundtime_end: default_rumble_short(),
            stunned: default_rumble_long(),
            death: default_rumble_double(),
            patterns: Vec::new(),
        }
    }
}

/// Controller input-feel tuning (`[controller_tuning]`). Every field is
/// optional; an absent table (or an absent field) uses the shipped
/// default, which mostly reproduces the historical hardcoded feel — the
/// one intentional change is that `aim_dwell_ms`/`nav_dwell_ms` now gate
/// when a wheel slice commits, so sweeping across the ring no longer
/// flickers every slice into a fireable state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TuningConfig {
    /// Which analog stick walks the eight compass directions: "left" or
    /// "right". The other stick then aims the wheel / scrolls the story.
    #[serde(default = "default_movement_stick")]
    pub movement_stick: String,
    /// Screen anchor for the reserved "back" slice inside a non-top wheel
    /// folder: one of "up", "down", "left", "right", "up-left",
    /// "up-right", "down-left", "down-right". Back is always a real,
    /// aimable slice; the ring is rotated so it sits nearest this anchor
    /// and the other slices fill in around it, keeping Back in the same
    /// place at every level.
    #[serde(default = "default_back_slice")]
    pub back_slice: String,
    /// Stick deflection, as a percent 0–100, before a wheel slice
    /// registers (the wheel's dead zone). Stored as a percent for the
    /// config/editor; divided by 100 at read time.
    #[serde(default = "default_deadzone")]
    pub deadzone: u8,
    /// Hold a leaf slice this long (ms) before it commits and arms to
    /// fire on release. Slices merely swept through never reach it.
    #[serde(default = "default_aim_dwell_ms")]
    pub aim_dwell_ms: u32,
    /// Hold a folder (or the Back slice) this long (ms) before it
    /// auto-descends (or auto-ascends). Shared by both navigation moves.
    #[serde(default = "default_nav_dwell_ms")]
    pub nav_dwell_ms: u32,
    /// Suppress a repeat fire for this long (ms) after one fires, so a
    /// noisy button contact can't double-send.
    #[serde(default = "default_fire_debounce_ms")]
    pub fire_debounce_ms: u32,
    /// After the wheel button comes up the aiming stick is usually still
    /// deflected; this grace (ms) is the window over which movement stays
    /// seeded/hushed so firing the wheel doesn't also walk a direction.
    #[serde(default = "default_release_grace_ms")]
    pub release_grace_ms: u32,
    /// How a committed leaf slice fires. `"release"` (default) fires when
    /// the wheel button comes up; `"edge"` fires the instant deflection
    /// crosses `edge_threshold` (no dwell wait); `"retract"` dwells to
    /// commit, then fires as soon as deflection drops `retract_delta`
    /// below its peak (a small inward flick). Folders always descend on
    /// dwell and are never fired by edge/retract; cancel is unchanged.
    #[serde(default = "default_fire_mode")]
    pub fire_mode: String,
    /// For `fire_mode = "edge"`: stick deflection (percent of full throw)
    /// at which a leaf fires. Also the floor beneath which `retract` won't
    /// consider a leaf "held out" for peak tracking.
    #[serde(default = "default_edge_threshold")]
    pub edge_threshold: u8,
    /// For `fire_mode = "retract"`: how far (percent points) deflection
    /// must fall below its tracked peak to fire the committed leaf.
    #[serde(default = "default_retract_delta")]
    pub retract_delta: u8,
    /// Analog trigger travel (percent of full pull) at which an l2/r2
    /// wheel bind counts as pressed. Hysteresis pair with
    /// `trigger_close_pct`; worn or third-party pads that never report
    /// full travel can lower this instead of rebuilding.
    #[serde(default = "default_trigger_open_pct")]
    pub trigger_open_pct: u8,
    /// Analog trigger travel (percent) below which a held l2/r2 wheel
    /// bind counts as released. Must sit below `trigger_open_pct` (the
    /// gap is the hysteresis that stops a resting trigger strobing).
    #[serde(default = "default_trigger_close_pct")]
    pub trigger_close_pct: u8,
    /// Minimum time (ms) a wheel stays open after the button comes up.
    /// Absorbs trigger bounce: a release inside this window is treated as
    /// part of the same hold instead of an open/close strobe.
    #[serde(default = "default_wheel_min_open_ms")]
    pub wheel_min_open_ms: u32,
    /// What the non-movement ("opposing") stick does when it is NOT aiming
    /// an open wheel: `"scroll"` (default) scrolls the story window and
    /// cycles interact-mode focus; `"none"` disables both idle actions so a
    /// stray nudge does nothing. Wheel aiming is unaffected either way.
    #[serde(default = "default_opposing_stick")]
    pub opposing_stick: String,
}

fn default_movement_stick() -> String {
    "left".to_string()
}
fn default_back_slice() -> String {
    "down".to_string()
}
fn default_deadzone() -> u8 {
    50
}
fn default_aim_dwell_ms() -> u32 {
    150
}
fn default_nav_dwell_ms() -> u32 {
    150
}
fn default_fire_debounce_ms() -> u32 {
    300
}
fn default_release_grace_ms() -> u32 {
    40
}
fn default_fire_mode() -> String {
    "release".to_string()
}
fn default_edge_threshold() -> u8 {
    90
}
fn default_retract_delta() -> u8 {
    10
}
fn default_trigger_open_pct() -> u8 {
    60
}
fn default_trigger_close_pct() -> u8 {
    40
}
fn default_wheel_min_open_ms() -> u32 {
    150
}
fn default_opposing_stick() -> String {
    "scroll".to_string()
}

impl Default for TuningConfig {
    fn default() -> Self {
        Self {
            movement_stick: default_movement_stick(),
            back_slice: default_back_slice(),
            deadzone: default_deadzone(),
            aim_dwell_ms: default_aim_dwell_ms(),
            nav_dwell_ms: default_nav_dwell_ms(),
            fire_debounce_ms: default_fire_debounce_ms(),
            release_grace_ms: default_release_grace_ms(),
            fire_mode: default_fire_mode(),
            edge_threshold: default_edge_threshold(),
            retract_delta: default_retract_delta(),
            trigger_open_pct: default_trigger_open_pct(),
            trigger_close_pct: default_trigger_close_pct(),
            wheel_min_open_ms: default_wheel_min_open_ms(),
            opposing_stick: default_opposing_stick(),
        }
    }
}

/// Per-wheel metadata (`[controller_wheels_meta.<name>]`): which button
/// opens the wheel and which stick aims it. Stored separately from the
/// wheel's slice array (`[[controller_wheels.<name>]]`) so old configs,
/// which have only the slice array, load unchanged with both fields None.
///
/// `button` is editor metadata — the runtime binding authority stays
/// `[controller]` (the wheel opens when its `controller_wheel:<name>`
/// action's button is held). The editor writes both, and a load-time
/// check warns when they disagree or two wheels claim one button.
/// `stick` is authoritative (nothing else stores it): while the wheel is
/// open that stick aims it, overriding the global movement-stick choice;
/// None falls back to the non-movement stick.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WheelMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub button: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stick: Option<String>,
    /// Optional ring rotation in degrees (0 = up, clockwise) applied to
    /// the whole top-level layout, so a wheel's slices can be anchored
    /// wherever the thumb likes them. None = today's slice-0-at-top.
    /// Inside folders the Back anchor keeps owning the rotation (Back
    /// stays put across levels) unless `back_slice = "none"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f32>,
}

/// Keybinds for menu system (popups, browsers, forms, editors)
/// These are separate from game keybinds and only active when menus have focus
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuKeybinds {
    // Navigation
    #[serde(default = "default_navigate_up")]
    pub navigate_up: String,
    #[serde(default = "default_navigate_down")]
    pub navigate_down: String,
    #[serde(default = "default_navigate_left")]
    pub navigate_left: String,
    #[serde(default = "default_navigate_right")]
    pub navigate_right: String,
    #[serde(default = "default_page_up")]
    pub page_up: String,
    #[serde(default = "default_page_down")]
    pub page_down: String,
    #[serde(default = "default_home")]
    pub home: String,
    #[serde(default = "default_end")]
    pub end: String,

    // Field Navigation
    #[serde(default = "default_next_field")]
    pub next_field: String,
    #[serde(default = "default_previous_field")]
    pub previous_field: String,

    // Actions
    #[serde(default = "default_select")]
    pub select: String,
    #[serde(default = "default_cancel")]
    pub cancel: String,
    #[serde(default = "default_save")]
    pub save: String,
    #[serde(default = "default_delete")]
    pub delete: String,

    // Text Editing (Clipboard)
    #[serde(default = "default_select_all")]
    pub select_all: String,
    #[serde(default = "default_copy")]
    pub copy: String,
    #[serde(default = "default_cut")]
    pub cut: String,
    #[serde(default = "default_paste")]
    pub paste: String,

    // Toggles/Cycling
    #[serde(default = "default_toggle")]
    pub toggle: String,
    #[serde(default = "default_toggle_filter")]
    pub toggle_filter: String,
    #[serde(default = "default_cycle_forward")]
    pub cycle_forward: String,
    #[serde(default = "default_cycle_backward")]
    pub cycle_backward: String,

    // Reordering (WindowEditor)
    #[serde(default = "default_move_up")]
    pub move_up: String,
    #[serde(default = "default_move_down")]
    pub move_down: String,

    // List Management (WindowEditor)
    #[serde(default = "default_add")]
    pub add: String,
    #[serde(default = "default_edit")]
    pub edit: String,
}

/// One editable menu-keybind field, used to drive both the TUI and GUI menu
/// keybind editors from a single list (the registry pattern: declare once,
/// render everywhere). `MenuKeybinds` is a fixed 26-field struct rather than a
/// map, so the editor is a form over these rows, not a browsable list.
pub struct MenuKeybindField {
    /// Human label shown in the editor (e.g. "Select").
    pub label: &'static str,
    /// Section header the row groups under.
    pub group: &'static str,
    pub get: fn(&MenuKeybinds) -> &str,
    pub set: fn(&mut MenuKeybinds, String),
}

impl MenuKeybinds {
    /// Rewrites every bind to its canonical spelling ("num_+" → "num_plus").
    /// `resolve_action` compares stored binds against `key_event_to_string` output
    /// by raw string equality, and the renderer only ever emits canonical names —
    /// so legacy spellings must be normalized at load or those binds silently stop
    /// firing. Saves then write the canonical form, migrating the file in place.
    pub fn normalized(mut self) -> Self {
        for field in Self::FIELDS {
            let canonical = canonicalize_keypad_bind((field.get)(&self));
            if canonical != (field.get)(&self) {
                (field.set)(&mut self, canonical);
            }
        }
        self
    }

    /// The 26 editable fields, in editor order (grouped as the struct is).
    /// Both editors iterate this so neither hardcodes a parallel field list.
    pub const FIELDS: &'static [MenuKeybindField] = &[
        // Navigation
        MenuKeybindField {
            label: "Navigate Up",
            group: "Navigation",
            get: |m| &m.navigate_up,
            set: |m, v| m.navigate_up = v,
        },
        MenuKeybindField {
            label: "Navigate Down",
            group: "Navigation",
            get: |m| &m.navigate_down,
            set: |m, v| m.navigate_down = v,
        },
        MenuKeybindField {
            label: "Navigate Left",
            group: "Navigation",
            get: |m| &m.navigate_left,
            set: |m, v| m.navigate_left = v,
        },
        MenuKeybindField {
            label: "Navigate Right",
            group: "Navigation",
            get: |m| &m.navigate_right,
            set: |m, v| m.navigate_right = v,
        },
        MenuKeybindField {
            label: "Page Up",
            group: "Navigation",
            get: |m| &m.page_up,
            set: |m, v| m.page_up = v,
        },
        MenuKeybindField {
            label: "Page Down",
            group: "Navigation",
            get: |m| &m.page_down,
            set: |m, v| m.page_down = v,
        },
        MenuKeybindField {
            label: "Home",
            group: "Navigation",
            get: |m| &m.home,
            set: |m, v| m.home = v,
        },
        MenuKeybindField {
            label: "End",
            group: "Navigation",
            get: |m| &m.end,
            set: |m, v| m.end = v,
        },
        // Field navigation
        MenuKeybindField {
            label: "Next Field",
            group: "Field Navigation",
            get: |m| &m.next_field,
            set: |m, v| m.next_field = v,
        },
        MenuKeybindField {
            label: "Previous Field",
            group: "Field Navigation",
            get: |m| &m.previous_field,
            set: |m, v| m.previous_field = v,
        },
        // Actions
        MenuKeybindField {
            label: "Select",
            group: "Actions",
            get: |m| &m.select,
            set: |m, v| m.select = v,
        },
        MenuKeybindField {
            label: "Cancel",
            group: "Actions",
            get: |m| &m.cancel,
            set: |m, v| m.cancel = v,
        },
        MenuKeybindField {
            label: "Save",
            group: "Actions",
            get: |m| &m.save,
            set: |m, v| m.save = v,
        },
        MenuKeybindField {
            label: "Delete",
            group: "Actions",
            get: |m| &m.delete,
            set: |m, v| m.delete = v,
        },
        // Clipboard
        MenuKeybindField {
            label: "Select All",
            group: "Clipboard",
            get: |m| &m.select_all,
            set: |m, v| m.select_all = v,
        },
        MenuKeybindField {
            label: "Copy",
            group: "Clipboard",
            get: |m| &m.copy,
            set: |m, v| m.copy = v,
        },
        MenuKeybindField {
            label: "Cut",
            group: "Clipboard",
            get: |m| &m.cut,
            set: |m, v| m.cut = v,
        },
        MenuKeybindField {
            label: "Paste",
            group: "Clipboard",
            get: |m| &m.paste,
            set: |m, v| m.paste = v,
        },
        // Toggles / cycling
        MenuKeybindField {
            label: "Toggle",
            group: "Toggles",
            get: |m| &m.toggle,
            set: |m, v| m.toggle = v,
        },
        MenuKeybindField {
            label: "Toggle Filter",
            group: "Toggles",
            get: |m| &m.toggle_filter,
            set: |m, v| m.toggle_filter = v,
        },
        MenuKeybindField {
            label: "Cycle Forward",
            group: "Toggles",
            get: |m| &m.cycle_forward,
            set: |m, v| m.cycle_forward = v,
        },
        MenuKeybindField {
            label: "Cycle Backward",
            group: "Toggles",
            get: |m| &m.cycle_backward,
            set: |m, v| m.cycle_backward = v,
        },
        // Reordering
        MenuKeybindField {
            label: "Move Up",
            group: "Reordering",
            get: |m| &m.move_up,
            set: |m, v| m.move_up = v,
        },
        MenuKeybindField {
            label: "Move Down",
            group: "Reordering",
            get: |m| &m.move_down,
            set: |m, v| m.move_down = v,
        },
        // List management
        MenuKeybindField {
            label: "Add",
            group: "List Management",
            get: |m| &m.add,
            set: |m, v| m.add = v,
        },
        MenuKeybindField {
            label: "Edit",
            group: "List Management",
            get: |m| &m.edit,
            set: |m, v| m.edit = v,
        },
    ];
}

// Default keybind functions
fn default_navigate_up() -> String {
    "Up".to_string()
}
fn default_navigate_down() -> String {
    "Down".to_string()
}
fn default_navigate_left() -> String {
    "Left".to_string()
}
fn default_navigate_right() -> String {
    "Right".to_string()
}
fn default_page_up() -> String {
    "PageUp".to_string()
}
fn default_page_down() -> String {
    "PageDown".to_string()
}
fn default_home() -> String {
    "Home".to_string()
}
fn default_end() -> String {
    "End".to_string()
}
fn default_next_field() -> String {
    "Tab".to_string()
}
fn default_previous_field() -> String {
    "Shift+Tab".to_string()
}
fn default_select() -> String {
    "Enter".to_string()
}
fn default_cancel() -> String {
    "Esc".to_string()
}
fn default_save() -> String {
    "Ctrl+s".to_string()
}
fn default_delete() -> String {
    "Delete".to_string()
}
fn default_select_all() -> String {
    "Ctrl+A".to_string()
}
fn default_copy() -> String {
    "Ctrl+C".to_string()
}
fn default_cut() -> String {
    "Ctrl+X".to_string()
}
fn default_paste() -> String {
    "Ctrl+V".to_string()
}
fn default_toggle() -> String {
    "Space".to_string()
}
fn default_toggle_filter() -> String {
    "F".to_string()
}
fn default_cycle_forward() -> String {
    "Right".to_string()
}
fn default_cycle_backward() -> String {
    "Left".to_string()
}
fn default_move_up() -> String {
    "Shift+Up".to_string()
}
fn default_move_down() -> String {
    "Shift+Down".to_string()
}
fn default_add() -> String {
    "A".to_string()
}
fn default_edit() -> String {
    "E".to_string()
}

impl Default for MenuKeybinds {
    fn default() -> Self {
        Self {
            navigate_up: default_navigate_up(),
            navigate_down: default_navigate_down(),
            navigate_left: default_navigate_left(),
            navigate_right: default_navigate_right(),
            page_up: default_page_up(),
            page_down: default_page_down(),
            home: default_home(),
            end: default_end(),
            next_field: default_next_field(),
            previous_field: default_previous_field(),
            select: default_select(),
            cancel: default_cancel(),
            save: default_save(),
            delete: default_delete(),
            select_all: default_select_all(),
            copy: default_copy(),
            cut: default_cut(),
            paste: default_paste(),
            toggle: default_toggle(),
            toggle_filter: default_toggle_filter(),
            cycle_forward: default_cycle_forward(),
            cycle_backward: default_cycle_backward(),
            move_up: default_move_up(),
            move_down: default_move_down(),
            add: default_add(),
            edit: default_edit(),
        }
    }
}

impl MenuKeybinds {
    /// Resolve a KeyEvent to a MenuAction based on the current context
    pub fn resolve_action(
        &self,
        key: &crate::data::input::KeyEvent,
        context: crate::core::menu_actions::ActionContext,
    ) -> crate::core::menu_actions::MenuAction {
        use crate::core::menu_actions::{key_event_to_string, ActionContext, MenuAction};

        let key_str = key_event_to_string(*key);
        let key_lower = key_str.to_lowercase();

        // DEBUG: Log what we're resolving
        tracing::debug!(
            "🔍 resolve_action: key_str='{}', context={:?}",
            key_str,
            context
        );
        tracing::debug!(
            "   Config values: navigate_up='{}', navigate_down='{}', select='{}', cancel='{}'",
            self.navigate_up,
            self.navigate_down,
            self.select,
            self.cancel
        );

        // Special handling for BackTab (Shift+Tab)
        if matches!(key.code, KeyCode::BackTab)
            && (key_lower == self.previous_field.to_lowercase() || key_lower == "shift+tab")
        {
            return MenuAction::PreviousField;
        }

        // Context-specific bindings first (override general bindings)
        match context {
            _ => {}
        }

        // Global menu keybindings
        if key_lower == self.cancel.to_lowercase() {
            return MenuAction::Cancel;
        }
        if key_lower == self.save.to_lowercase() {
            return MenuAction::Save;
        }
        if key_lower == self.select.to_lowercase() {
            return MenuAction::Select;
        }
        if key_lower == self.delete.to_lowercase() {
            return MenuAction::Delete;
        }

        if key_lower == self.navigate_up.to_lowercase() {
            return MenuAction::NavigateUp;
        }
        if key_lower == self.navigate_down.to_lowercase() {
            return MenuAction::NavigateDown;
        }
        if key_lower == self.navigate_left.to_lowercase() {
            return MenuAction::NavigateLeft;
        }
        if key_lower == self.navigate_right.to_lowercase() {
            return MenuAction::NavigateRight;
        }
        if key_lower == self.page_up.to_lowercase() {
            return MenuAction::PageUp;
        }
        if key_lower == self.page_down.to_lowercase() {
            return MenuAction::PageDown;
        }
        if key_lower == self.home.to_lowercase() {
            return MenuAction::Home;
        }
        if key_lower == self.end.to_lowercase() {
            return MenuAction::End;
        }

        if key_lower == self.next_field.to_lowercase() {
            return MenuAction::NextField;
        }
        if key_lower == self.previous_field.to_lowercase() {
            return MenuAction::PreviousField;
        }

        if key_lower == self.toggle.to_lowercase() {
            return MenuAction::Toggle;
        }

        if key_lower == self.move_up.to_lowercase() {
            return MenuAction::MoveUp;
        }
        if key_lower == self.move_down.to_lowercase() {
            return MenuAction::MoveDown;
        }

        // Browser-only actions (don't trigger in forms where text input is needed)
        if matches!(context, ActionContext::Browser) {
            if key_lower == self.add.to_lowercase() {
                return MenuAction::Add;
            }
            if key_lower == self.edit.to_lowercase() {
                return MenuAction::Edit;
            }
            if key_lower == self.toggle_filter.to_lowercase() {
                return MenuAction::ToggleFilter;
            }
        }

        if key_lower == self.cycle_forward.to_lowercase() {
            return MenuAction::CycleForward;
        }
        if key_lower == self.cycle_backward.to_lowercase() {
            return MenuAction::CycleBackward;
        }

        // No matching keybind
        MenuAction::None
    }
}

impl KeyAction {
    /// Resolve a wire name to its action. Exact matches come from the canonical
    /// [`ACTIONS`](Self::ACTIONS) table; the only names handled outside the
    /// table are the `controller_wheel:<name>` prefix form and the
    /// `tts_pause_resume` legacy alias (both listed in `EXEMPT_ACTIONS`).
    pub fn from_str(action: &str) -> Option<Self> {
        // "controller_wheel" opens the default wheel;
        // "controller_wheel:<name>" opens a named [controller_wheels.<name>].
        // Prefix form can't be an exact table row, so match it first.
        if action == "controller_wheel" || action.starts_with("controller_wheel:") {
            return Some(Self::ControllerWheel);
        }
        // Legacy alias: kept for old configs, never offered in any editor.
        if action == "tts_pause_resume" {
            return Some(Self::TtsStop);
        }
        // "scroll_window_end:<name>[,<name>...]" scrolls the named windows;
        // the bare name falls back to the focused window. Prefix form, so it
        // is matched here rather than as a table row.
        if action == "scroll_window_end" || action.starts_with("scroll_window_end:") {
            return Some(Self::ScrollWindowEnd);
        }
        Self::ACTIONS
            .iter()
            .find(|d| d.name == action)
            .map(|d| d.action.clone())
    }
}

/// Consumes leading modifier tokens ("ctrl+", "control+", "alt+", "shift+") from an
/// already-lowercased bind string and returns the modifiers plus the untouched key
/// part. The key part is never split, so keypad spellings containing '+' survive.
fn strip_modifier_prefix(mut key_part: &str) -> (KeyModifiers, &str) {
    let mut modifiers = KeyModifiers::NONE;
    loop {
        if let Some(rest) = key_part
            .strip_prefix("ctrl+")
            .or_else(|| key_part.strip_prefix("control+"))
        {
            modifiers.ctrl = true;
            key_part = rest;
        } else if let Some(rest) = key_part.strip_prefix("alt+") {
            modifiers.alt = true;
            key_part = rest;
        } else if let Some(rest) = key_part.strip_prefix("shift+") {
            modifiers.shift = true;
            key_part = rest;
        } else {
            return (modifiers, key_part);
        }
    }
}

/// Rewrites legacy keypad spellings in a bind string to canonical word form —
/// "num_+" → "num_plus", "ctrl+num_." → "ctrl+num_decimal" — with modifiers
/// re-rendered in the same ctrl/shift/alt order `key_event_to_string` emits, so
/// normalized binds compare equal to rendered key events. Non-keypad binds are
/// returned unchanged apart from lowercasing.
pub fn canonicalize_keypad_bind(bind: &str) -> String {
    let lower = bind.to_lowercase();
    let (modifiers, key_part) = strip_modifier_prefix(&lower);
    if let Some(canonical) = KeyCode::from_keypad_name(key_part).and_then(KeyCode::keypad_name) {
        let mut out = String::new();
        if modifiers.ctrl {
            out.push_str("ctrl+");
        }
        if modifiers.shift {
            out.push_str("shift+");
        }
        if modifiers.alt {
            out.push_str("alt+");
        }
        out.push_str(canonical);
        return out;
    }
    lower
}

/// Parse a key string like "ctrl+f" or "num_1" into KeyCode and KeyModifiers
pub fn parse_key_string(key_str: &str) -> Option<(KeyCode, KeyModifiers)> {
    // Normalize to lowercase for consistent comparisons
    let key_str_lower = key_str.to_lowercase();
    let key_str = key_str_lower.as_str();

    // Strip modifier tokens from the front, then resolve whatever remains as one
    // piece. This is deliberately NOT a split('+'): legacy keypad spellings like
    // "num_+" contain a literal '+', and splitting made "ctrl+num_+" unparseable
    // (["ctrl", "num_", ""]). Prefix-stripping keeps the key part intact, so both
    // canonical "ctrl+num_plus" and legacy "ctrl+num_+" resolve.
    let (modifiers, key_part) = strip_modifier_prefix(key_str);

    // Parse the actual key
    let key_code = match key_part {
        // Special keys
        "enter" => KeyCode::Enter,
        "backspace" => KeyCode::Backspace,
        "delete" => KeyCode::Delete,
        "insert" => KeyCode::Insert,
        "tab" => KeyCode::Tab,
        "esc" | "escape" => KeyCode::Esc,
        "space" => KeyCode::Char(' '),
        "left" => KeyCode::Left,
        "right" => KeyCode::Right,
        "up" => KeyCode::Up,
        "down" => KeyCode::Down,
        "home" => KeyCode::Home,
        "end" => KeyCode::End,
        "page_up" | "pageup" => KeyCode::PageUp,
        "page_down" | "pagedown" => KeyCode::PageDown,

        // Numpad keys, bare or modified: canonical word form ("num_plus",
        // "ctrl+num_plus") and legacy symbol aliases ("num_+", "ctrl+num_+") all
        // arrive here intact because modifiers were prefix-stripped, not split.
        s if KeyCode::from_keypad_name(s).is_some() => {
            // Safe: the guard just proved this resolves.
            KeyCode::from_keypad_name(s)?
        }

        // Function keys
        "f1" => KeyCode::F(1),
        "f2" => KeyCode::F(2),
        "f3" => KeyCode::F(3),
        "f4" => KeyCode::F(4),
        "f5" => KeyCode::F(5),
        "f6" => KeyCode::F(6),
        "f7" => KeyCode::F(7),
        "f8" => KeyCode::F(8),
        "f9" => KeyCode::F(9),
        "f10" => KeyCode::F(10),
        "f11" => KeyCode::F(11),
        "f12" => KeyCode::F(12),

        // Single character
        s if s.len() == 1 => {
            let ch = s.chars().next().unwrap();
            KeyCode::Char(ch)
        }

        _ => return None,
    };

    Some((key_code, modifiers))
}

impl Config {
    /// Load common (global) keybinds that apply to all characters
    /// Returns: HashMap of global keybinds, or empty if file doesn't exist
    pub fn load_common_keybinds() -> Result<HashMap<String, KeyBindAction>> {
        let path = Self::common_keybinds_path()?;

        if !path.exists() {
            return Ok(HashMap::new());
        }

        let contents = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read common keybinds: {:?}", path))?;

        // Parse the entire TOML file to get the [user] section
        let toml_value: toml::Value =
            toml::from_str(&contents).context("Failed to parse common keybinds TOML")?;

        // Extract [user] section if it exists
        if let Some(user_section) = toml_value.get("user") {
            let keybinds: HashMap<String, KeyBindAction> = user_section
                .clone()
                .try_into()
                .context("Failed to parse [user] section from common keybinds")?;
            Ok(keybinds)
        } else {
            Ok(HashMap::new())
        }
    }

    /// Load keybinds for a character, merging global + character-specific
    /// Character-specific keybinds override global ones with the same key
    pub fn load_keybinds(character: Option<&str>) -> Result<HashMap<String, KeyBindAction>> {
        // Start with global/common keybinds
        let mut keybinds = Self::load_common_keybinds()?;

        // Load character-specific keybinds
        let keybinds_path = Self::keybinds_path(character)?;

        if keybinds_path.exists() {
            let contents =
                fs::read_to_string(&keybinds_path).context("Failed to read keybinds.toml")?;

            // Parse the entire TOML file to get the [user] section
            let toml_value: toml::Value =
                toml::from_str(&contents).context("Failed to parse keybinds.toml")?;

            // Extract [user] section if it exists
            if let Some(user_section) = toml_value.get("user") {
                let character_keybinds: HashMap<String, KeyBindAction> = user_section
                    .clone()
                    .try_into()
                    .context("Failed to parse [user] section")?;
                // Character keybinds override global (HashMap::extend)
                keybinds.extend(character_keybinds);
            }
        } else if keybinds.is_empty() {
            // No global and no character keybinds - use embedded defaults
            keybinds = toml::from_str(DEFAULT_KEYBINDS).unwrap_or_else(|_| default_keybinds());
        }

        Ok(keybinds)
    }

    /// Load only character-specific keybinds (not merged with global)
    /// Returns: HashMap of character keybinds, or empty if file doesn't exist
    pub fn load_character_keybinds_only(
        character: Option<&str>,
    ) -> Result<HashMap<String, KeyBindAction>> {
        let keybinds_path = Self::keybinds_path(character)?;

        if !keybinds_path.exists() {
            return Ok(HashMap::new());
        }

        let contents = fs::read_to_string(&keybinds_path)
            .with_context(|| format!("Failed to read character keybinds: {:?}", keybinds_path))?;

        // Parse the entire TOML file to get the [user] section
        let toml_value: toml::Value =
            toml::from_str(&contents).context("Failed to parse character keybinds TOML")?;

        // Extract [user] section if it exists
        if let Some(user_section) = toml_value.get("user") {
            let keybinds: HashMap<String, KeyBindAction> = user_section
                .clone()
                .try_into()
                .context("Failed to parse [user] section from character keybinds")?;
            Ok(keybinds)
        } else {
            Ok(HashMap::new())
        }
    }

    /// Resolve which controller.toml a save targets: the global file, or a
    /// character's override file. The single scope→path decision shared by
    /// every controller saver.
    fn controller_save_path(
        is_global: bool,
        character: Option<&str>,
    ) -> Result<std::path::PathBuf> {
        if is_global {
            Self::common_controller_path()
        } else {
            Self::controller_path(character)
        }
    }

    /// Load a controller.toml (global or character) as a plain
    /// `toml::value::Table` for the section savers (creating the parent dir
    /// when the file is absent). A file that fails to parse yields an empty
    /// table rather than an error so a single bad edit can't wedge every
    /// controller save.
    fn load_controller_table(
        is_global: bool,
        character: Option<&str>,
    ) -> Result<(std::path::PathBuf, toml::value::Table)> {
        let path = Self::controller_save_path(is_global, character)?;
        let table = if path.exists() {
            let contents = fs::read_to_string(&path)
                .with_context(|| format!("Failed to read controller file: {:?}", path))?;
            toml::from_str(&contents).unwrap_or_else(|_| toml::value::Table::new())
        } else {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("Failed to create directory: {:?}", parent))?;
            }
            toml::value::Table::new()
        };
        Ok((path, table))
    }

    /// Serialize and atomically write a controller.toml table.
    fn write_controller_table(path: &std::path::Path, table: &toml::value::Table) -> Result<()> {
        let contents =
            toml::to_string_pretty(table).context("Failed to serialize controller config")?;
        write_atomic(path, contents)
            .with_context(|| format!("Failed to write controller file: {:?}", path))?;
        Ok(())
    }

    /// The controller config layers as raw TOML text, base first: the global
    /// layer (the on-disk `global/controller.toml`, or the shipped default
    /// when it hasn't been extracted yet) followed by the character's
    /// override file when one exists. Each loader delegates to the matching
    /// pure `merge_*`/`last_*` helper below, which folds these layers so the
    /// merge rules stay filesystem-free and unit-testable.
    fn controller_layers(character: Option<&str>) -> Vec<String> {
        let mut layers = Vec::with_capacity(2);
        // Global base: prefer the extracted file, fall back to the shipped
        // default so a fresh install still gets the built-in wheel/binds.
        match Self::common_controller_path().ok().filter(|p| p.exists()) {
            Some(path) => match fs::read_to_string(&path) {
                Ok(text) => layers.push(text),
                Err(err) => {
                    tracing::warn!("Failed to read controller file {:?}: {}", path, err);
                    layers.push(DEFAULT_CONTROLLER.to_string());
                }
            },
            None => layers.push(DEFAULT_CONTROLLER.to_string()),
        }
        // Character override layer (optional).
        if let Some(path) = Self::controller_path(character).ok().filter(|p| p.exists()) {
            match fs::read_to_string(&path) {
                Ok(text) => layers.push(text),
                Err(err) => {
                    tracing::warn!("Failed to read character controller {:?}: {}", path, err)
                }
            }
        }
        layers
    }

    /// Migrate one controller.toml file from the legacy `[controller_shift]`
    /// bank to composite modifier keys, in place. A no-op when the file is
    /// absent, unreadable, has no shift table, or is already migrated (the
    /// marker guards re-runs). Failures are logged and swallowed — a bad
    /// migration must never wedge startup, and the merge/resolve paths still
    /// read whatever is on disk.
    fn migrate_controller_file(path: &std::path::Path) {
        if !path.exists() {
            return;
        }
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(err) => {
                tracing::warn!("Controller migration: failed to read {:?}: {}", path, err);
                return;
            }
        };
        if let Some(migrated) = migrate_controller_shift_text(&text) {
            match write_atomic(path, migrated) {
                Ok(()) => tracing::info!(
                    "Migrated legacy [controller_shift] to modifier keys in {:?}",
                    path
                ),
                Err(err) => {
                    tracing::warn!("Controller migration: failed to write {:?}: {}", path, err)
                }
            }
        }
    }

    /// One-time migration entry point: fold the legacy `[controller_shift]`
    /// bank into composite modifier keys for the global controller.toml and
    /// the given character's override file. Idempotent (marker-guarded), so
    /// it is safe to call on every load; runs before the binds are read.
    pub fn migrate_controller_shift_layers(character: Option<&str>) {
        if let Ok(path) = Self::common_controller_path() {
            Self::migrate_controller_file(&path);
        }
        if character.is_some() {
            if let Ok(path) = Self::controller_path(character) {
                Self::migrate_controller_file(&path);
            }
        }
    }

    /// Load the radial default-wheel slices from `[[controller_wheel]]`,
    /// global base with the character's override winning wholesale (the ring
    /// is one array, so a character that defines it replaces it entirely).
    pub fn load_controller_wheel(character: Option<&str>) -> Result<Vec<WheelSlice>> {
        let slices_from = |contents: &str| -> Option<Vec<WheelSlice>> {
            let toml_value: toml::Value = toml::from_str(contents).ok()?;
            toml_value.get("controller_wheel")?.clone().try_into().ok()
        };
        // Last layer that defines the ring wins (character over global).
        Ok(
            last_controller_value(&Self::controller_layers(character), slices_from)
                .unwrap_or_default(),
        )
    }

    /// Load the phone's touch wheel from `[touch_wheel]` (character over
    /// global, like the controller wheels). Empty when unset — the phone
    /// then falls back to its built-in default ring.
    pub fn load_touch_wheel(character: Option<&str>) -> Result<Vec<WheelSlice>> {
        let slices_from = |contents: &str| -> Option<Vec<WheelSlice>> {
            let toml_value: toml::Value = toml::from_str(contents).ok()?;
            toml_value
                .get("touch_wheel")?
                .get("slices")?
                .clone()
                .try_into()
                .ok()
        };
        Ok(
            last_controller_value(&Self::controller_layers(character), slices_from)
                .unwrap_or_default(),
        )
    }

    /// Replace the touch wheel's slice list in the controller config
    /// (character scope when a character is given, else global). An empty
    /// list clears it (the phone reverts to its built-in default).
    pub fn save_touch_wheel(
        slices: &[WheelSlice],
        is_global: bool,
        character: Option<&str>,
    ) -> Result<()> {
        let (path, mut toml_table) = Self::load_controller_table(is_global, character)?;
        let section = toml_table
            .entry("touch_wheel".to_string())
            .or_insert_with(|| toml::Value::Table(toml::value::Table::new()));
        if let toml::Value::Table(table) = section {
            table.insert(
                "slices".to_string(),
                toml::Value::try_from(slices).context("Failed to serialize touch wheel")?,
            );
        }
        Self::write_controller_table(&path, &toml_table)
    }

    /// Load the overlay legend's curated entries from
    /// `[controller_overlay] buttons`: button names, with a `shift/` prefix
    /// for shift-layer entries. The character's list, if present, replaces
    /// the global one wholesale.
    pub fn load_controller_overlay(character: Option<&str>) -> Result<Vec<String>> {
        let list_from = |contents: &str| -> Option<Vec<String>> {
            let toml_value: toml::Value = toml::from_str(contents).ok()?;
            toml_value
                .get("controller_overlay")?
                .get("buttons")?
                .clone()
                .try_into()
                .ok()
        };
        Ok(
            last_controller_value(&Self::controller_layers(character), list_from)
                .unwrap_or_default(),
        )
    }

    /// Load the rumble event map from `[controller_rumble]`. The character's
    /// section, if present, replaces the global one wholesale.
    pub fn load_controller_rumble(character: Option<&str>) -> Result<RumbleConfig> {
        let section_from = |contents: &str| -> Option<RumbleConfig> {
            let toml_value: toml::Value = toml::from_str(contents).ok()?;
            toml_value.get("controller_rumble")?.clone().try_into().ok()
        };
        Ok(
            last_controller_value(&Self::controller_layers(character), section_from)
                .unwrap_or_default(),
        )
    }

    /// Load the input-feel tuning from `[controller_tuning]`. The character's
    /// section, if present, replaces the global one wholesale.
    pub fn load_controller_tuning(character: Option<&str>) -> Result<TuningConfig> {
        let section_from = |contents: &str| -> Option<TuningConfig> {
            let toml_value: toml::Value = toml::from_str(contents).ok()?;
            toml_value.get("controller_tuning")?.clone().try_into().ok()
        };
        Ok(
            last_controller_value(&Self::controller_layers(character), section_from)
                .unwrap_or_default(),
        )
    }

    /// Load the named wheels from `[controller_wheels.<name>]` arrays
    /// (bound via "controller_wheel:<name>"). Merged by name: a character's
    /// wheel of a given name overrides the global one, other names fall
    /// through to global.
    pub fn load_controller_wheels(
        character: Option<&str>,
    ) -> Result<HashMap<String, Vec<WheelSlice>>> {
        Ok(merge_controller_named_layers(
            "controller_wheels",
            &Self::controller_layers(character),
        ))
    }

    /// Load per-wheel metadata from `[controller_wheels_meta.<name>]`
    /// (button/stick). Merged by name (character overrides global). Absent
    /// in both = empty map = today's behavior.
    pub fn load_controller_wheels_meta(
        character: Option<&str>,
    ) -> Result<HashMap<String, WheelMeta>> {
        Ok(merge_controller_named_layers(
            "controller_wheels_meta",
            &Self::controller_layers(character),
        ))
    }

    /// The slice list at a folder path within a wheel. Key "" is the
    /// default wheel (`[[controller_wheel]]`, falling back to
    /// `[controller_wheels.default]`), anything else a named wheel.
    /// Canonical lookup shared by the GUI wheel and remote clients.
    pub fn wheel_level_slices(&self, key: &str, path: &[usize]) -> Option<&Vec<WheelSlice>> {
        let mut level = if key.is_empty() {
            if self.controller_wheel.is_empty() {
                self.controller_wheels.get("default")?
            } else {
                &self.controller_wheel
            }
        } else if key == TOUCH_WHEEL_KEY {
            // The phone's touch wheel is its own config field, not a
            // [controller_wheels.<name>] entry. It ships to the client as the
            // reserved "touch" named wheel, so a pick comes back under that
            // key and must resolve against the list the phone actually
            // rendered — otherwise an edited command silently keeps firing
            // whatever the stale lookup found (or nothing at all).
            &self.touch_wheel
        } else {
            self.controller_wheels.get(key)?
        };
        for &index in path {
            level = &level.get(index)?.slices;
        }
        Some(level)
    }

    /// Resolve a wheel pick from a remote client: `path` indexes down to
    /// a leaf slice, whose non-empty command is returned. Folder slices,
    /// None-type dead zones, and empty commands resolve to None (nothing
    /// to fire) — a dead zone is inert everywhere a wheel renders.
    pub fn wheel_pick_command(&self, key: &str, path: &[usize]) -> Option<String> {
        let (&leaf, folders) = path.split_last()?;
        let slice = self.wheel_level_slices(key, folders)?.get(leaf)?;
        (!slice.is_folder() && !slice.is_none_type() && !slice.command.is_empty())
            .then(|| slice.command.clone())
    }

    /// Load controller (gamepad) bindings from the `[controller]` section,
    /// merged by key: the global layer is the base and a character's
    /// controller.toml overrides individual keys, with unset keys falling
    /// through to global. Keys are canonical bind keys — a bare button
    /// (`south`) or a composite modifier combo (`l2+dpad_down`). Falls back
    /// to the shipped defaults when neither layer has the section.
    pub fn load_controller_binds(
        character: Option<&str>,
    ) -> Result<HashMap<String, KeyBindAction>> {
        Ok(merge_controller_bind_layers(
            "controller",
            &Self::controller_layers(character),
        ))
    }

    /// Save keybinds to keybinds.toml for a character
    pub(crate) fn save_keybinds(&self, character: Option<&str>) -> Result<()> {
        let keybinds_path = Self::keybinds_path(character)?;
        let contents =
            toml::to_string_pretty(&self.keybinds).context("Failed to serialize keybinds")?;
        write_atomic(&keybinds_path, contents).context("Failed to write keybinds.toml")?;
        Ok(())
    }

    /// Save a single keybind to the appropriate file based on scope
    ///
    /// # Arguments
    /// * `key` - The key combo (e.g., "f5", "ctrl+e")
    /// * `action` - The keybind action
    /// * `is_global` - If true, save to global/keybinds.toml; if false, save to character profile
    /// * `character` - Character name (required if is_global is false)
    pub fn save_single_keybind(
        key: &str,
        action: &KeyBindAction,
        is_global: bool,
        character: Option<&str>,
    ) -> Result<()> {
        let path = if is_global {
            Self::common_keybinds_path()?
        } else {
            Self::keybinds_path(character)?
        };

        // Load existing content or create new
        let mut toml_table: toml::value::Table = if path.exists() {
            let contents = fs::read_to_string(&path)
                .with_context(|| format!("Failed to read keybinds file: {:?}", path))?;
            toml::from_str(&contents).unwrap_or_else(|_| toml::value::Table::new())
        } else {
            // Ensure parent directory exists
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("Failed to create directory: {:?}", parent))?;
            }
            toml::value::Table::new()
        };

        // Get or create [user] section
        let user_section = toml_table
            .entry("user".to_string())
            .or_insert_with(|| toml::Value::Table(toml::value::Table::new()));

        if let toml::Value::Table(user_table) = user_section {
            // Convert KeyBindAction to TOML value
            let action_value = match action {
                KeyBindAction::Action(a) => toml::Value::String(a.clone()),
                KeyBindAction::Macro(m) => {
                    let mut macro_table = toml::value::Table::new();
                    macro_table.insert(
                        "macro_text".to_string(),
                        toml::Value::String(m.macro_text.clone()),
                    );
                    toml::Value::Table(macro_table)
                }
            };
            user_table.insert(key.to_string(), action_value);
        }

        // Write back to file
        let contents =
            toml::to_string_pretty(&toml_table).context("Failed to serialize keybinds")?;
        write_atomic(&path, contents)
            .with_context(|| format!("Failed to write keybinds file: {:?}", path))?;

        tracing::info!(
            "Saved keybind '{}' to {} keybinds file: {:?}",
            key,
            if is_global { "global" } else { "character" },
            path
        );

        Ok(())
    }

    /// Persist the full [menu] keybinds table to the scope's keybinds.toml,
    /// leaving other sections ([user], [app], ...) untouched. Menu keybinds
    /// are a fixed 26-field struct (not an add/delete map), so the editor
    /// always writes the whole set — the read-modify-write mirrors
    /// `save_single_keybind`. Global writes global/keybinds.toml; character
    /// writes the profile keybinds.toml.
    pub fn save_menu_keybinds(
        menu: &MenuKeybinds,
        is_global: bool,
        character: Option<&str>,
    ) -> Result<()> {
        let path = if is_global {
            Self::common_keybinds_path()?
        } else {
            Self::keybinds_path(character)?
        };

        let mut toml_table: toml::value::Table = if path.exists() {
            let contents = fs::read_to_string(&path)
                .with_context(|| format!("Failed to read keybinds file: {:?}", path))?;
            toml::from_str(&contents).unwrap_or_else(|_| toml::value::Table::new())
        } else {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("Failed to create directory: {:?}", parent))?;
            }
            toml::value::Table::new()
        };

        // Replace the [menu] section wholesale with the serialized struct.
        let menu_value =
            toml::Value::try_from(menu).context("Failed to serialize menu keybinds")?;
        toml_table.insert("menu".to_string(), menu_value);

        let contents =
            toml::to_string_pretty(&toml_table).context("Failed to serialize keybinds")?;
        write_atomic(&path, contents)
            .with_context(|| format!("Failed to write keybinds file: {:?}", path))?;

        tracing::info!(
            "Saved menu keybinds to {} keybinds file: {:?}",
            if is_global { "global" } else { "character" },
            path
        );
        Ok(())
    }

    /// Delete a single keybind from the appropriate file based on scope
    ///
    /// # Arguments
    /// * `key` - The key combo to delete
    /// * `is_global` - If true, delete from global/keybinds.toml; if false, from character profile
    /// * `character` - Character name (required if is_global is false)
    pub fn delete_single_keybind(
        key: &str,
        is_global: bool,
        character: Option<&str>,
    ) -> Result<()> {
        let path = if is_global {
            Self::common_keybinds_path()?
        } else {
            Self::keybinds_path(character)?
        };

        if !path.exists() {
            tracing::warn!(
                "Cannot delete keybind '{}' - file does not exist: {:?}",
                key,
                path
            );
            return Ok(());
        }

        let contents = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read keybinds file: {:?}", path))?;

        let mut toml_table: toml::value::Table = toml::from_str(&contents)
            .with_context(|| format!("Failed to parse keybinds file: {:?}", path))?;

        // Get [user] section and remove the key
        if let Some(toml::Value::Table(user_table)) = toml_table.get_mut("user") {
            if user_table.remove(key).is_some() {
                // Write back to file
                let contents =
                    toml::to_string_pretty(&toml_table).context("Failed to serialize keybinds")?;
                write_atomic(&path, contents)
                    .with_context(|| format!("Failed to write keybinds file: {:?}", path))?;

                tracing::info!(
                    "Deleted keybind '{}' from {} keybinds file: {:?}",
                    key,
                    if is_global { "global" } else { "character" },
                    path
                );
            } else {
                tracing::warn!(
                    "Keybind '{}' not found in [user] section of {:?}",
                    key,
                    path
                );
            }
        } else {
            tracing::warn!(
                "No [user] section found in {:?} - cannot delete keybind '{}'",
                path,
                key
            );
        }

        Ok(())
    }

    /// Validate app keybinds and log warnings for any issues
    fn validate_app_keybinds(keybinds: &AppKeybinds) {
        // Check each critical global keybind
        if keybinds.quit.is_empty() {
            tracing::warn!("Global keybind 'quit' is empty - application may be difficult to exit");
        } else if parse_key_string(&keybinds.quit).is_none() {
            tracing::warn!(
                "Global keybind 'quit' has invalid value: '{}' - using default 'ctrl+c'",
                keybinds.quit
            );
        }

        if keybinds.start_search.is_empty() {
            tracing::warn!("Global keybind 'start_search' is empty - search feature disabled");
        } else if parse_key_string(&keybinds.start_search).is_none() {
            tracing::warn!(
                "Global keybind 'start_search' has invalid value: '{}'",
                keybinds.start_search
            );
        }

        if keybinds.close_window.is_empty() {
            tracing::warn!(
                "Global keybind 'close_window' is empty - may not be able to close dialogs"
            );
        } else if parse_key_string(&keybinds.close_window).is_none() {
            tracing::warn!(
                "Global keybind 'close_window' has invalid value: '{}'",
                keybinds.close_window
            );
        }

        if keybinds.next_search_match.is_empty() {
            tracing::debug!("Global keybind 'next_search_match' is empty");
        } else if parse_key_string(&keybinds.next_search_match).is_none() {
            tracing::warn!(
                "Global keybind 'next_search_match' has invalid value: '{}'",
                keybinds.next_search_match
            );
        }

        if keybinds.prev_search_match.is_empty() {
            tracing::debug!("Global keybind 'prev_search_match' is empty");
        } else if parse_key_string(&keybinds.prev_search_match).is_none() {
            tracing::warn!(
                "Global keybind 'prev_search_match' has invalid value: '{}'",
                keybinds.prev_search_match
            );
        }
    }

    /// Load common (global) app keybinds from global/keybinds.toml [app] section
    /// Returns: AppKeybinds from global, or default if file doesn't exist
    fn load_common_app_keybinds() -> Result<AppKeybinds> {
        let path = Self::common_keybinds_path()?;

        if !path.exists() {
            return Ok(AppKeybinds::default());
        }

        let contents = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read common keybinds: {:?}", path))?;

        let toml_value: toml::Value =
            toml::from_str(&contents).context("Failed to parse common keybinds TOML")?;

        // Try [app] section first
        if let Some(app_section) = toml_value.get("app") {
            let app_keybinds: AppKeybinds = app_section
                .clone()
                .try_into()
                .context("Failed to parse [app] section from common keybinds")?;
            Ok(app_keybinds)
        } else if let Some(global_section) = toml_value.get("global") {
            // Backward compatibility
            tracing::warn!("Using deprecated [global] section in global keybinds.toml - please rename to [app]");
            let app_keybinds: AppKeybinds = global_section
                .clone()
                .try_into()
                .context("Failed to parse [global] section from common keybinds")?;
            Ok(app_keybinds)
        } else {
            Ok(AppKeybinds::default())
        }
    }

    /// Load app keybinds, checking character file first, then global, then defaults
    /// For backward compatibility, also checks for deprecated [global] section
    pub fn load_app_keybinds(character: Option<&str>) -> Result<AppKeybinds> {
        // First, try character-specific keybinds
        let keybinds_path = Self::keybinds_path(character)?;

        if keybinds_path.exists() {
            let contents =
                fs::read_to_string(&keybinds_path).context("Failed to read keybinds.toml")?;

            let toml_value: toml::Value =
                toml::from_str(&contents).context("Failed to parse keybinds.toml")?;

            // Check if character file has [app] or [global] section
            if let Some(app_section) = toml_value.get("app") {
                let app_keybinds: AppKeybinds = app_section
                    .clone()
                    .try_into()
                    .context("Failed to parse [app] section")?;
                Self::validate_app_keybinds(&app_keybinds);
                return Ok(app_keybinds);
            } else if let Some(global_section) = toml_value.get("global") {
                tracing::warn!(
                    "Using deprecated [global] section in keybinds.toml - please rename to [app]"
                );
                let app_keybinds: AppKeybinds = global_section
                    .clone()
                    .try_into()
                    .context("Failed to parse [global] section")?;
                Self::validate_app_keybinds(&app_keybinds);
                return Ok(app_keybinds);
            }
            // Character file exists but has no [app] section - fall through to global
        }

        // Try global keybinds
        let app_keybinds = Self::load_common_app_keybinds()?;
        Self::validate_app_keybinds(&app_keybinds);
        Ok(app_keybinds)
    }

    /// Load common (global) menu keybinds from global/keybinds.toml [menu] section
    /// Returns: MenuKeybinds from global, or default if file doesn't exist
    fn load_common_menu_keybinds() -> Result<MenuKeybinds> {
        let path = Self::common_keybinds_path()?;

        if !path.exists() {
            return Ok(MenuKeybinds::default());
        }

        let contents = fs::read_to_string(&path)
            .with_context(|| format!("Failed to read common keybinds: {:?}", path))?;

        let toml_value: toml::Value =
            toml::from_str(&contents).context("Failed to parse common keybinds TOML")?;

        if let Some(menu_section) = toml_value.get("menu") {
            let menu_keybinds: MenuKeybinds = menu_section
                .clone()
                .try_into()
                .context("Failed to parse [menu] section from common keybinds")?;
            Ok(menu_keybinds.normalized())
        } else {
            Ok(MenuKeybinds::default())
        }
    }

    /// Load menu keybinds, checking character file first, then global, then defaults
    pub fn load_menu_keybinds(character: Option<&str>) -> Result<MenuKeybinds> {
        tracing::debug!("load_menu_keybinds() called for character: {:?}", character);

        // First, try character-specific keybinds
        let keybinds_path = Self::keybinds_path(character)?;

        if keybinds_path.exists() {
            let contents =
                fs::read_to_string(&keybinds_path).context("Failed to read keybinds.toml")?;

            let toml_value: toml::Value =
                toml::from_str(&contents).context("Failed to parse keybinds.toml")?;

            // Check if character file has [menu] section
            if let Some(menu_section) = toml_value.get("menu") {
                tracing::debug!("Found [menu] section in character keybinds");
                let menu_keybinds: MenuKeybinds = menu_section
                    .clone()
                    .try_into()
                    .context("Failed to parse [menu] section")?;
                return Ok(menu_keybinds.normalized());
            }
            // Character file exists but has no [menu] section - fall through to global
        }

        // Try global keybinds
        Self::load_common_menu_keybinds()
    }
}

/// Get default keybindings (based on ProfanityFE defaults)
pub fn default_keybinds() -> HashMap<String, KeyBindAction> {
    let mut map = HashMap::new();

    // Quick switcher (GUI): windows, commands, layouts, settings.
    map.insert(
        "ctrl+k".to_string(),
        KeyBindAction::Action("quick_switcher".to_string()),
    );

    // Basic command input
    map.insert(
        "enter".to_string(),
        KeyBindAction::Action("send_command".to_string()),
    );
    map.insert(
        "left".to_string(),
        KeyBindAction::Action("cursor_left".to_string()),
    );
    map.insert(
        "right".to_string(),
        KeyBindAction::Action("cursor_right".to_string()),
    );
    map.insert(
        "ctrl+left".to_string(),
        KeyBindAction::Action("cursor_word_left".to_string()),
    );
    map.insert(
        "ctrl+right".to_string(),
        KeyBindAction::Action("cursor_word_right".to_string()),
    );
    map.insert(
        "home".to_string(),
        KeyBindAction::Action("cursor_home".to_string()),
    );
    map.insert(
        "end".to_string(),
        KeyBindAction::Action("cursor_end".to_string()),
    );
    map.insert(
        "backspace".to_string(),
        KeyBindAction::Action("cursor_backspace".to_string()),
    );
    map.insert(
        "delete".to_string(),
        KeyBindAction::Action("cursor_delete".to_string()),
    );

    // Window management
    map.insert(
        "tab".to_string(),
        KeyBindAction::Action("switch_current_window".to_string()),
    );
    map.insert(
        "alt+page_up".to_string(),
        KeyBindAction::Action("scroll_current_window_up_one".to_string()),
    );
    map.insert(
        "alt+page_down".to_string(),
        KeyBindAction::Action("scroll_current_window_down_one".to_string()),
    );
    map.insert(
        "page_up".to_string(),
        KeyBindAction::Action("scroll_current_window_up_page".to_string()),
    );
    map.insert(
        "page_down".to_string(),
        KeyBindAction::Action("scroll_current_window_down_page".to_string()),
    );

    // Command history
    map.insert(
        "up".to_string(),
        KeyBindAction::Action("previous_command".to_string()),
    );
    map.insert(
        "down".to_string(),
        KeyBindAction::Action("next_command".to_string()),
    );

    // Search
    map.insert(
        "ctrl+f".to_string(),
        KeyBindAction::Action("start_search".to_string()),
    );
    map.insert(
        "ctrl+page_up".to_string(),
        KeyBindAction::Action("prev_search_match".to_string()),
    );
    map.insert(
        "ctrl+page_down".to_string(),
        KeyBindAction::Action("next_search_match".to_string()),
    );

    // Debug/Performance
    map.insert(
        "f12".to_string(),
        KeyBindAction::Action("toggle_performance_stats".to_string()),
    );

    // Numpad movement macros
    map.insert(
        "num_1".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "sw\r".to_string(),
        }),
    );
    map.insert(
        "num_2".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "s\r".to_string(),
        }),
    );
    map.insert(
        "num_3".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "se\r".to_string(),
        }),
    );
    map.insert(
        "num_4".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "w\r".to_string(),
        }),
    );
    map.insert(
        "num_5".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "out\r".to_string(),
        }),
    );
    map.insert(
        "num_6".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "e\r".to_string(),
        }),
    );
    map.insert(
        "num_7".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "nw\r".to_string(),
        }),
    );
    map.insert(
        "num_8".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "n\r".to_string(),
        }),
    );
    map.insert(
        "num_9".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "ne\r".to_string(),
        }),
    );
    map.insert(
        "num_0".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "down\r".to_string(),
        }),
    );
    map.insert(
        "num_decimal".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "up\r".to_string(),
        }),
    );
    map.insert(
        "num_plus".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "look\r".to_string(),
        }),
    );
    map.insert(
        "num_minus".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "info\r".to_string(),
        }),
    );
    map.insert(
        "num_multiply".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "exp\r".to_string(),
        }),
    );
    map.insert(
        "num_divide".to_string(),
        KeyBindAction::Macro(MacroAction {
            macro_text: "health\r".to_string(),
        }),
    );

    // Numpad keys accept any modifier combination: "ctrl+num_8", "alt+num_divide",
    // "ctrl+alt+num_plus". This relies on the canonical word-form names above - a
    // literal '+' in a key name would collide with the modifier separator.
    //
    // Shift+numpad works too, with one caveat: Windows temporarily overrides NumLock
    // while Shift is held, so the numpad reports its navigation twin (Shift+num_8
    // arrives as Up). We recover the numpad identity from the console's ENHANCED_KEY
    // flag, but the recovered key is indistinguishable from the same physical key
    // pressed with NumLock off.

    map
}

// ── Legacy shift-layer migration ────────────────────────────────────────

/// Marker key stamped into `[controller]` once the legacy `[controller_shift]`
/// bank has been folded into composite modifier keys. Its presence makes
/// migration idempotent: a re-run is a no-op, so we never double-prefix a
/// bind or re-stack after the user has since edited things. It is filtered
/// out on load so it never appears as a phantom button binding.
pub(crate) const CONTROLLER_MIGRATED_MARKER: &str = "_shift_migrated";

/// Fold a legacy `[controller_shift]` layer into composite modifier keys.
///
/// Pure text→text so it is filesystem-free and unit-testable; the file
/// driver (`migrate_controller_file`) just supplies/writes the string.
/// Returns `Some(new_text)` when a migration was performed, `None` when
/// there was nothing to do (no shift table, or already migrated) so the
/// caller can skip the write.
///
/// Transform, given the button(s) declared `controller_shift` in
/// `[controller]` (the implicit modifier — normally just `l2`):
///  * each `[controller_shift]` entry `btn = val` becomes
///    `"<modifier>+btn" = val` in `[controller]` (canonical key order);
///  * each shift-declaring button flips from `controller_shift` to
///    `controller_modifier`;
///  * `[controller_shift]` is removed and the marker is stamped.
///
/// If `[controller_shift]` exists but no button declares `controller_shift`
/// (an orphaned bank), we fall back to `l2` as the modifier and also declare
/// it — otherwise those binds would become unreachable. Comments and the
/// `[[controller_wheel]]` arrays are preserved (toml_edit round-trip).
pub(crate) fn migrate_controller_shift_text(text: &str) -> Option<String> {
    use toml_edit::{DocumentMut, Item, Table, Value};

    let mut doc = text.parse::<DocumentMut>().ok()?;

    // Nothing to migrate without a shift table.
    if doc.get("controller_shift").is_none() {
        return None;
    }
    // Idempotent: already migrated (marker present in [controller]).
    if doc
        .get("controller")
        .and_then(Item::as_table)
        .map(|t| t.contains_key(CONTROLLER_MIGRATED_MARKER))
        .unwrap_or(false)
    {
        return None;
    }

    // Which buttons act as the shift modifier in [controller]?
    let mut modifier_buttons: Vec<String> = Vec::new();
    if let Some(base) = doc.get("controller").and_then(Item::as_table) {
        for (btn, item) in base.iter() {
            if item.as_str() == Some("controller_shift") {
                modifier_buttons.push(btn.to_string());
            }
        }
    }
    // Orphaned shift bank (no declaring button): fall back to the historical
    // default so the binds survive, and declare l2 as the modifier below.
    let orphaned = modifier_buttons.is_empty();
    if orphaned {
        modifier_buttons.push("l2".to_string());
    }

    // Snapshot the shift entries before mutating the document.
    let shift_entries: Vec<(String, Value)> = doc
        .get("controller_shift")
        .and_then(Item::as_table)
        .map(|t| {
            t.iter()
                .filter_map(|(k, v)| v.as_value().map(|v| (k.to_string(), v.clone())))
                .collect()
        })
        .unwrap_or_default();

    // Ensure a [controller] table exists to write into.
    if doc.get("controller").is_none() {
        doc["controller"] = Item::Table(Table::new());
    }
    let base = doc["controller"].as_table_mut()?;

    // Flip each declaring button to controller_modifier (and declare the
    // fallback l2 if the bank was orphaned).
    for btn in &modifier_buttons {
        base.insert(btn, toml_edit::value("controller_modifier"));
    }

    // Fold shift entries into composite keys. A single modifier is the common
    // case; if several buttons were all `controller_shift`, each gets its own
    // composite (any of them chords the same way, matching old behavior where
    // holding any shift button flipped the bank).
    for (btn, val) in &shift_entries {
        for modifier in &modifier_buttons {
            let key = ControllerBindKey::new(btn.clone(), [modifier.clone()]).canonical();
            base.insert(&key, Item::Value(val.clone()));
        }
    }

    // Stamp the marker and drop the legacy table.
    base.insert(CONTROLLER_MIGRATED_MARKER, toml_edit::value(true));
    doc.remove("controller_shift");

    Some(doc.to_string())
}

// ── Pure controller-layer merge helpers ────────────────────────────────
// The controller loaders read one or two raw TOML layer strings (global
// base, then optional character override) and fold them per the section's
// merge rule. Factoring the fold out here keeps the rules filesystem-free
// and unit-testable; the loaders in `impl Config` just supply the layers.

/// Map-merge a `[table]` of `key = value` entries across layers: later
/// layers (the character override) win per key, unset keys fall through to
/// the base. A layer that doesn't parse or lacks the table contributes
/// nothing. Used for `[controller]` / `[controller_shift]` binds.
fn merge_controller_bind_layers(
    section: &str,
    layers: &[String],
) -> HashMap<String, KeyBindAction> {
    let mut merged: HashMap<String, KeyBindAction> = HashMap::new();
    for text in layers {
        let binds: HashMap<String, KeyBindAction> = toml::from_str::<toml::Value>(text)
            .ok()
            .and_then(|v| v.get(section).cloned())
            // Strip the migration marker at the Value level BEFORE converting:
            // it is a bool, so leaving it in fails the whole-table try_into and
            // silently drops every binding.
            .map(strip_migration_marker)
            .and_then(|t| t.try_into().ok())
            .unwrap_or_default();
        merged.extend(binds);
    }
    merged
}

/// Remove the migration marker key from a `[controller]` table Value so it
/// never reaches `KeyBindAction` deserialization (it is a bool, not a bind).
fn strip_migration_marker(mut section: toml::Value) -> toml::Value {
    if let Some(table) = section.as_table_mut() {
        table.remove(CONTROLLER_MIGRATED_MARKER);
    }
    section
}

/// Map-merge a named `[table.<name>]` collection across layers, where each
/// value deserializes to `T`: later layers win per name. Used for
/// `[controller_wheels]` and `[controller_wheels_meta]`.
fn merge_controller_named_layers<T>(table: &str, layers: &[String]) -> HashMap<String, T>
where
    T: serde::de::DeserializeOwned,
{
    let mut merged: HashMap<String, T> = HashMap::new();
    for text in layers {
        let map: HashMap<String, T> = toml::from_str::<toml::Value>(text)
            .ok()
            .and_then(|v| v.get(table).cloned())
            .and_then(|t| t.try_into().ok())
            .unwrap_or_default();
        merged.extend(map);
    }
    merged
}

/// Last-layer-wins for a whole value parsed by `extract`: the character's
/// section replaces the global one wholesale (the value is one indivisible
/// unit — a ring array, an overlay list, a tuning/rumble struct). Returns
/// None only when no layer defines it (loaders then use the type default).
fn last_controller_value<T>(layers: &[String], extract: impl Fn(&str) -> Option<T>) -> Option<T> {
    layers.iter().rev().find_map(|text| extract(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reserved GUI combos: Ctrl+C/X/V carry OS-synthesized clipboard events
    /// beneath the key layer, so binding a DIFFERENT action there is refused
    /// with a reason; binding the matching clipboard action (or any other
    /// combo) is allowed.
    #[test]
    fn reserved_combos_refuse_conflicting_actions() {
        let other = KeyBindAction::Action("clear_search".to_string());
        let makro = KeyBindAction::Macro(MacroAction {
            macro_text: "hide\r".to_string(),
        });

        assert!(reserved_combo_conflict("ctrl+c", &other).is_some());
        assert!(reserved_combo_conflict("Ctrl+V", &makro).is_some());
        // ctrl+x has no matching action in the vocabulary — always refused.
        assert!(
            reserved_combo_conflict("ctrl+x", &KeyBindAction::Action("copy".to_string())).is_some()
        );

        // The natural clipboard action on its own combo is fine.
        assert!(
            reserved_combo_conflict("ctrl+c", &KeyBindAction::Action("copy".to_string())).is_none()
        );
        assert!(
            reserved_combo_conflict("ctrl+v", &KeyBindAction::Action("paste".to_string()))
                .is_none()
        );
        // Everything else is untouched.
        assert!(reserved_combo_conflict("ctrl+q", &other).is_none());
        assert!(reserved_combo_conflict("f5", &makro).is_none());
    }

    /// The [menu] section that save_menu_keybinds writes must survive a
    /// serialize → deserialize round trip with every field intact (the save
    /// path replaces [menu] with toml::Value::try_from(menu); load reads it
    /// back the same way). A dropped field here = a setting the editor could
    /// silently lose.
    #[test]
    fn menu_keybinds_toml_section_round_trips() {
        let mut menu = MenuKeybinds::default();
        // Diverge every field from its default so a lost field is detectable.
        for field in MenuKeybinds::FIELDS {
            let mangled = format!("Test+{}", (field.get)(&menu));
            (field.set)(&mut menu, mangled);
        }
        // Emulate save (write the [menu] value) then load (try_into back).
        let value = toml::Value::try_from(&menu).expect("serialize menu");
        let back: MenuKeybinds = value.try_into().expect("deserialize menu");
        for field in MenuKeybinds::FIELDS {
            assert_eq!(
                (field.get)(&back),
                (field.get)(&menu),
                "menu keybind field '{}' did not round-trip",
                field.label
            );
        }
    }

    /// The FIELDS table must cover every editable menu keybind (26) and each
    /// get/set must address the same field. Adding a MenuKeybinds field without
    /// a FIELDS entry means the editors can't reach it — this catches that.
    #[test]
    fn menu_keybind_fields_cover_all_26_and_round_trip() {
        assert_eq!(
            MenuKeybinds::FIELDS.len(),
            26,
            "expected 26 menu keybind fields"
        );

        // Every field's setter writes what its getter reads back.
        let mut menu = MenuKeybinds::default();
        for (i, field) in MenuKeybinds::FIELDS.iter().enumerate() {
            let sentinel = format!("Sentinel{i}");
            (field.set)(&mut menu, sentinel.clone());
            assert_eq!(
                (field.get)(&menu),
                sentinel,
                "field '{}' get/set address different storage",
                field.label
            );
        }
        // No two fields alias the same storage: after setting each to a unique
        // value, all 26 read back distinct.
        let mut fresh = MenuKeybinds::default();
        for (i, field) in MenuKeybinds::FIELDS.iter().enumerate() {
            (field.set)(&mut fresh, format!("K{i}"));
        }
        let values: std::collections::HashSet<&str> = MenuKeybinds::FIELDS
            .iter()
            .map(|f| (f.get)(&fresh))
            .collect();
        assert_eq!(values.len(), 26, "some FIELDS entries alias the same field");
    }

    // ── Per-character controller layering (pure merge helpers) ──────────

    #[test]
    fn controller_binds_merge_character_over_global_per_button() {
        let global = "[controller]\nsouth = \"look\"\nstart = \"interact_mode\"\n".to_string();
        // Character overrides `south`, adds `north`, leaves `start` alone.
        let character =
            "[controller]\nsouth = \"search\"\nnorth = { macro_text = \"n\\r\" }\n".to_string();
        let merged = merge_controller_bind_layers("controller", &[global, character]);

        assert_eq!(merged.get("south").unwrap().display_value(), "search"); // overridden
        assert_eq!(
            merged.get("start").unwrap().display_value(),
            "interact_mode"
        ); // inherited
        assert_eq!(merged.get("north").unwrap().display_value(), "n\r"); // added
        assert_eq!(merged.len(), 3);
    }

    #[test]
    fn controller_binds_global_only_when_no_character_layer() {
        let global = "[controller]\nsouth = \"look\"\n".to_string();
        let merged = merge_controller_bind_layers("controller", &[global]);
        assert_eq!(merged.get("south").unwrap().display_value(), "look");
        assert_eq!(merged.len(), 1);
    }

    #[test]
    fn controller_named_wheels_merge_by_name() {
        let global = "\
[[controller_wheels.combat]]
label = \"cast\"
command = \"cast\"

[[controller_wheels.travel]]
label = \"go\"
command = \"go bank\"
"
        .to_string();
        // Character replaces `combat` wholesale, keeps `travel` from global.
        let character = "\
[[controller_wheels.combat]]
label = \"shoot\"
command = \"fire\"
"
        .to_string();
        let merged: HashMap<String, Vec<WheelSlice>> =
            merge_controller_named_layers("controller_wheels", &[global, character]);

        assert_eq!(merged.get("combat").unwrap()[0].label, "shoot"); // overridden
        assert_eq!(merged.get("travel").unwrap()[0].label, "go"); // inherited
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn controller_tuning_last_layer_wins_wholesale() {
        let extract = |text: &str| -> Option<TuningConfig> {
            toml::from_str::<toml::Value>(text)
                .ok()?
                .get("controller_tuning")?
                .clone()
                .try_into()
                .ok()
        };
        let global = "[controller_tuning]\ndeadzone = 50\nfire_mode = \"release\"\n".to_string();
        let character = "[controller_tuning]\ndeadzone = 30\n".to_string();
        // Character wins wholesale — its file omits fire_mode, so the field
        // default (not the global value) applies. This is the documented
        // whole-struct-override behavior.
        let merged = last_controller_value(&[global, character], extract).unwrap();
        assert_eq!(merged.deadzone, 30);
        assert_eq!(merged.fire_mode, default_fire_mode());
    }

    #[test]
    fn controller_last_value_none_when_no_layer_defines_it() {
        let extract = |text: &str| -> Option<TuningConfig> {
            toml::from_str::<toml::Value>(text)
                .ok()?
                .get("controller_tuning")?
                .clone()
                .try_into()
                .ok()
        };
        // Neither layer has the section.
        let layers = ["[controller]\nsouth = \"look\"\n".to_string()];
        assert!(last_controller_value(&layers, extract).is_none());
    }

    fn wheel_config() -> crate::config::Config {
        let mut config = crate::config::Config::default();
        config.controller_wheel = vec![
            WheelSlice {
                label: "look".into(),
                command: "look".into(),
                ..Default::default()
            },
            WheelSlice {
                label: "stance".into(),
                command: String::new(),
                slices: vec![WheelSlice {
                    label: "defensive".into(),
                    command: "stance defensive".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ];
        config.controller_wheels.insert(
            "spells".into(),
            vec![WheelSlice {
                label: "prep".into(),
                command: "prep 101".into(),
                ..Default::default()
            }],
        );
        config
    }

    #[test]
    fn wheel_level_slices_walks_folders_and_named_wheels() {
        let config = wheel_config();
        assert_eq!(config.wheel_level_slices("", &[]).unwrap().len(), 2);
        assert_eq!(
            config.wheel_level_slices("", &[1]).unwrap()[0].label,
            "defensive"
        );
        assert_eq!(
            config.wheel_level_slices("spells", &[]).unwrap()[0].label,
            "prep"
        );
        assert!(config.wheel_level_slices("missing", &[]).is_none());
        assert!(config.wheel_level_slices("", &[9]).is_none());

        // Empty default falls back to [controller_wheels.default].
        let mut config = wheel_config();
        config.controller_wheel.clear();
        assert!(config.wheel_level_slices("", &[]).is_none());
        config.controller_wheels.insert(
            "default".into(),
            vec![WheelSlice {
                label: "hide".into(),
                command: "hide".into(),
                ..Default::default()
            }],
        );
        assert_eq!(config.wheel_level_slices("", &[]).unwrap()[0].label, "hide");
    }

    #[test]
    fn wheel_pick_resolves_leaves_only() {
        let config = wheel_config();
        assert_eq!(config.wheel_pick_command("", &[0]), Some("look".into()));
        assert_eq!(
            config.wheel_pick_command("", &[1, 0]),
            Some("stance defensive".into())
        );
        assert_eq!(
            config.wheel_pick_command("spells", &[0]),
            Some("prep 101".into())
        );
        // Folders, empty paths and out-of-range indexes never fire.
        assert_eq!(config.wheel_pick_command("", &[1]), None);
        assert_eq!(config.wheel_pick_command("", &[]), None);
        assert_eq!(config.wheel_pick_command("", &[7]), None);
        assert_eq!(config.wheel_pick_command("missing", &[0]), None);
    }

    #[test]
    fn scroll_to_bottom_actions_parse_and_are_offered() {
        // The all-windows form is a table row, so editors offer it.
        assert_eq!(
            KeyAction::from_str("scroll_all_windows_end"),
            Some(KeyAction::ScrollAllWindowsEnd)
        );
        let offered: Vec<&str> = KeyAction::offered_action_names().collect();
        assert!(offered.contains(&"scroll_all_windows_end"));

        // The by-name form is a prefix, so it resolves via the exempt path;
        // bare and comma-joined both parse (bare = focused window).
        assert_eq!(
            KeyAction::from_str("scroll_window_end"),
            Some(KeyAction::ScrollWindowEnd)
        );
        assert_eq!(
            KeyAction::from_str("scroll_window_end:main,thoughts"),
            Some(KeyAction::ScrollWindowEnd)
        );
        assert!(!offered.contains(&"scroll_window_end"));
    }

    #[test]
    fn validate_spans_flags_over_narrow_and_nonclosing_rings() {
        let sp = |label: &str, span: Option<f32>| WheelSlice {
            label: label.into(),
            command: label.into(),
            span,
            ..Default::default()
        };

        // All span-less: no issue (even ring).
        assert!(validate_wheel_spans("w", &[sp("a", None), sp("b", None)]).is_empty());

        // One 120 + three free @ 80 each: fine.
        let ok = vec![
            sp("a", Some(120.0)),
            sp("b", None),
            sp("c", None),
            sp("d", None),
        ];
        assert!(validate_wheel_spans("w", &ok).is_empty());

        // Explicit spans sum over 360 (200 + 200): SumOver.
        let over = vec![sp("a", Some(200.0)), sp("b", Some(200.0))];
        assert!(matches!(
            validate_wheel_spans("w", &over).as_slice(),
            [WheelSpanIssue::SumOver { .. }]
        ));

        // Free slices exist but their share is sub-minimum (350 explicit
        // leaves 10 for one free slice): TooNarrow names that slice.
        let narrow = vec![sp("wide", Some(350.0)), sp("tiny", None)];
        let issues = validate_wheel_spans("w", &narrow);
        assert!(issues.iter().any(|i| matches!(
            i,
            WheelSpanIssue::TooNarrow { label, .. } if label == "tiny"
        )));

        // No free slice and explicit spans don't fill 360: DoesNotClose.
        let short = vec![sp("a", Some(60.0)), sp("b", Some(60.0))];
        assert!(matches!(
            validate_wheel_spans("w", &short).as_slice(),
            [WheelSpanIssue::DoesNotClose { .. }]
        ));

        // A single explicit span written below the minimum is flagged.
        let tiny = vec![sp("t", Some(10.0)), sp("b", None)];
        assert!(validate_wheel_spans("w", &tiny)
            .iter()
            .any(|i| matches!(i, WheelSpanIssue::TooNarrow { label, .. } if label == "t")));
    }

    #[test]
    fn validate_flags_back_at_top_level_and_duplicate_back() {
        let back = |label: &str| WheelSlice {
            label: label.into(),
            back: true,
            ..Default::default()
        };
        let leaf = |label: &str| WheelSlice {
            label: label.into(),
            command: label.into(),
            ..Default::default()
        };

        // A Back on the top ring is useless — nothing to ascend to.
        let top = validate_wheel_spans("w", &[leaf("a"), back("◂ Back")]);
        assert!(top
            .iter()
            .any(|i| matches!(i, WheelSpanIssue::BackAtTopLevel { .. })));

        // Inside a folder, a single Back is fine (no Back issue).
        let folder = WheelSlice {
            label: "f".into(),
            slices: vec![leaf("a"), back("◂ Back")],
            ..Default::default()
        };
        let nested = validate_wheel_spans("w", &[folder]);
        assert!(!nested.iter().any(|i| matches!(
            i,
            WheelSpanIssue::BackAtTopLevel { .. } | WheelSpanIssue::MultipleBack { .. }
        )));

        // Two Backs in one ring: MultipleBack.
        let folder2 = WheelSlice {
            label: "f".into(),
            slices: vec![back("b1"), leaf("a"), back("b2")],
            ..Default::default()
        };
        let dup = validate_wheel_spans("w", &[folder2]);
        assert!(dup
            .iter()
            .any(|i| matches!(i, WheelSpanIssue::MultipleBack { count: 2, .. })));
    }

    #[test]
    fn validate_spans_recurses_into_folders_with_names() {
        let folder = WheelSlice {
            label: "stance".into(),
            command: String::new(),
            slices: vec![
                WheelSlice {
                    label: "def".into(),
                    command: "d".into(),
                    span: Some(200.0),
                    ..Default::default()
                },
                WheelSlice {
                    label: "off".into(),
                    command: "o".into(),
                    span: Some(200.0),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let issues = validate_wheel_spans("default", &[folder]);
        // The over-sum is reported against the folder's sub-ring name.
        assert!(issues.iter().any(|i| matches!(
            i,
            WheelSpanIssue::SumOver { wheel, .. } if wheel == "default > stance"
        )));
    }

    #[test]
    fn wheel_meta_start_round_trips_and_survives_prune() {
        // start serializes when set, is absent when unset, and — the prune
        // trap — a meta with ONLY start must survive save (the predicate
        // that drops empty metas must count it).
        let meta = WheelMeta {
            button: None,
            stick: None,
            start: Some(-30.0),
        };
        let serialized = toml::to_string(&meta).unwrap();
        assert!(serialized.contains("start = -30.0"), "{serialized}");
        assert!(!serialized.contains("button"), "{serialized}");
        let back: WheelMeta = toml::from_str(&serialized).unwrap();
        assert_eq!(back.start, Some(-30.0));

        // Unset start emits nothing (old files stay byte-identical).
        let plain = WheelMeta {
            button: Some("l3".into()),
            stick: None,
            start: None,
        };
        assert!(!toml::to_string(&plain).unwrap().contains("start"));

        // Legacy metas (no start key) load with None.
        let legacy: WheelMeta = toml::from_str("button = \"r3\"").unwrap();
        assert_eq!(legacy.start, None);

        // The save-path prune keeps a start-only meta (same predicate as
        // save_controller_wheels_meta).
        let keeps = |m: &WheelMeta| m.button.is_some() || m.stick.is_some() || m.start.is_some();
        assert!(keeps(&meta), "start-only meta must not be pruned on save");
        assert!(!keeps(&WheelMeta::default()));
    }

    /// The phone fires a touch-wheel slice as `wheel_pick { key: "touch" }`,
    /// and the host resolves the command by index. The ring it renders comes
    /// from `config.touch_wheel`, so the resolver must read that same list —
    /// not `controller_wheels`, which only holds gamepad wheels.
    #[test]
    fn touch_wheel_picks_resolve_against_the_touch_wheel() {
        let mut config = Config::default();
        config.touch_wheel = vec![
            WheelSlice {
                label: "Room".into(),
                client: Some("open:room".into()),
                ..Default::default()
            },
            WheelSlice {
                label: "Look".into(),
                command: "glance".into(),
                ..Default::default()
            },
        ];

        assert_eq!(
            config.wheel_pick_command("touch", &[1]),
            Some("glance".into()),
            "the touch wheel's own slice list must back a key=\"touch\" pick"
        );
        // A client-action slice carries no command: nothing to fire host-side.
        assert_eq!(config.wheel_pick_command("touch", &[0]), None);
    }

    /// A phone edit saves to the CHARACTER layer; a global `controller.toml`
    /// that also defines `[touch_wheel] slices` must not win the reload.
    /// `last_controller_value` takes the last layer that has the key, and
    /// the character layer is pushed last, so the edit must survive.
    #[test]
    fn touch_wheel_character_edit_beats_the_global_layer() {
        let _guard = crate::config::VELLUM_FE_DIR_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        std::env::set_var("VELLUM_FE_DIR", dir.path());

        // Global layer ships a "look" slice — the stale command from the bug
        // report.
        let global = Config::common_controller_path().unwrap();
        fs::create_dir_all(global.parent().unwrap()).unwrap();
        fs::write(
            &global,
            "[touch_wheel]\nslices = [{ label = \"Look\", command = \"look\" }]\n",
        )
        .unwrap();

        // The phone edits that slice to a different game command.
        let edited = vec![WheelSlice {
            label: "Look".into(),
            command: "glance".into(),
            ..Default::default()
        }];
        Config::save_touch_wheel(&edited, false, Some("Tester")).unwrap();

        let loaded = Config::load_touch_wheel(Some("Tester")).unwrap();
        assert_eq!(
            loaded.first().map(|s| s.command.as_str()),
            Some("glance"),
            "the character-scope edit must win the reload, not the global slice"
        );

        std::env::remove_var("VELLUM_FE_DIR");
    }

    #[test]
    fn touch_wheel_slice_client_action_round_trips() {
        // A client-action slice keeps its `client` field through TOML; a
        // plain command slice emits no `client` key (skip_serializing_if).
        let slices = vec![
            WheelSlice {
                label: "Room".into(),
                client: Some("open:room".into()),
                ..Default::default()
            },
            WheelSlice {
                label: "Look".into(),
                command: "look".into(),
                ..Default::default()
            },
        ];
        // Serialize the way save_touch_wheel does — a Value array under a key
        // (a bare top-level array of tables isn't valid TOML).
        let value = toml::Value::try_from(&slices).unwrap();
        let toml_str = toml::to_string(&toml::toml! { slices = (value) }).unwrap();
        assert!(
            toml_str.contains("client = \"open:room\""),
            "client action must serialize: {toml_str}"
        );
        // Round-trip back and confirm the command slice carries no client key.
        #[derive(serde::Deserialize)]
        struct Wrap {
            slices: Vec<WheelSlice>,
        }
        let back: Wrap = toml::from_str(&toml_str).unwrap();
        assert_eq!(back.slices[0].client.as_deref(), Some("open:room"));
        assert_eq!(back.slices[1].client, None);
        assert_eq!(back.slices[1].command, "look");
    }

    #[test]
    fn touch_wheel_action_catalog_lists_client_actions_and_kinds() {
        // The catalog the editors render from must expose every action in
        // TOUCH_WHEEL_CLIENT_ACTIONS plus the three slice kinds. A drift
        // tripwire: adding an action here surfaces it in both frontends.
        let catalog = touch_wheel_action_catalog();
        let actions = catalog["client_actions"].as_array().unwrap();
        assert_eq!(actions.len(), TOUCH_WHEEL_CLIENT_ACTIONS.len());
        for (action, label) in TOUCH_WHEEL_CLIENT_ACTIONS {
            assert!(
                actions
                    .iter()
                    .any(|a| a["action"] == *action && a["label"] == *label),
                "catalog missing {action}"
            );
        }
        let kinds = catalog["slice_kinds"].as_array().unwrap();
        assert!(kinds.iter().any(|k| k == "client"));
        assert!(kinds.iter().any(|k| k == "command"));
        assert!(kinds.iter().any(|k| k == "folder"));
    }

    #[test]
    fn wheel_meta_round_trips_and_prunes() {
        // A [controller_wheels_meta.NAME] table deserializes to WheelMeta.
        let toml_src = r#"
[controller_wheels_meta.combat]
button = "r2"
stick = "left"

[controller_wheels_meta.exits]
stick = "right"
"#;
        let value: toml::Value = toml::from_str(toml_src).unwrap();
        let map: HashMap<String, WheelMeta> = value
            .get("controller_wheels_meta")
            .unwrap()
            .clone()
            .try_into()
            .unwrap();
        assert_eq!(map["combat"].button.as_deref(), Some("r2"));
        assert_eq!(map["combat"].stick.as_deref(), Some("left"));
        assert_eq!(map["exits"].button, None);
        assert_eq!(map["exits"].stick.as_deref(), Some("right"));

        // Absent fields default to None (old configs with no meta).
        let empty: HashMap<String, WheelMeta> = HashMap::new();
        assert!(empty.get("combat").is_none());

        // An all-None meta serializes to an empty table (both fields skip).
        let bare = WheelMeta::default();
        let serialized = toml::Value::try_from(&bare).unwrap();
        assert_eq!(serialized.as_table().map(|t| t.len()), Some(0));
    }

    // ===========================================
    // ControllerBindKey - canonical modifier keys
    // ===========================================

    #[test]
    fn controller_bind_key_collapses_modifier_order() {
        // l2+r1 and r1+l2 must produce ONE canonical key so the two orders
        // are the same binding — the whole point of storing them canonically.
        let a = ControllerBindKey::new("dpad_down", ["l2".into(), "r1".into()]);
        let b = ControllerBindKey::new("dpad_down", ["r1".into(), "l2".into()]);
        assert_eq!(a.canonical(), b.canonical());
        // Canonical order follows CONTROLLER_BUTTON_ORDER (r1 before l2).
        assert_eq!(a.canonical(), "r1+l2+dpad_down");
    }

    // ===========================================
    // Legacy [controller_shift] migration
    // ===========================================

    #[test]
    fn migrate_folds_shift_layer_into_composite_keys() {
        let legacy = "\
[controller]
l2 = \"controller_shift\"
south = { macro_text = \"look\\r\" }

[controller_shift]
south = { macro_text = \"stand\\r\" }
dpad_up = \"scroll_current_window_up_page\"
";
        let migrated = migrate_controller_shift_text(legacy).expect("migration runs");
        let v: toml::Value = toml::from_str(&migrated).expect("valid TOML");
        let controller = v.get("controller").unwrap();

        // The declaring button flips to controller_modifier.
        assert_eq!(
            controller.get("l2").and_then(|x| x.as_str()),
            Some("controller_modifier")
        );
        // Shift entries become composite keys under [controller].
        assert_eq!(
            controller
                .get("l2+south")
                .and_then(|x| x.get("macro_text"))
                .and_then(|m| m.as_str()),
            Some("stand\r")
        );
        assert_eq!(
            controller.get("l2+dpad_up").and_then(|x| x.as_str()),
            Some("scroll_current_window_up_page")
        );
        // The bare binding is untouched, the legacy table is gone, marker set.
        assert!(controller.get("south").is_some());
        assert!(v.get("controller_shift").is_none());
        assert_eq!(
            controller
                .get(CONTROLLER_MIGRATED_MARKER)
                .and_then(|x| x.as_bool()),
            Some(true)
        );
    }

    #[test]
    fn migrate_is_idempotent() {
        let legacy = "\
[controller]
l2 = \"controller_shift\"

[controller_shift]
south = { macro_text = \"stand\\r\" }
";
        let once = migrate_controller_shift_text(legacy).expect("first run migrates");
        // A second run is a no-op (marker guards it) — no double-prefixing.
        assert!(
            migrate_controller_shift_text(&once).is_none(),
            "re-migration must be a no-op"
        );
    }

    #[test]
    fn migrate_orphaned_shift_bank_falls_back_to_l2() {
        // A [controller_shift] table with no declaring button still migrates,
        // declaring l2 as the modifier so the binds aren't lost.
        let legacy = "[controller_shift]\nsouth = { macro_text = \"stand\\r\" }\n";
        let migrated = migrate_controller_shift_text(legacy).expect("migration runs");
        let v: toml::Value = toml::from_str(&migrated).unwrap();
        let controller = v.get("controller").unwrap();
        assert_eq!(
            controller.get("l2").and_then(|x| x.as_str()),
            Some("controller_modifier")
        );
        assert!(controller.get("l2+south").is_some());
    }

    #[test]
    fn migrate_marker_filtered_from_loaded_binds() {
        // The marker must never surface as a phantom binding.
        let migrated = migrate_controller_shift_text(
            "[controller]\nl2 = \"controller_shift\"\n\n[controller_shift]\nsouth = \"x\"\n",
        )
        .unwrap();
        let binds = merge_controller_bind_layers("controller", &[migrated]);
        assert!(!binds.contains_key(CONTROLLER_MIGRATED_MARKER));
        assert!(binds.contains_key("l2+south"));
        assert_eq!(
            binds.get("l2").map(|a| a.display_value()),
            Some("controller_modifier".to_string())
        );
    }

    #[test]
    fn migrate_noop_without_shift_table() {
        // A modern config (no [controller_shift]) is left alone.
        assert!(migrate_controller_shift_text("[controller]\nsouth = \"x\"\n").is_none());
    }

    #[test]
    fn shipped_default_controller_parses_with_composite_keys() {
        // The embedded default must load cleanly and carry the modifier
        // declaration + composite keys (no legacy shift table).
        let binds = merge_controller_bind_layers("controller", &[DEFAULT_CONTROLLER.to_string()]);
        assert_eq!(
            binds.get("l2").map(|a| a.display_value()),
            Some("controller_modifier".to_string())
        );
        assert!(
            binds.contains_key("l2+south"),
            "default has an l2+south chord"
        );
        assert!(binds.contains_key("l2+dpad_up"));
        let v: toml::Value = toml::from_str(DEFAULT_CONTROLLER).unwrap();
        assert!(
            v.get("controller_shift").is_none(),
            "default has no legacy shift table"
        );
    }

    #[test]
    fn resolution_precedence_most_modifiers_wins() {
        // The resolver builds a key from the FULL held-modifier set and does
        // one exact lookup, so longer combos are naturally reachable and win
        // over shorter ones. Model that here: both l1+x and l1+r1+x are bound;
        // the held set determines which exact key is hit.
        let mut binds: HashMap<String, KeyBindAction> = HashMap::new();
        binds.insert(
            ControllerBindKey::new("south", ["l1".into()]).canonical(),
            KeyBindAction::Action("short".into()),
        );
        binds.insert(
            ControllerBindKey::new("south", ["l1".into(), "r1".into()]).canonical(),
            KeyBindAction::Action("long".into()),
        );

        // Holding l1+r1 hits the 2-mod key; holding only l1 hits the 1-mod key.
        let held_both = ControllerBindKey::new("south", ["r1".into(), "l1".into()]).canonical();
        let held_one = ControllerBindKey::new("south", ["l1".into()]).canonical();
        assert_eq!(
            binds.get(&held_both).map(|a| a.display_value()),
            Some("long".into())
        );
        assert_eq!(
            binds.get(&held_one).map(|a| a.display_value()),
            Some("short".into())
        );

        // Exact-match only: holding a modifier with no matching binding does
        // NOT fall back to the bare button.
        binds.insert("south".into(), KeyBindAction::Action("bare".into()));
        let held_r1_only = ControllerBindKey::new("south", ["r1".into()]).canonical();
        assert!(
            binds.get(&held_r1_only).is_none(),
            "no fall-through to bare"
        );
    }

    #[test]
    fn composite_keys_survive_per_character_merge() {
        // Character layer overrides a composite key per-key; unset composites
        // fall through to global (same rule as bare buttons).
        let global = "[controller]\nl2 = \"controller_modifier\"\n\"l2+south\" = { macro_text = \"stand\\r\" }\n";
        let character = "[controller]\n\"l2+south\" = { macro_text = \"kneel\\r\" }\n";
        let merged = merge_controller_bind_layers(
            "controller",
            &[global.to_string(), character.to_string()],
        );
        // Character wins for the overridden composite.
        assert_eq!(
            merged.get("l2+south").map(|a| a.display_value()),
            Some("kneel\r".to_string())
        );
        // The modifier declaration falls through from global.
        assert_eq!(
            merged.get("l2").map(|a| a.display_value()),
            Some("controller_modifier".to_string())
        );
    }

    // ===========================================
    // parse_key_string - basic keys
    // ===========================================

    #[test]
    fn test_parse_key_string_single_char() {
        let result = parse_key_string("a");
        assert!(result.is_some());
        let (key, mods) = result.unwrap();
        assert_eq!(key, KeyCode::Char('a'));
        assert!(mods.is_empty());
    }

    #[test]
    fn test_parse_key_string_uppercase_normalized() {
        let result = parse_key_string("A");
        assert!(result.is_some());
        let (key, _) = result.unwrap();
        // Normalized to lowercase
        assert_eq!(key, KeyCode::Char('a'));
    }

    #[test]
    fn test_parse_key_string_enter() {
        let result = parse_key_string("enter");
        assert!(result.is_some());
        let (key, mods) = result.unwrap();
        assert_eq!(key, KeyCode::Enter);
        assert!(mods.is_empty());
    }

    #[test]
    fn test_parse_key_string_backspace() {
        let result = parse_key_string("backspace");
        assert!(result.is_some());
        let (key, _) = result.unwrap();
        assert_eq!(key, KeyCode::Backspace);
    }

    #[test]
    fn test_parse_key_string_delete() {
        let result = parse_key_string("delete");
        assert!(result.is_some());
        let (key, _) = result.unwrap();
        assert_eq!(key, KeyCode::Delete);
    }

    #[test]
    fn test_parse_key_string_tab() {
        let result = parse_key_string("tab");
        assert!(result.is_some());
        let (key, _) = result.unwrap();
        assert_eq!(key, KeyCode::Tab);
    }

    #[test]
    fn test_parse_key_string_escape() {
        assert!(parse_key_string("esc").is_some());
        assert!(parse_key_string("escape").is_some());
        let (key, _) = parse_key_string("esc").unwrap();
        assert_eq!(key, KeyCode::Esc);
    }

    #[test]
    fn test_parse_key_string_space() {
        let result = parse_key_string("space");
        assert!(result.is_some());
        let (key, _) = result.unwrap();
        assert_eq!(key, KeyCode::Char(' '));
    }

    // ===========================================
    // parse_key_string - arrow keys
    // ===========================================

    #[test]
    fn test_parse_key_string_arrows() {
        assert_eq!(parse_key_string("left").unwrap().0, KeyCode::Left);
        assert_eq!(parse_key_string("right").unwrap().0, KeyCode::Right);
        assert_eq!(parse_key_string("up").unwrap().0, KeyCode::Up);
        assert_eq!(parse_key_string("down").unwrap().0, KeyCode::Down);
    }

    #[test]
    fn test_parse_key_string_navigation() {
        assert_eq!(parse_key_string("home").unwrap().0, KeyCode::Home);
        assert_eq!(parse_key_string("end").unwrap().0, KeyCode::End);
    }

    #[test]
    fn test_parse_key_string_page_keys() {
        assert_eq!(parse_key_string("page_up").unwrap().0, KeyCode::PageUp);
        assert_eq!(parse_key_string("pageup").unwrap().0, KeyCode::PageUp);
        assert_eq!(parse_key_string("page_down").unwrap().0, KeyCode::PageDown);
        assert_eq!(parse_key_string("pagedown").unwrap().0, KeyCode::PageDown);
    }

    // ===========================================
    // parse_key_string - function keys
    // ===========================================

    #[test]
    fn test_parse_key_string_function_keys() {
        for i in 1..=12 {
            let key_str = format!("f{}", i);
            let result = parse_key_string(&key_str);
            assert!(result.is_some(), "F{} should parse", i);
            let (key, _) = result.unwrap();
            assert_eq!(key, KeyCode::F(i as u8));
        }
    }

    // ===========================================
    // parse_key_string - numpad keys
    // ===========================================

    #[test]
    fn test_parse_key_string_numpad_digits() {
        assert_eq!(parse_key_string("num_0").unwrap().0, KeyCode::Keypad0);
        assert_eq!(parse_key_string("num_1").unwrap().0, KeyCode::Keypad1);
        assert_eq!(parse_key_string("num_5").unwrap().0, KeyCode::Keypad5);
        assert_eq!(parse_key_string("num_9").unwrap().0, KeyCode::Keypad9);
    }

    #[test]
    fn test_parse_key_string_numpad_operators() {
        assert_eq!(parse_key_string("num_plus").unwrap().0, KeyCode::KeypadPlus);
        assert_eq!(
            parse_key_string("num_minus").unwrap().0,
            KeyCode::KeypadMinus
        );
        assert_eq!(
            parse_key_string("num_multiply").unwrap().0,
            KeyCode::KeypadMultiply
        );
        assert_eq!(
            parse_key_string("num_divide").unwrap().0,
            KeyCode::KeypadDivide
        );
        assert_eq!(
            parse_key_string("num_decimal").unwrap().0,
            KeyCode::KeypadPeriod
        );
        assert_eq!(
            parse_key_string("num_enter").unwrap().0,
            KeyCode::KeypadEnter
        );
    }

    /// Modified legacy spellings must parse too: the modifier prefix is stripped
    /// from the front, so the literal '+' in the key part survives. The old
    /// split('+') turned "ctrl+num_+" into ["ctrl", "num_", ""] and failed.
    #[test]
    fn test_parse_key_string_modified_legacy_numpad_aliases() {
        let (code, mods) = parse_key_string("ctrl+num_+").expect("ctrl+num_+ must parse");
        assert_eq!(code, KeyCode::KeypadPlus);
        assert!(mods.ctrl && !mods.alt && !mods.shift);

        let (code, mods) = parse_key_string("alt+shift+num_.").expect("alt+shift+num_. must parse");
        assert_eq!(code, KeyCode::KeypadPeriod);
        assert!(mods.alt && mods.shift && !mods.ctrl);

        let (code, mods) = parse_key_string("control+num_*").expect("control+num_* must parse");
        assert_eq!(code, KeyCode::KeypadMultiply);
        assert!(mods.ctrl);
    }

    /// canonicalize_keypad_bind rewrites keypad spellings to what
    /// key_event_to_string emits, and leaves everything else alone — the contract
    /// that keeps MenuKeybinds raw-equality comparisons working for legacy files.
    #[test]
    fn test_canonicalize_keypad_bind() {
        assert_eq!(canonicalize_keypad_bind("num_+"), "num_plus");
        assert_eq!(canonicalize_keypad_bind("num_."), "num_decimal");
        assert_eq!(canonicalize_keypad_bind("ctrl+num_+"), "ctrl+num_plus");
        // Modifier order is re-rendered canonically (ctrl, shift, alt).
        assert_eq!(
            canonicalize_keypad_bind("alt+shift+num_/"),
            "shift+alt+num_divide"
        );
        // Already-canonical and non-keypad binds pass through (lowercased).
        assert_eq!(canonicalize_keypad_bind("num_plus"), "num_plus");
        assert_eq!(canonicalize_keypad_bind("ctrl+F"), "ctrl+f");
        assert_eq!(canonicalize_keypad_bind("enter"), "enter");
    }

    /// Configs written before the word-form migration must keep working.
    #[test]
    fn test_parse_key_string_numpad_legacy_symbol_aliases() {
        assert_eq!(parse_key_string("num_+").unwrap().0, KeyCode::KeypadPlus);
        assert_eq!(parse_key_string("num_-").unwrap().0, KeyCode::KeypadMinus);
        assert_eq!(
            parse_key_string("num_*").unwrap().0,
            KeyCode::KeypadMultiply
        );
        assert_eq!(parse_key_string("num_/").unwrap().0, KeyCode::KeypadDivide);
        assert_eq!(parse_key_string("num_.").unwrap().0, KeyCode::KeypadPeriod);
    }

    /// The whole point of word form: every numpad key must accept every modifier
    /// combination. Symbol names could not do this - "ctrl+num_+" split into
    /// ["ctrl", "num_", ""] and failed to parse.
    #[test]
    fn test_parse_key_string_numpad_accepts_all_modifier_combinations() {
        let keys = [
            ("num_0", KeyCode::Keypad0),
            ("num_5", KeyCode::Keypad5),
            ("num_9", KeyCode::Keypad9),
            ("num_plus", KeyCode::KeypadPlus),
            ("num_minus", KeyCode::KeypadMinus),
            ("num_multiply", KeyCode::KeypadMultiply),
            ("num_divide", KeyCode::KeypadDivide),
            ("num_decimal", KeyCode::KeypadPeriod),
            ("num_enter", KeyCode::KeypadEnter),
        ];

        for (name, expected_code) in keys {
            for (prefix, ctrl, alt, shift) in [
                ("", false, false, false),
                ("ctrl+", true, false, false),
                ("alt+", false, true, false),
                ("shift+", false, false, true),
                ("ctrl+alt+", true, true, false),
                ("ctrl+shift+", true, false, true),
                ("alt+shift+", false, true, true),
                ("ctrl+alt+shift+", true, true, true),
            ] {
                let key_str = format!("{prefix}{name}");
                let (code, mods) =
                    parse_key_string(&key_str).unwrap_or_else(|| panic!("{key_str} should parse"));
                assert_eq!(code, expected_code, "{key_str} resolved the wrong key");
                assert_eq!(mods.ctrl, ctrl, "{key_str} ctrl");
                assert_eq!(mods.alt, alt, "{key_str} alt");
                assert_eq!(mods.shift, shift, "{key_str} shift");
            }
        }
    }

    // ===========================================
    // parse_key_string - modifiers
    // ===========================================

    #[test]
    fn test_parse_key_string_ctrl_modifier() {
        let result = parse_key_string("ctrl+a");
        assert!(result.is_some());
        let (key, mods) = result.unwrap();
        assert_eq!(key, KeyCode::Char('a'));
        assert!(mods.ctrl);
        assert!(!mods.shift);
        assert!(!mods.alt);
    }

    #[test]
    fn test_parse_key_string_alt_modifier() {
        let result = parse_key_string("alt+x");
        assert!(result.is_some());
        let (key, mods) = result.unwrap();
        assert_eq!(key, KeyCode::Char('x'));
        assert!(mods.alt);
        assert!(!mods.ctrl);
    }

    #[test]
    fn test_parse_key_string_shift_modifier() {
        let result = parse_key_string("shift+tab");
        assert!(result.is_some());
        let (key, mods) = result.unwrap();
        assert_eq!(key, KeyCode::Tab);
        assert!(mods.shift);
    }

    #[test]
    fn test_parse_key_string_control_alias() {
        let result = parse_key_string("control+c");
        assert!(result.is_some());
        let (_, mods) = result.unwrap();
        assert!(mods.ctrl);
    }

    #[test]
    fn test_parse_key_string_multiple_modifiers() {
        let result = parse_key_string("ctrl+shift+a");
        assert!(result.is_some());
        let (key, mods) = result.unwrap();
        assert_eq!(key, KeyCode::Char('a'));
        assert!(mods.ctrl);
        assert!(mods.shift);
        assert!(!mods.alt);
    }

    #[test]
    fn test_parse_key_string_all_modifiers() {
        let result = parse_key_string("ctrl+alt+shift+f5");
        assert!(result.is_some());
        let (key, mods) = result.unwrap();
        assert_eq!(key, KeyCode::F(5));
        assert!(mods.ctrl);
        assert!(mods.alt);
        assert!(mods.shift);
    }

    #[test]
    fn test_parse_key_string_modifier_with_special_key() {
        let result = parse_key_string("ctrl+page_up");
        assert!(result.is_some());
        let (key, mods) = result.unwrap();
        assert_eq!(key, KeyCode::PageUp);
        assert!(mods.ctrl);
    }

    // ===========================================
    // parse_key_string - case insensitivity
    // ===========================================

    #[test]
    fn test_parse_key_string_case_insensitive() {
        assert!(parse_key_string("CTRL+A").is_some());
        assert!(parse_key_string("Ctrl+A").is_some());
        assert!(parse_key_string("ENTER").is_some());
        assert!(parse_key_string("Enter").is_some());
    }

    // ===========================================
    // parse_key_string - invalid inputs
    // ===========================================

    #[test]
    fn test_parse_key_string_invalid() {
        assert!(parse_key_string("invalid_key").is_none());
        assert!(parse_key_string("").is_none());
        assert!(parse_key_string("ctrl+").is_none());
    }

    #[test]
    fn test_parse_key_string_invalid_modifier() {
        assert!(parse_key_string("meta+a").is_none());
        assert!(parse_key_string("super+a").is_none());
    }

    // ===========================================
    // KeyAction::from_str tests
    // ===========================================

    #[test]
    fn test_key_action_from_str_command_input() {
        assert_eq!(
            KeyAction::from_str("send_command"),
            Some(KeyAction::SendCommand)
        );
        assert_eq!(
            KeyAction::from_str("cursor_left"),
            Some(KeyAction::CursorLeft)
        );
        assert_eq!(
            KeyAction::from_str("cursor_right"),
            Some(KeyAction::CursorRight)
        );
        assert_eq!(
            KeyAction::from_str("cursor_home"),
            Some(KeyAction::CursorHome)
        );
        assert_eq!(
            KeyAction::from_str("cursor_end"),
            Some(KeyAction::CursorEnd)
        );
        assert_eq!(
            KeyAction::from_str("cursor_backspace"),
            Some(KeyAction::CursorBackspace)
        );
        assert_eq!(
            KeyAction::from_str("cursor_delete"),
            Some(KeyAction::CursorDelete)
        );
    }

    #[test]
    fn test_key_action_from_str_word_movement() {
        assert_eq!(
            KeyAction::from_str("cursor_word_left"),
            Some(KeyAction::CursorWordLeft)
        );
        assert_eq!(
            KeyAction::from_str("cursor_word_right"),
            Some(KeyAction::CursorWordRight)
        );
        assert_eq!(
            KeyAction::from_str("cursor_delete_word"),
            Some(KeyAction::CursorDeleteWord)
        );
        assert_eq!(
            KeyAction::from_str("cursor_clear_line"),
            Some(KeyAction::CursorClearLine)
        );
    }

    #[test]
    fn test_key_action_from_str_history() {
        assert_eq!(
            KeyAction::from_str("previous_command"),
            Some(KeyAction::PreviousCommand)
        );
        assert_eq!(
            KeyAction::from_str("next_command"),
            Some(KeyAction::NextCommand)
        );
        assert_eq!(
            KeyAction::from_str("send_last_command"),
            Some(KeyAction::SendLastCommand)
        );
        assert_eq!(
            KeyAction::from_str("send_second_last_command"),
            Some(KeyAction::SendSecondLastCommand)
        );
    }

    #[test]
    fn test_key_action_from_str_window() {
        assert_eq!(
            KeyAction::from_str("switch_current_window"),
            Some(KeyAction::SwitchCurrentWindow)
        );
        assert_eq!(
            KeyAction::from_str("scroll_current_window_up_one"),
            Some(KeyAction::ScrollCurrentWindowUpOne)
        );
        assert_eq!(
            KeyAction::from_str("scroll_current_window_down_one"),
            Some(KeyAction::ScrollCurrentWindowDownOne)
        );
        assert_eq!(
            KeyAction::from_str("scroll_current_window_up_page"),
            Some(KeyAction::ScrollCurrentWindowUpPage)
        );
        assert_eq!(
            KeyAction::from_str("scroll_current_window_down_page"),
            Some(KeyAction::ScrollCurrentWindowDownPage)
        );
        assert_eq!(
            KeyAction::from_str("scroll_current_window_home"),
            Some(KeyAction::ScrollCurrentWindowHome)
        );
        assert_eq!(
            KeyAction::from_str("scroll_current_window_end"),
            Some(KeyAction::ScrollCurrentWindowEnd)
        );
    }

    #[test]
    fn test_key_action_from_str_search() {
        assert_eq!(
            KeyAction::from_str("start_search"),
            Some(KeyAction::StartSearch)
        );
        assert_eq!(
            KeyAction::from_str("next_search_match"),
            Some(KeyAction::NextSearchMatch)
        );
        assert_eq!(
            KeyAction::from_str("prev_search_match"),
            Some(KeyAction::PrevSearchMatch)
        );
        assert_eq!(
            KeyAction::from_str("clear_search"),
            Some(KeyAction::ClearSearch)
        );
    }

    #[test]
    fn test_key_action_from_str_tabs() {
        assert_eq!(KeyAction::from_str("next_tab"), Some(KeyAction::NextTab));
        assert_eq!(KeyAction::from_str("prev_tab"), Some(KeyAction::PrevTab));
        assert_eq!(
            KeyAction::from_str("next_unread_tab"),
            Some(KeyAction::NextUnreadTab)
        );
    }

    #[test]
    fn test_key_action_from_str_clipboard() {
        assert_eq!(KeyAction::from_str("copy"), Some(KeyAction::Copy));
        assert_eq!(KeyAction::from_str("paste"), Some(KeyAction::Paste));
        assert_eq!(
            KeyAction::from_str("select_all"),
            Some(KeyAction::SelectAll)
        );
    }

    #[test]
    fn test_key_action_from_str_toggles() {
        assert_eq!(
            KeyAction::from_str("toggle_performance_stats"),
            Some(KeyAction::TogglePerformanceStats)
        );
        assert_eq!(
            KeyAction::from_str("toggle_sounds"),
            Some(KeyAction::ToggleSounds)
        );
    }

    #[test]
    fn test_key_action_from_str_tts() {
        assert_eq!(KeyAction::from_str("tts_next"), Some(KeyAction::TtsNext));
        assert_eq!(
            KeyAction::from_str("tts_previous"),
            Some(KeyAction::TtsPrevious)
        );
        assert_eq!(
            KeyAction::from_str("tts_next_unread"),
            Some(KeyAction::TtsNextUnread)
        );
        assert_eq!(KeyAction::from_str("tts_stop"), Some(KeyAction::TtsStop));
        assert_eq!(
            KeyAction::from_str("stop_travel"),
            Some(KeyAction::StopTravel)
        );
        assert_eq!(
            KeyAction::from_str("tts_mute_toggle"),
            Some(KeyAction::TtsMuteToggle)
        );
        assert_eq!(
            KeyAction::from_str("tts_increase_rate"),
            Some(KeyAction::TtsIncreaseRate)
        );
        assert_eq!(
            KeyAction::from_str("tts_decrease_rate"),
            Some(KeyAction::TtsDecreaseRate)
        );
        assert_eq!(
            KeyAction::from_str("tts_increase_volume"),
            Some(KeyAction::TtsIncreaseVolume)
        );
        assert_eq!(
            KeyAction::from_str("tts_decrease_volume"),
            Some(KeyAction::TtsDecreaseVolume)
        );
    }

    #[test]
    fn test_key_action_from_str_legacy() {
        // Legacy alias
        assert_eq!(
            KeyAction::from_str("tts_pause_resume"),
            Some(KeyAction::TtsStop)
        );
    }

    #[test]
    fn test_key_action_from_str_invalid() {
        assert_eq!(KeyAction::from_str("invalid_action"), None);
        assert_eq!(KeyAction::from_str(""), None);
        assert_eq!(KeyAction::from_str("SEND_COMMAND"), None); // Case sensitive
    }

    // ===========================================
    // AppKeybinds tests
    // ===========================================

    #[test]
    fn test_app_keybinds_default() {
        let keybinds = AppKeybinds::default();
        assert_eq!(keybinds.quit, "ctrl+c");
        assert_eq!(keybinds.start_search, "ctrl+f");
        assert_eq!(keybinds.next_search_match, "ctrl+pagedown");
        assert_eq!(keybinds.prev_search_match, "ctrl+pageup");
        assert_eq!(keybinds.close_window, "esc");
    }

    #[test]
    fn test_app_keybinds_clone() {
        let keybinds = AppKeybinds::default();
        let cloned = keybinds.clone();
        assert_eq!(cloned.quit, keybinds.quit);
        assert_eq!(cloned.start_search, keybinds.start_search);
    }

    // ===========================================
    // MenuKeybinds tests
    // ===========================================

    #[test]
    fn test_menu_keybinds_default() {
        let keybinds = MenuKeybinds::default();
        assert_eq!(keybinds.navigate_up, "Up");
        assert_eq!(keybinds.navigate_down, "Down");
        assert_eq!(keybinds.navigate_left, "Left");
        assert_eq!(keybinds.navigate_right, "Right");
        assert_eq!(keybinds.page_up, "PageUp");
        assert_eq!(keybinds.page_down, "PageDown");
        assert_eq!(keybinds.home, "Home");
        assert_eq!(keybinds.end, "End");
    }

    #[test]
    fn test_menu_keybinds_field_navigation() {
        let keybinds = MenuKeybinds::default();
        assert_eq!(keybinds.next_field, "Tab");
        assert_eq!(keybinds.previous_field, "Shift+Tab");
    }

    #[test]
    fn test_menu_keybinds_actions() {
        let keybinds = MenuKeybinds::default();
        assert_eq!(keybinds.select, "Enter");
        assert_eq!(keybinds.cancel, "Esc");
        assert_eq!(keybinds.save, "Ctrl+s");
        assert_eq!(keybinds.delete, "Delete");
    }

    #[test]
    fn test_menu_keybinds_clipboard() {
        let keybinds = MenuKeybinds::default();
        assert_eq!(keybinds.select_all, "Ctrl+A");
        assert_eq!(keybinds.copy, "Ctrl+C");
        assert_eq!(keybinds.cut, "Ctrl+X");
        assert_eq!(keybinds.paste, "Ctrl+V");
    }

    #[test]
    fn test_menu_keybinds_toggles() {
        let keybinds = MenuKeybinds::default();
        assert_eq!(keybinds.toggle, "Space");
        assert_eq!(keybinds.toggle_filter, "F");
    }

    #[test]
    fn test_menu_keybinds_reordering() {
        let keybinds = MenuKeybinds::default();
        assert_eq!(keybinds.move_up, "Shift+Up");
        assert_eq!(keybinds.move_down, "Shift+Down");
    }

    #[test]
    fn test_menu_keybinds_list_management() {
        let keybinds = MenuKeybinds::default();
        assert_eq!(keybinds.add, "A");
        assert_eq!(keybinds.edit, "E");
    }

    // ===========================================
    // default_keybinds tests
    // ===========================================

    #[test]
    fn test_default_keybinds_basic() {
        let keybinds = default_keybinds();
        assert!(keybinds.contains_key("enter"));
        assert!(keybinds.contains_key("left"));
        assert!(keybinds.contains_key("right"));
        assert!(keybinds.contains_key("backspace"));
    }

    #[test]
    fn test_default_keybinds_history() {
        let keybinds = default_keybinds();
        assert!(keybinds.contains_key("up"));
        assert!(keybinds.contains_key("down"));
    }

    #[test]
    fn test_default_keybinds_numpad() {
        let keybinds = default_keybinds();
        for i in 0..=9 {
            let key = format!("num_{}", i);
            assert!(keybinds.contains_key(&key), "Missing numpad key: {}", key);
        }
        assert!(keybinds.contains_key("num_plus"));
        assert!(keybinds.contains_key("num_minus"));
        assert!(keybinds.contains_key("num_multiply"));
        assert!(keybinds.contains_key("num_divide"));
        assert!(keybinds.contains_key("num_decimal"));
    }

    /// Defaults must ship canonical names only; a symbol name would be unbindable
    /// with modifiers and would round-trip into a different string on save.
    #[test]
    fn test_default_keybinds_use_canonical_numpad_names() {
        for key in default_keybinds().keys() {
            assert!(
                !key.contains("num_+")
                    && !key.contains("num_-")
                    && !key.contains("num_*")
                    && !key.contains("num_/")
                    && !key.contains("num_."),
                "default keybind {key} uses a legacy symbol numpad name"
            );
        }
    }

    #[test]
    fn test_default_keybinds_numpad_movement() {
        let keybinds = default_keybinds();

        // Check numpad movement macros
        if let Some(KeyBindAction::Macro(m)) = keybinds.get("num_8") {
            assert_eq!(m.macro_text, "n\r"); // North
        } else {
            panic!("num_8 should be a Macro action");
        }

        if let Some(KeyBindAction::Macro(m)) = keybinds.get("num_2") {
            assert_eq!(m.macro_text, "s\r"); // South
        }
    }

    #[test]
    fn test_default_keybinds_search() {
        let keybinds = default_keybinds();
        assert!(keybinds.contains_key("ctrl+f"));
        assert!(keybinds.contains_key("ctrl+page_up"));
        assert!(keybinds.contains_key("ctrl+page_down"));
    }

    // ===========================================
    // KeyBindAction tests
    // ===========================================

    #[test]
    fn test_key_bind_action_action() {
        let action = KeyBindAction::Action("send_command".to_string());
        match action {
            KeyBindAction::Action(s) => assert_eq!(s, "send_command"),
            _ => panic!("Expected Action variant"),
        }
    }

    #[test]
    fn test_key_bind_action_macro() {
        let action = KeyBindAction::Macro(MacroAction {
            macro_text: "look\r".to_string(),
        });
        match action {
            KeyBindAction::Macro(m) => assert_eq!(m.macro_text, "look\r"),
            _ => panic!("Expected Macro variant"),
        }
    }

    #[test]
    fn test_macro_action_clone() {
        let macro_action = MacroAction {
            macro_text: "test\r".to_string(),
        };
        let cloned = macro_action.clone();
        assert_eq!(cloned.macro_text, macro_action.macro_text);
    }

    // ===========================================
    // KeyAction equality tests
    // ===========================================

    #[test]
    fn test_key_action_equality() {
        assert_eq!(KeyAction::SendCommand, KeyAction::SendCommand);
        assert_ne!(KeyAction::SendCommand, KeyAction::CursorLeft);
        assert_ne!(KeyAction::Copy, KeyAction::Paste);
    }

    #[test]
    fn test_key_action_clone() {
        let action = KeyAction::ScrollCurrentWindowUpPage;
        let cloned = action.clone();
        assert_eq!(action, cloned);
    }
}
