//! Tab moves: tear a tabbedtext tab out into its own text window, join a
//! text window into a tabbed one as a tab, convert a window between the two
//! kinds in place, reorder tabs — and undo any of them. Design in
//! `.beads/artifacts/tab-tear-out/spec.md` (§0–§3).
//!
//! Each operation is one atomic method on `AppCore`: a tab's streams leave
//! one subscriber and reach the other inside a single call, so no server
//! line can arrive between and fall to the fallback route. Scrollback is
//! lifted out *before* the sync that would drop it and installed afterwards
//! through [`install_text_buffer`], the only way a buffer ever enters a
//! window here. That helper also copies the resolved stream list into
//! `TextContent.streams` — the field that routes a standalone window, and
//! one a tab's buffer never had filled (tabs route by their definition).
//!
//! Undo is a snapshot restore with a dedicated inverse per operation, never
//! a replay of the opposite move (a replay would mint a fresh `custom-*`
//! name and lose the original window's settings). It applies only while the
//! layout defs still hash to what they were right after the move.

use super::AppCore;
use crate::config::{TabbedTextTab, TabbedTextWidgetData, WindowDef};
use crate::data::widget::{TabId, TabbedTextContent};
use crate::data::WindowContent;
use std::collections::hash_map::DefaultHasher;
use std::fmt;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabMoveKind {
    /// Tabs changed order within one window.
    Reorder,
}

/// What a move did, in the terms a frontend needs to follow it: which
/// window holds the content now, which renderer id it had and has (for
/// scroll-state migration), which windows changed, and which appeared or
/// vanished (for shell-key reconciliation and placement).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabMoveReceipt {
    pub kind: TabMoveKind,
    /// Window now holding the moved content.
    pub window: String,
    /// The tab now holding it, if it lives in a tabbed window.
    pub tab_id: Option<TabId>,
    pub old_scroll_id: String,
    pub new_scroll_id: String,
    /// Every window whose definition or content changed.
    pub affected_windows: Vec<String>,
    /// `(window, from, to)` for every `buffer_size` the move changed.
    pub capacity_changed: Vec<(String, usize, usize)>,
    /// A window that no longer exists after this move.
    pub removed_window: Option<String>,
    /// A window that exists only because of this move.
    pub created_window: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TabMoveError {
    NoSuchWindow(String),
    NotTabbed(String),
    /// Undo: the layout defs changed since the move.
    LayoutChanged,
    NothingToUndo,
    /// A layout operation failed (message from the layout layer).
    Layout(String),
}

impl fmt::Display for TabMoveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchWindow(name) => write!(f, "no window named '{name}'"),
            Self::NotTabbed(name) => write!(f, "'{name}' is not a tabbed text window"),
            Self::LayoutChanged => write!(f, "can't undo — the layout changed"),
            Self::NothingToUndo => write!(f, "nothing to undo"),
            Self::Layout(msg) => write!(f, "{msg}"),
        }
    }
}

/// The snapshot each move leaves behind so its inverse can restore the
/// original state exactly — original definitions, the tab's position, and
/// the selection that was showing.
#[derive(Clone, Debug)]
pub enum UndoTabMove {
    Reorder {
        window: String,
        tab_ids_before: Vec<TabId>,
        prev_active: Option<TabId>,
    },
}

#[derive(Clone, Debug)]
pub struct UndoRecord {
    pub op: UndoTabMove,
    /// Hash of every layout def right after the move; undo applies only
    /// while the current defs still hash to this.
    pub layout_hash: u64,
    /// Opaque placement the GUI stashes (rect, zone, anchors, group …) for
    /// the window this move removed or re-placed. Core never reads it; it
    /// is handed back on undo. The TUI leaves it `Null`.
    pub gui: serde_json::Value,
}

/// What an undo produced: the receipt describing the restoring move, plus
/// the GUI placement blob that was stashed with the record.
#[derive(Clone, Debug, PartialEq)]
pub struct UndoOutcome {
    pub receipt: TabMoveReceipt,
    pub gui: serde_json::Value,
}

/// Renderer id of a standalone text window's content.
pub fn scroll_id_for_window(window: &str) -> String {
    window.to_string()
}

/// Renderer id of one tab's content, keyed by the tab's stable id so a
/// removal or reorder never hands one tab's scroll state to a neighbour.
pub fn scroll_id_for_tab(window: &str, tab_id: TabId) -> String {
    format!("{window}::tab#{tab_id}")
}

impl AppCore {
    // ---- shared plumbing ---------------------------------------------------

    /// Hash of every layout definition (ids and counters included). Any def
    /// mutation through any path changes it, which is what lets undo refuse
    /// safely without every editor knowing undo exists.
    pub fn layout_hash(&self) -> u64 {
        let bytes = serde_json::to_vec(&self.layout.windows).unwrap_or_default();
        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        hasher.finish()
    }

    /// Forget the pending undo. Called from `init_windows` (every wholesale
    /// layout replacement rebuilds the buffers undo would restore onto).
    pub fn invalidate_tab_undo(&mut self) {
        self.last_tab_move = None;
    }

    fn record_tab_undo(&mut self, op: UndoTabMove) {
        self.last_tab_move = Some(UndoRecord {
            op,
            layout_hash: self.layout_hash(),
            gui: serde_json::Value::Null,
        });
    }

    fn finish_tab_move(&mut self) {
        self.message_processor
            .update_text_stream_subscribers(&self.ui_state);
        self.schedule_layout_autosave();
        self.needs_render = true;
    }

    fn tabbed_def_mut(&mut self, name: &str) -> Result<&mut TabbedTextWidgetData, TabMoveError> {
        match self.layout.windows.iter_mut().find(|w| w.name() == name) {
            Some(WindowDef::TabbedText { data, .. }) => Ok(data),
            Some(_) => Err(TabMoveError::NotTabbed(name.to_string())),
            None => Err(TabMoveError::NoSuchWindow(name.to_string())),
        }
    }

    fn live_tabbed_mut(&mut self, name: &str) -> Result<&mut TabbedTextContent, TabMoveError> {
        match self.ui_state.windows.get_mut(name) {
            Some(window) => match &mut window.content {
                WindowContent::TabbedText(tabbed) => Ok(tabbed),
                _ => Err(TabMoveError::NotTabbed(name.to_string())),
            },
            None => Err(TabMoveError::NoSuchWindow(name.to_string())),
        }
    }

    // ---- the moves ---------------------------------------------------------

    /// Reorder `window`'s tabs to `tab_ids` (a permutation of the current
    /// ids). Buffers and the active tab follow their ids.
    pub fn reorder_tabs(
        &mut self,
        window: &str,
        tab_ids: &[TabId],
    ) -> Result<TabMoveReceipt, TabMoveError> {
        let prev_active = self.live_tabbed_mut(window)?.active_tab_id();
        let tab_ids_before = {
            let data = self.tabbed_def_mut(window)?;
            data.normalize_tab_ids();
            let before: Vec<TabId> = data.tabs.iter().map(|t| t.id).collect();
            let mut sorted_new = tab_ids.to_vec();
            sorted_new.sort_unstable();
            let mut sorted_old = before.clone();
            sorted_old.sort_unstable();
            if sorted_new != sorted_old {
                return Err(TabMoveError::Layout(
                    "reorder must list every current tab id exactly once".to_string(),
                ));
            }
            let mut by_id: std::collections::HashMap<TabId, TabbedTextTab> =
                data.tabs.drain(..).map(|t| (t.id, t)).collect();
            data.tabs = tab_ids.iter().filter_map(|id| by_id.remove(id)).collect();
            before
        };
        self.sync_tabbed_window_tabs_keep(window, prev_active);
        self.finish_tab_move();
        self.record_tab_undo(UndoTabMove::Reorder {
            window: window.to_string(),
            tab_ids_before,
            prev_active,
        });
        let active_scroll = prev_active
            .map(|id| scroll_id_for_tab(window, id))
            .unwrap_or_else(|| scroll_id_for_window(window));
        Ok(TabMoveReceipt {
            kind: TabMoveKind::Reorder,
            window: window.to_string(),
            tab_id: prev_active,
            old_scroll_id: active_scroll.clone(),
            new_scroll_id: active_scroll,
            affected_windows: vec![window.to_string()],
            capacity_changed: Vec::new(),
            removed_window: None,
            created_window: None,
        })
    }

    // ---- undo --------------------------------------------------------------

    /// Restore the state before the last tab move. Refuses — and forgets the
    /// record — if the layout defs changed since, or if the windows the
    /// record names are no longer what it expects.
    pub fn undo_tab_move(&mut self) -> Result<UndoOutcome, TabMoveError> {
        let record = self
            .last_tab_move
            .take()
            .ok_or(TabMoveError::NothingToUndo)?;
        if self.layout_hash() != record.layout_hash {
            return Err(TabMoveError::LayoutChanged);
        }
        let gui = record.gui;

        let receipt = match record.op {
            UndoTabMove::Reorder {
                window,
                tab_ids_before,
                prev_active,
            } => {
                let receipt = self.reorder_tabs(&window, &tab_ids_before)?;
                // Restore the selection the record remembers, not the one
                // the reorder just kept.
                if let Some(id) = prev_active {
                    let tabbed = self.live_tabbed_mut(&window)?;
                    tabbed.select_tab_id(id);
                }
                receipt
            }
        };

        // Undo is single-level: the record is consumed, never re-armed.
        self.last_tab_move = None;
        self.finish_tab_move();
        Ok(UndoOutcome { receipt, gui })
    }
}

#[cfg(test)]
mod tests;

impl std::error::Error for TabMoveError {}
