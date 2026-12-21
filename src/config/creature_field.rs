//! Creature-field camera/solver overrides (`global/creature_field.toml`).
//!
//! Personal geometry corrections layered over whatever scene is active:
//! a per-scene override (this backdrop's camera is wrong for me) wins over
//! the blanket override (I always want a flatter field), which wins over
//! the scene's own embedded camera/solver, which wins over the built-in
//! defaults — all field-by-field, unset keys falling through.
//!
//! Deliberately its OWN file, not part of the appearance store: skin
//! commands (.setskin/.saveskin/pack install) must never touch camera
//! tuning, and a separate file needs no carve-outs to guarantee that.
//! Global rather than per-character, like scenes and their bindings — the
//! whole creature-field domain is shared world/preference data.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::skins::{CreatureFieldCamera, CreatureFieldSolver};

/// One override at one scope: values plus an enable flag, so "show me it
/// without my tweak" is a toggle instead of destroying the numbers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldOverride {
    /// Off = keep the values but stop applying them.
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "CreatureFieldCamera::is_empty")]
    pub camera: CreatureFieldCamera,
    #[serde(default, skip_serializing_if = "CreatureFieldSolver::is_empty")]
    pub solver: CreatureFieldSolver,
}

fn default_true() -> bool {
    true
}

/// `enabled` defaults true in code too (not just serde), so a freshly
/// created override applies as soon as a knob is armed.
impl Default for FieldOverride {
    fn default() -> Self {
        Self {
            enabled: true,
            camera: CreatureFieldCamera::default(),
            solver: CreatureFieldSolver::default(),
        }
    }
}

impl FieldOverride {
    /// Nothing to persist: no values and the flag at its default.
    pub fn is_empty(&self) -> bool {
        self.camera.is_empty() && self.solver.is_empty()
    }
}

/// The whole override store.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FieldOverrides {
    /// Applies to every scene (and to the sceneless default camera).
    #[serde(default, skip_serializing_if = "FieldOverride::is_empty")]
    pub blanket: FieldOverride,
    /// Scene name -> override for that scene only. Wins over the blanket.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub scenes: HashMap<String, FieldOverride>,
}

impl FieldOverrides {
    pub fn path() -> anyhow::Result<PathBuf> {
        Ok(super::Config::global_dir()?.join("creature_field.toml"))
    }

    /// Load the store; missing file = defaults, broken file warns and
    /// loads defaults (never a hard error in the game loop).
    pub fn load() -> Self {
        let Ok(path) = Self::path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(contents) => toml::from_str(&contents).unwrap_or_else(|err| {
                tracing::warn!("invalid {}: {} — ignoring overrides", path.display(), err);
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }
}

#[cfg(test)]
mod tests {}
