//! Stage scenes: a saved backdrop plus scenery props for the creature
//! field. Authored in Vellum Studio's Stage today; the client's future
//! scenes feature reads the same files through the same production
//! renderer (`render_creature_field_content` takes the scene as an
//! optional input, None everywhere in the game for now).
//!
//! Whole-file load/save like `config::appearance` — a scene is one
//! authored unit, not layered settings. Files live at
//! `global/scenes/<name>.toml` so scenes are shared across characters
//! like the rest of the pool.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::skins::{CreatureFieldCamera, CreatureFieldSolver};

/// One authored scene: what stands behind (and among) the creature cards.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StageScene {
    /// Backdrop image, pool-relative ("scenes/desert.png"), painted
    /// cover-fit behind the floor. None = no image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Backdrop fill color ("#rrggbb"), painted under the image (and the
    /// only backdrop when no image is set). None = the widget's default
    /// panel fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<String>,
    /// Scenery props, interleaved with creature cards by depth.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub props: Vec<SceneProp>,
    /// The ground-plane camera this backdrop was tuned against — the
    /// perspective is a property of the painting, so it rides in the scene.
    /// Unset keys keep the solver's built-in defaults; the Studio's Save
    /// embeds all six so a saved scene reproduces exactly.
    #[serde(default, skip_serializing_if = "CreatureFieldCamera::is_empty")]
    pub camera: CreatureFieldCamera,
    /// Placement tunables for this scene ("this cave is narrow"). Same
    /// unset-keeps-default semantics as the camera.
    #[serde(default, skip_serializing_if = "CreatureFieldSolver::is_empty")]
    pub solver: CreatureFieldSolver,
}

/// One placed prop: pool art standing on the floor like a creature card
/// does — feet-anchored at the ground projection of (x, z), scaled through
/// the same perspective the cards use.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneProp {
    /// Pool-relative art ("scenery/rock.png"). A `<image>.toml` creature
    /// sidecar beside it supplies feet anchor / footprint / world size.
    pub image: String,
    /// Stage-space x of the foot point (0..solver STAGE_W, 880).
    pub x: f32,
    /// World depth on the camera axis (same units as FieldParams z0/dz).
    pub z: f32,
    /// World-height multiplier on the sidecar size (or the 1.0 default).
    #[serde(default = "default_prop_scale")]
    pub scale: f32,
    /// Draw a contact shadow under the prop (footprint ellipse). Props
    /// default shadowless — most scenery is painted with its own grounding.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shadow: bool,
}

fn default_prop_scale() -> f32 {
    1.0
}

impl StageScene {
    /// File path for a scene name. Names are file stems; path separators
    /// are refused rather than sanitized away (a scene named "a/b" would
    /// silently save somewhere its lister never looks).
    pub fn path(name: &str) -> anyhow::Result<PathBuf> {
        let name = name.trim();
        if name.is_empty() || name.contains(['/', '\\']) {
            anyhow::bail!("invalid scene name '{name}'");
        }
        Ok(super::Config::scenes_dir()?.join(format!("{name}.toml")))
    }

    /// Load one scene by name.
    pub fn load(name: &str) -> anyhow::Result<Self> {
        let path = Self::path(name)?;
        let contents = std::fs::read_to_string(&path)
            .map_err(|err| anyhow::anyhow!("cannot read {}: {}", path.display(), err))?;
        toml::from_str(&contents)
            .map_err(|err| anyhow::anyhow!("invalid {}: {}", path.display(), err))
    }
}

// ---------------------------------------------------------------------------
// Scene selection: the FILENAME is the binding (owner decision). A stem
// starting with a room uid binds that room — the rest of the stem is human
// garnish. Otherwise the stem is matched (sanitized, case-insensitive)
// against the room title, then the mapdb location, then the literal
// "default". No bindings file, no metadata: rename a file, rebind a room.
// ---------------------------------------------------------------------------

/// Both sides of every match go through this: lowercase, strip characters
/// that can't appear in a filename (defensive — Windows forbids them),
/// collapse runs of whitespace, and treat `_` as a space (filenames use
/// `_` for spaces; menus render the space back). Deterministic so
/// `matchable(stem) == matchable(title)` holds for generated stems.
pub fn matchable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() || ch == '_' {
            pending_space = true;
            continue;
        }
        if matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            continue;
        }
        if pending_space && !out.is_empty() {
            out.push(' ');
        }
        pending_space = false;
        for lower in ch.to_lowercase() {
            out.push(lower);
        }
    }
    out
}

/// The room uid a scene stem binds, when it leads with one: digits up to
/// the first non-digit. `"47009 - Kitchen Garden"` -> 47009; a stem with
/// no leading digits binds by text instead.
pub fn stem_uid(stem: &str) -> Option<i64> {
    let digits: String = stem.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse().ok()
}

/// Pick the scene for a room from the saved scene names:
/// uid -> room title -> mapdb location -> "default". Text tiers compare
/// sanitized and case-insensitive; ties break to the first name in sorted
/// order (the caller passes `list_scenes()`, which is sorted).
pub fn resolve_scene<'a>(
    names: &'a [String],
    uid: Option<i64>,
    title: Option<&str>,
    location: Option<&str>,
) -> Option<&'a str> {
    if let Some(uid) = uid {
        if let Some(name) = names.iter().find(|n| stem_uid(n) == Some(uid)) {
            return Some(name);
        }
    }
    let text_match = |wanted: Option<&str>| -> Option<&'a str> {
        let wanted = matchable(wanted?);
        if wanted.is_empty() {
            return None;
        }
        names
            .iter()
            .find(|n| stem_uid(n).is_none() && matchable(n) == wanted)
            .map(String::as_str)
    };
    text_match(title)
        .or_else(|| text_match(location))
        .or_else(|| {
            names
                .iter()
                .find(|n| matchable(n) == "default")
                .map(String::as_str)
        })
}

/// Saved scene names (file stems), sorted. A missing folder is an empty
/// list, not an error.
pub fn list_scenes() -> Vec<String> {
    let Ok(dir) = super::Config::scenes_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() || path.extension().and_then(|e| e.to_str()) != Some("toml") {
                return None;
            }
            path.file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_owned)
        })
        .collect();
    names.sort();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_resolution_uid_then_title_then_location_then_default() {
        let names: Vec<String> = [
            "47009 - Kitchen Garden, Castle Anwyn",
            "Castle Anwyn, Kitchen Garden",
            "Wehnimer's Landing",
            "default",
        ]
        .map(str::to_string)
        .to_vec();
        // Leading uid wins; the rest of the stem is human garnish.
        assert_eq!(
            resolve_scene(&names, Some(47009), Some("Anywhere"), Some("Anywhere")),
            Some("47009 - Kitchen Garden, Castle Anwyn")
        );
        // No uid match -> exact (sanitized, case-insensitive) title.
        assert_eq!(
            resolve_scene(&names, Some(1), Some("castle anwyn, kitchen garden"), None),
            Some("Castle Anwyn, Kitchen Garden")
        );
        // Then mapdb location, then the literal default.
        assert_eq!(
            resolve_scene(&names, None, Some("Elsewhere"), Some("Wehnimer's Landing")),
            Some("Wehnimer's Landing")
        );
        assert_eq!(resolve_scene(&names, None, None, None), Some("default"));
        assert_eq!(resolve_scene(&[], None, Some("x"), None), None);
    }
}
