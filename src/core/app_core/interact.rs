//! Interact mode: pointer-free focus cycling over room entities.
//!
//! A frontend puts the app in `InputMode::Interact` (keybind action
//! `interact_mode`), then routes arrow/enter/escape input here. Up/down
//! cycle entities within a category, left/right switch categories,
//! activate opens the server context menu (or walks an exit). Focus is
//! remembered by stable key (exist id / exit direction) so room updates
//! rewriting the entity lists don't steal it.

use super::AppCore;
use crate::data::ui_state::{InputMode, InteractCategory, InteractState};

/// What activating the focused entity should do.
#[derive(Clone, Debug, PartialEq)]
pub enum InteractAction {
    /// Server context-menu round-trip (`_menu #<exist> <counter>`).
    Menu { exist_id: String, noun: String },
    /// Direct game command (exits).
    Command(String),
}

/// One focusable entity in the current room.
#[derive(Clone, Debug, PartialEq)]
pub struct InteractEntity {
    /// Display / speech label (e.g. "a muddy hog (stunned)").
    pub label: String,
    /// Stable identity across list rebuilds: exist id or exit direction.
    pub key: String,
    pub action: InteractAction,
}

/// Compass short code -> movement command word.
fn exit_command(dir: &str) -> &str {
    match dir {
        "n" => "north",
        "ne" => "northeast",
        "e" => "east",
        "se" => "southeast",
        "s" => "south",
        "sw" => "southwest",
        "w" => "west",
        "nw" => "northwest",
        other => other, // up, down, out arrive as full words
    }
}

/// Fallback noun for entities whose feed omitted one: last word of the
/// display name (menus want "hog", not "a muddy hog").
fn fallback_noun(name: &str) -> String {
    name.rsplit(' ').next().unwrap_or(name).to_string()
}

impl AppCore {
    /// Toggle interact mode (keybind action `interact_mode`).
    pub fn toggle_interact_mode(&mut self) {
        if self.ui_state.input_mode == InputMode::Interact {
            self.exit_interact_mode();
        } else {
            self.enter_interact_mode();
        }
    }

    pub fn enter_interact_mode(&mut self) {
        let Some(category) = self.first_populated_category() else {
            self.add_system_message("Interact: nothing here to interact with.");
            return;
        };
        self.ui_state.interact = Some(InteractState {
            category,
            index: 0,
            focus_key: None,
        });
        self.ui_state.input_mode = InputMode::Interact;
        self.sync_interact_focus();
        self.announce_interact_focus();
        self.needs_render = true;
    }

    pub fn exit_interact_mode(&mut self) {
        self.ui_state.interact = None;
        if self.ui_state.input_mode == InputMode::Interact {
            self.ui_state.input_mode = InputMode::Normal;
        }
        self.needs_render = true;
    }

    /// Entities for one category, in display order.
    pub fn interact_entities(&self, category: InteractCategory) -> Vec<InteractEntity> {
        match category {
            InteractCategory::Creatures => self
                .game_state
                .room_creatures
                .iter()
                .map(|c| {
                    let statuses = c.display_statuses();
                    let label = if statuses.is_empty() {
                        c.name.clone()
                    } else {
                        format!("{} ({})", c.name, statuses.join(", "))
                    };
                    let exist = c.id.trim_start_matches('#').to_string();
                    InteractEntity {
                        label,
                        key: exist.clone(),
                        action: InteractAction::Menu {
                            exist_id: exist,
                            noun: c.noun.clone().unwrap_or_else(|| fallback_noun(&c.name)),
                        },
                    }
                })
                .collect(),
            InteractCategory::Objects => self
                .game_state
                .room_objects
                .iter()
                .map(|o| {
                    let exist = o.id.trim_start_matches('#').to_string();
                    InteractEntity {
                        label: o.name.clone(),
                        key: exist.clone(),
                        action: InteractAction::Menu {
                            exist_id: exist,
                            noun: o.noun.clone().unwrap_or_else(|| fallback_noun(&o.name)),
                        },
                    }
                })
                .collect(),
            InteractCategory::Players => self
                .game_state
                .room_players
                .iter()
                .map(|p| {
                    let exist = p.id.trim_start_matches('#').to_string();
                    InteractEntity {
                        label: p.name.clone(),
                        key: exist.clone(),
                        action: InteractAction::Menu {
                            exist_id: exist,
                            noun: p.name.clone(),
                        },
                    }
                })
                .collect(),
            InteractCategory::Exits => self
                .game_state
                .compass_dirs
                .iter()
                .map(|dir| {
                    let command = exit_command(dir).to_string();
                    InteractEntity {
                        label: command.clone(),
                        key: dir.clone(),
                        action: InteractAction::Command(command),
                    }
                })
                .collect(),
        }
    }

    fn first_populated_category(&self) -> Option<InteractCategory> {
        InteractCategory::ORDER
            .into_iter()
            .find(|cat| !self.interact_entities(*cat).is_empty())
    }

    /// Re-resolve the stored focus against current entity lists: find the
    /// remembered key, else clamp the index into range. Call before any
    /// read so room churn between frames can't leave a stale index.
    fn sync_interact_focus(&mut self) {
        let Some(state) = self.ui_state.interact.clone() else {
            return;
        };
        let entities = self.interact_entities(state.category);
        let Some(interact) = self.ui_state.interact.as_mut() else {
            return;
        };
        if entities.is_empty() {
            interact.index = 0;
            interact.focus_key = None;
            return;
        }
        if let Some(found) = state
            .focus_key
            .as_deref()
            .and_then(|key| entities.iter().position(|e| e.key == key))
        {
            interact.index = found;
        } else {
            interact.index = state.index.min(entities.len() - 1);
            interact.focus_key = Some(entities[interact.index].key.clone());
        }
    }

    /// Currently focused entity with its position: (category, index, count, entity).
    pub fn interact_current(&self) -> Option<(InteractCategory, usize, usize, InteractEntity)> {
        let state = self.ui_state.interact.as_ref()?;
        let entities = self.interact_entities(state.category);
        let entity = entities.get(state.index)?.clone();
        Some((state.category, state.index, entities.len(), entity))
    }

    /// Fill `<target_id>` / `<target_noun>` in a macro from the focused
    /// interact entity, so a bound `target #<target_id>\rincant 611\r`
    /// attacks whatever the focus ring is on. Text without placeholders
    /// passes through untouched; None means the macro needs a target but
    /// none is focused (mode off, empty category, or an exit) — callers
    /// drop the command instead of sending the literal placeholder.
    pub fn substitute_interact_placeholders(&self, text: String) -> Option<String> {
        if !text.contains("<target_id>") && !text.contains("<target_noun>") {
            return Some(text);
        }
        let (_, _, _, entity) = self.interact_current()?;
        let InteractAction::Menu { exist_id, noun } = entity.action else {
            return None; // exits have no exist id
        };
        Some(
            text.replace("<target_id>", &exist_id)
                .replace("<target_noun>", &noun),
        )
    }

    fn announce_interact_focus(&mut self) {
        if let Some((category, _, _, entity)) = self.interact_current() {
            let text = format!("{}, {}", entity.label, category.label());
            self.announce_interact(&text);
        }
    }

    /// Speak interact-mode feedback when TTS is on (focus changes are
    /// ephemeral UI, not game text — bypass the queue).
    fn announce_interact(&mut self, text: &str) {
        if self.tts_manager.is_enabled() {
            if let Err(err) = self.tts_manager.speak_text_now(text) {
                tracing::debug!("interact TTS announce failed: {}", err);
            }
        }
    }
}

#[cfg(test)]
mod tests {}
