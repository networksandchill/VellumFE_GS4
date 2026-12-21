//! Skin manifest parsing: the frontend-neutral half of the skin system.
//!
//! A skin is a directory under `~/.vellum-fe/global/skins/<name>/` containing a
//! `skin.toml` manifest plus image assets. This module owns the manifest
//! format, loading, and the canonical injury doll part table; textures,
//! painting, and the calibrator's comment-preserving save live in
//! `frontend/gui/skin.rs`. The split matters because the web frontend
//! serves skin data too and compiles without the `gui` feature (the
//! mobile builds).
//!
//! Manifest format:
//!
//! ```toml
//! [meta]
//! name = "Parchment"
//! description = "Warm paper backgrounds for text windows"
//!
//! # Applies to every window without its own [window.<name>] entry.
//! [window.default.background]
//! image = "bg/paper.png"   # relative to the skin directory (absolute paths allowed)
//! fit = "cover"            # stretch | cover | contain | tile | center
//! opacity = 0.85           # 0.0..=1.0
//! tint = "#c0a878"         # optional multiply tint
//! scrim = 0.3              # 0.0..=1.0 theme-colored overlay for text readability
//!
//! # Windows are matched by their layout window name ("main", "thoughts", ...).
//! [window.main.background]
//! image = "bg/vellum.png"
//! scrim = 0.5
//! ```
//!
//! Image paths are usually relative to the skin directory; absolute paths
//! are allowed on purpose so a skin can reference assets from another
//! install (e.g. a user's local Wrayth art) without copying them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Parsed skin.toml.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SkinManifest {
    /// Per-window graphics keyed by layout window name; the "default" entry
    /// applies to windows without their own entry.
    #[serde(default, rename = "window")]
    pub windows: HashMap<String, WindowSkin>,
    /// Decorative edge overlays keyed by edge name ("top"/"right"/"bottom"/
    /// "left"), painted along a window's edge ON TOP of the nine-slice border.
    /// Each edge may carry a tiling strip (runs the length of the edge) and/or
    /// a corner ornament (anchored to one end) — e.g. StormFront's flourished
    /// right border: a `vertical` strip down the edge with a `panelFrameUnder`
    /// flourish at the top. Applies to every window; the nine-slice border
    /// remains the body frame.
    #[serde(default)]
    pub edges: HashMap<String, EdgeSpec>,
    /// Status icon sprites keyed by indicator id ("kneeling", "STUNNED",
    /// ...; case-insensitive). Replace the built-in vector pictograms in
    /// the dashboard and indicator widgets.
    #[serde(default)]
    pub icons: HashMap<String, String>,
    /// Named nine-slice frames users can assign to individual windows from
    /// the GUI (right-click > Appearance > Skin frame). Independent of the
    /// per-window `[window.<name>.border]` entries, which stay the skin's
    /// authored defaults.
    #[serde(default)]
    pub frames: HashMap<String, BorderSpec>,
    /// Sprite compass replacing the vector rose.
    #[serde(default)]
    pub compass: CompassSkin,
    /// Sprite paperdoll replacing the vector injury doll.
    #[serde(default)]
    pub injury_doll: InjuryDollSkin,
    /// Creature field ground-plane tuning: the solver's camera. Every field
    /// optional; unset values keep the built-in defaults, out-of-range
    /// values clamp with a warning (a bad focal degrades, never drops the
    /// widget). Lives in the skin so art can ship a matched camera, and so
    /// tuning rides the skin hot-reload instead of restart-per-guess.
    #[serde(default)]
    pub creature_field: CreatureFieldSkin,
    /// Nine-slice sprites for interactive dialog-panel controls (Wrayth
    /// `Button`, `DropDownBox`, ...). Keyed by `"<control>"` or
    /// `"<control>.<state>"` where state is one of normal/hover/pressed
    /// (normal is the bare key). Missing entries fall back to the theme.
    #[serde(default)]
    pub controls: HashMap<String, BorderSpec>,
}

/// Sprite compass: a full-square rose image plus one full-square overlay
/// per direction, drawn only while that exit is available. Overlays are
/// authored at the same canvas size as the rose, so positioning lives in
/// the art, not the manifest.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CompassSkin {
    #[serde(default)]
    pub rose: Option<String>,
    /// Direction key ("n", "ne", ... "nw") -> lit overlay image.
    #[serde(flatten)]
    pub directions: HashMap<String, String>,
}

/// Sprite injury doll: a base body image plus, per body part, either a
/// full-canvas overlay per severity or a calibrated anchor point where the
/// frontend draws a generated wound/scar dot. Overlay tables are keyed by
/// body part (protocol names: head, neck, chest, ..., leftArm, nsys) with
/// entries healthy (level 0) and injury1-3 / scar1-3 (levels 1-6).
///
/// A part with ANY overlay art is fully hand-drawn: at a level with no
/// art the base shows through (never a generated dot). A part with no
/// overlay art keeps dot behavior. This supports both authoring schemes —
/// a worst-case base with alpha holes that overlays paint back toward
/// health, or an empty base where every state is its own overlay.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct InjuryDollSkin {
    #[serde(default)]
    pub base: Option<String>,
    /// Calibrated dot positions: part -> [x, y] as fractions (0-1) of the
    /// base image. Written by the in-app calibrator; parts without an
    /// anchor use built-in defaults.
    #[serde(default)]
    pub anchors: HashMap<String, [f32; 2]>,
    /// Styling for the generated dots.
    #[serde(default)]
    pub dots: DollDotSpec,
    /// Named alternate dolls selected by game-state condition, evaluated
    /// in declaration order, first match wins; none matching -> this
    /// default set. A matched variant's set replaces this one wholesale
    /// (full replace — a prone body repositions every part, so its
    /// anchors and overlays must be authored for that layout).
    ///
    /// Declared as a named field (not part of the flattened part tables)
    /// so `[[injury_doll.variants]]` never parses as a body part.
    #[serde(default)]
    pub variants: Vec<DollVariant>,
    /// part -> its overlay art and options.
    #[serde(flatten)]
    pub parts: HashMap<String, DollPartSpec>,
}

/// One body part's manifest entry: overlay art per state, plus options.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DollPartSpec {
    /// State key (healthy / injury1-3 / scar1-3) -> image path.
    #[serde(flatten)]
    pub overlays: HashMap<String, String>,
}

/// One conditional doll variant: a complete replacement doll set plus the
/// condition that activates it. Uses the shared `Condition` vocabulary
/// (hotbar button states, hand icon states), so `indicator` (prone,
/// kneeling, dead, ...), `injury` (area/cmp/level), and `all`/`any`
/// nesting all work here.
#[derive(Debug, Clone, Deserialize)]
pub struct DollVariant {
    pub name: String,
    pub skin: DollSet,
}

/// A complete doll set as carried by a variant: same shape as the default
/// `[injury_doll]` section minus `variants` — variants do not nest. (A
/// `variants` key inside a variant's skin fails parse loudly rather than
/// being silently ignored: the flatten expects part tables.)
#[derive(Debug, Clone, Default, Deserialize)]
pub struct DollSet {
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub anchors: HashMap<String, [f32; 2]>,
    #[serde(default)]
    pub dots: DollDotSpec,
    /// part -> its overlay art and options.
    #[serde(flatten)]
    pub parts: HashMap<String, DollPartSpec>,
}

/// Manifest styling for generated injury dots: a solid circle (wounds) or
/// ring (scars) with the severity numeral inside.
#[derive(Debug, Clone, Deserialize)]
pub struct DollDotSpec {
    /// Fill color for wound dots as "#rrggbb".
    #[serde(default = "default_wound_color")]
    pub wound_color: String,
    /// Ring/numeral color for scar dots as "#rrggbb".
    #[serde(default = "default_scar_color")]
    pub scar_color: String,
    /// Dot opacity, 0.0..=1.0.
    #[serde(default = "default_dot_opacity")]
    pub opacity: f32,
    /// Dot diameter as a fraction of the drawn doll height.
    #[serde(default = "default_dot_diameter")]
    pub diameter: f32,
}

impl Default for DollDotSpec {
    fn default() -> Self {
        Self {
            wound_color: default_wound_color(),
            scar_color: default_scar_color(),
            opacity: default_dot_opacity(),
            diameter: default_dot_diameter(),
        }
    }
}

fn default_wound_color() -> String {
    "#e02020".to_string()
}

fn default_scar_color() -> String {
    "#b8b8b8".to_string()
}

fn default_dot_opacity() -> f32 {
    0.9
}

fn default_dot_diameter() -> f32 {
    0.07
}

/// `[creature_field]` — ground-plane tuning for the creaturefield solver.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CreatureFieldSkin {
    #[serde(default)]
    pub camera: CreatureFieldCamera,
}

/// `[creature_field.camera]` — the six ground-plane parameters. All
/// optional; `None` keeps the solver's built-in default. Names here are
/// the authoring vocabulary and deliberately read plainer than the
/// solver's short field names (`eye_height` → `cam_h`, etc.).
///
/// Serializes too: scenes embed a camera (`StageScene::camera`) and the
/// appearance store carries a per-character override, both written by
/// editors. Unset keys are omitted so a partial override stays partial.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CreatureFieldCamera {
    /// Lens; larger = flatter, less convergence. Default 420.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focal: Option<f32>,
    /// Camera height in card-heights above the plane. Default 1.6.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eye_height: Option<f32>,
    /// Distance to the front row. Default 2.4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near_depth: Option<f32>,
    /// Spacing between rows. Default 1.5.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_depth: Option<f32>,
    /// Vanishing line, px from stage top. Default 96.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub horizon: Option<f32>,
    /// Lateral column spacing. Default 1.15. Note this one is not purely a
    /// camera value — it also feeds placement scoring, so changing it
    /// affects how future arrivals fit, never where placed units stand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_width: Option<f32>,
}

impl CreatureFieldCamera {
    /// No key set — serde skip helper and "nothing to apply" check.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// `[creature_field.solver]` — placement tunables for the creature-field
/// solver. All optional; `None` keeps the solver's built-in default. Same
/// authoring-vocabulary discipline as the camera table: names read plainer
/// than the solver's field names, and bad values clamp with a warning in
/// `FieldParams::apply_solver`. Serializes for the same reason the camera
/// does: scenes embed one, the appearance store can override it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CreatureFieldSolver {
    /// Spawn zone shape: "ellipse" (inscribed spawn ellipse, default) or
    /// "grid" (margin columns, no ellipse).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// Ellipse shrink from the floor edge. Default 0.10.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone_inset: Option<f32>,
    /// Radial centre pull (squared falloff). Default 0.45.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centre_pull: Option<f32>,
    /// Depth bases sampled per square. Default 9.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_samples: Option<u32>,
    /// Depth jitter amplitude, in row depths. Default 0.22.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_jitter: Option<f32>,
    /// Lateral jitter amplitude, in cell widths. Default 0.12.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lateral_jitter: Option<f32>,
    /// Repulsion from neighbours' world depth. Default 0.70.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth_spread: Option<f32>,
    /// Repulsion from neighbours' foot screen y. Default 1.60.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_band_push: Option<f32>,
    /// Row-band kernel width in stage pixels. Default 28.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_band_px: Option<f32>,
    /// Max identity-region coverage a candidate may cause. Default 0.18.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occlusion_cap: Option<f32>,
    /// Soft score noise. Default 0.35.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variation: Option<f32>,
    /// First arrival into an empty field goes front and centre. Default
    /// true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed_front: Option<bool>,
    /// Fall-envelope overlap cost weight. Default 0.9.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fall_reserve: Option<f32>,
    /// Whether the worst envelope overlap is a hard bound. Default true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fall_reserve_hard: Option<bool>,
    /// Separation width basis: "contact" (default) or "card".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separation_basis: Option<String>,
    /// Constraint-loosening notches at the column cap. Default 4.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relax_steps: Option<u32>,
    /// Shuffle the candidate list so ties don't bias. Default true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shuffle_ties: Option<bool>,
}

impl CreatureFieldSolver {
    /// No key set — serde skip helper and "nothing to apply" check.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Canonical body parts: (protocol key, display name, default anchor as
/// fractions of the doll image). Order is the calibrator's click-through
/// order. Back and nervous system have no spot on a front silhouette; by
/// convention they sit in the bottom corners (matching the vector doll's
/// "B"/"N" letters), eyes above the head line.
pub const DOLL_PARTS: &[(&str, &str, [f32; 2])] = &[
    ("head", "head", [0.50, 0.09]),
    ("leftEye", "left eye", [0.44, 0.06]),
    ("rightEye", "right eye", [0.56, 0.06]),
    ("neck", "neck", [0.50, 0.20]),
    ("chest", "chest", [0.50, 0.30]),
    ("abdomen", "abdomen", [0.50, 0.45]),
    ("back", "back", [0.12, 0.92]),
    ("leftArm", "left arm", [0.31, 0.36]),
    ("rightArm", "right arm", [0.69, 0.36]),
    ("leftHand", "left hand", [0.25, 0.53]),
    ("rightHand", "right hand", [0.75, 0.53]),
    ("leftLeg", "left leg", [0.42, 0.75]),
    ("rightLeg", "right leg", [0.58, 0.75]),
    ("nsys", "nervous system", [0.88, 0.92]),
];

/// Severity level for an injury-doll overlay key: healthy -> 0,
/// injury1-3 -> 1-3, scar1-3 -> 4-6.
pub fn severity_level_from_key(key: &str) -> Option<u8> {
    match key {
        "healthy" => Some(0),
        "injury1" => Some(1),
        "injury2" => Some(2),
        "injury3" => Some(3),
        "scar1" => Some(4),
        "scar2" => Some(5),
        "scar3" => Some(6),
        _ => None,
    }
}

/// Inverse of `severity_level_from_key`: 0-6 -> the manifest overlay key.
pub fn severity_key_from_level(level: u8) -> Option<&'static str> {
    match level {
        0 => Some("healthy"),
        1 => Some("injury1"),
        2 => Some("injury2"),
        3 => Some("injury3"),
        4 => Some("scar1"),
        5 => Some("scar2"),
        6 => Some("scar3"),
        _ => None,
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct WindowSkin {
    #[serde(default)]
    pub background: Option<BackgroundSpec>,
    #[serde(default)]
    pub border: Option<BorderSpec>,
}

/// A decorative overlay painted along ONE window edge, over the nine-slice
/// border. It has two independent, optional layers:
///   - `strip`: a sprite tiled (or stretched) along the full length of the
///     edge — e.g. a thin vertical border texture.
///   - `ornament`: a fixed sprite anchored to one END of the edge — e.g. a
///     corner flourish. `anchor` picks the end ("start" = top/left,
///     "end" = bottom/right); the ornament keeps its native size.
/// `thickness` is how far (in source px × scale) the overlay reaches inward
/// from the edge; `scale` maps source px to on-screen points.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EdgeSpec {
    /// Tiling/stretched strip run along the edge.
    #[serde(default)]
    pub strip: Option<String>,
    /// `true` tiles the strip along the edge; `false` (default) stretches it.
    #[serde(default)]
    pub tile: bool,
    /// Corner ornament anchored to one end of the edge.
    #[serde(default)]
    pub ornament: Option<String>,
    /// Which end the ornament anchors to: "start" (top/left) or "end"
    /// (bottom/right). Defaults to "start".
    #[serde(default)]
    pub anchor: Option<String>,
    /// Inward reach of the overlay from the edge, in source px (× `scale`).
    /// When absent the strip's own cross-axis size is used.
    #[serde(default)]
    pub thickness: Option<f32>,
    /// Source-px → on-screen-point multiplier.
    #[serde(default = "default_border_scale")]
    pub scale: f32,
}

/// Nine-slice border image: the `slice` insets (source pixels, top/right/
/// bottom/left) split the image into corners (drawn fixed), edges
/// (stretched along one axis), and a center (skipped — the window fill or
/// background image shows through).
#[derive(Debug, Clone, Deserialize)]
pub struct BorderSpec {
    /// Image path, relative to the skin directory (absolute allowed).
    pub image: String,
    /// Slice insets in source pixels: [top, right, bottom, left].
    pub slice: [f32; 4],
    /// Multiplier from source pixels to on-screen points for the border
    /// thickness (1.0 = native size).
    #[serde(default = "default_border_scale")]
    pub scale: f32,
}

fn default_border_scale() -> f32 {
    1.0
}

#[derive(Debug, Clone, Deserialize)]
pub struct BackgroundSpec {
    /// Image path, relative to the skin directory (absolute allowed).
    pub image: String,
}

/// Read and parse `skins/<name>/skin.toml`. Returns the manifest and the
/// skin directory (for resolving relative image paths).
pub fn load_manifest(name: &str) -> anyhow::Result<(SkinManifest, PathBuf)> {
    let root = crate::config::Config::skins_dir()?.join(name);
    let manifest_path = root.join("skin.toml");
    let contents = std::fs::read_to_string(&manifest_path)
        .map_err(|err| anyhow::anyhow!("cannot read {}: {}", manifest_path.display(), err))?;
    let manifest: SkinManifest = toml::from_str(&contents)
        .map_err(|err| anyhow::anyhow!("invalid {}: {}", manifest_path.display(), err))?;
    Ok((manifest, root))
}

/// Resolve a manifest image path to a filesystem path. Absolute paths are
/// taken as-is; relative paths resolve against the skin directory first,
/// then the shared image pool (`~/.vellum-fe/global/images/`) — so a skin
/// can reference pooled art ("icons/rogue.png", "frames/brass.png",
/// "dolls/human.png", ...) without copying it. When neither location has
/// the file, the skin-local path is returned so the caller's error names
/// the natural spot.
pub fn resolve_image_path(root: &Path, image: &str) -> PathBuf {
    let raw = Path::new(image);
    if raw.is_absolute() {
        return raw.to_path_buf();
    }
    let local = root.join(raw);
    if local.is_file() {
        return local;
    }
    if let Ok(pool) = crate::config::Config::global_images_dir() {
        let pooled = pool.join(raw);
        if pooled.is_file() {
            return pooled;
        }
    }
    local
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(toml_src: &str) -> SkinManifest {
        toml::from_str(toml_src).expect("manifest should parse")
    }

    #[test]
    fn manifest_parses_widget_art_sections() {
        let manifest = manifest(
            r#"
            [icons]
            kneeling = "icons/kneel.png"
            STUNNED = "icons/stunned.png"

            [compass]
            rose = "compass/rose.png"
            n = "compass/n.png"
            up = "compass/up.png"

            [injury_doll]
            base = "doll/base.png"

            [injury_doll.head]
            injury1 = "doll/head_i1.png"
            scar3 = "doll/head_s3.png"
            "#,
        );
        assert_eq!(manifest.icons["kneeling"], "icons/kneel.png");
        assert_eq!(manifest.icons["STUNNED"], "icons/stunned.png");
        assert_eq!(manifest.compass.rose.as_deref(), Some("compass/rose.png"));
        assert_eq!(manifest.compass.directions["n"], "compass/n.png");
        assert_eq!(manifest.compass.directions["up"], "compass/up.png");
        assert_eq!(manifest.injury_doll.base.as_deref(), Some("doll/base.png"));
        assert_eq!(
            manifest.injury_doll.parts["head"].overlays["injury1"],
            "doll/head_i1.png"
        );
        assert_eq!(
            manifest.injury_doll.parts["head"].overlays["scar3"],
            "doll/head_s3.png"
        );
    }

    #[test]
    fn manifest_parses_doll_anchors_and_dots() {
        let manifest = manifest(
            r##"
            [injury_doll]
            base = "doll/base.png"

            [injury_doll.anchors]
            head = [0.5, 0.09]
            leftArm = [0.31, 0.36]

            [injury_doll.dots]
            wound_color = "#aa0000"
            opacity = 0.5

            [injury_doll.nsys]
            injury1 = "doll/nerves_i1.png"
            "##,
        );
        assert_eq!(manifest.injury_doll.anchors["head"], [0.5, 0.09]);
        assert_eq!(manifest.injury_doll.anchors["leftArm"], [0.31, 0.36]);
        assert_eq!(manifest.injury_doll.dots.wound_color, "#aa0000");
        assert_eq!(manifest.injury_doll.dots.opacity, 0.5);
        // Unset dot fields keep their defaults.
        assert_eq!(manifest.injury_doll.dots.scar_color, "#b8b8b8");
        assert_eq!(manifest.injury_doll.dots.diameter, 0.07);
        // The flattened overlay tables still parse alongside the named
        // anchors/dots tables.
        assert_eq!(
            manifest.injury_doll.parts["nsys"].overlays["injury1"],
            "doll/nerves_i1.png"
        );
        assert!(!manifest.injury_doll.parts.contains_key("anchors"));
        assert!(!manifest.injury_doll.parts.contains_key("dots"));
    }

    #[test]
    fn severity_levels_map_injuries_then_scars() {
        assert_eq!(severity_level_from_key("healthy"), Some(0));
        assert_eq!(severity_level_from_key("injury1"), Some(1));
        assert_eq!(severity_level_from_key("injury3"), Some(3));
        assert_eq!(severity_level_from_key("scar1"), Some(4));
        assert_eq!(severity_level_from_key("scar3"), Some(6));
        assert_eq!(severity_level_from_key("injury4"), None);
        assert_eq!(severity_level_from_key("base"), None);
        // Round-trip: every level 0-6 maps to a key and back.
        for level in 0..=6u8 {
            let key = severity_key_from_level(level).unwrap();
            assert_eq!(severity_level_from_key(key), Some(level));
        }
        assert_eq!(severity_key_from_level(7), None);
    }

    #[test]
    fn healthy_overlay_key_parses_as_level_zero_art() {
        let manifest = manifest(
            r#"
            [injury_doll]
            base = "doll/base.png"

            [injury_doll.leftArm]
            healthy = "doll/arm_ok.png"
            injury2 = "doll/arm_i2.png"
            "#,
        );
        assert_eq!(
            manifest.injury_doll.parts["leftArm"].overlays["healthy"],
            "doll/arm_ok.png"
        );
        assert_eq!(
            manifest.injury_doll.parts["leftArm"].overlays["injury2"],
            "doll/arm_i2.png"
        );
    }

    #[test]
    fn variants_do_not_nest() {
        // A variants array inside a variant's skin must fail parse loudly
        // (the skin's flatten expects part tables of strings), not be
        // silently ignored.
        let result: Result<SkinManifest, _> = toml::from_str(
            r#"
            [injury_doll]
            base = "doll/base.png"

            [[injury_doll.variants]]
            name = "downed"
            when = { type = "indicator", id = "prone", active = true }
            [injury_doll.variants.skin]
            base = "doll/downed.png"
            [[injury_doll.variants.skin.variants]]
            name = "nested"
            when = { type = "indicator", id = "dead", active = true }
            [injury_doll.variants.skin.variants.skin]
            base = "doll/dead.png"
            "#,
        );
        assert!(result.is_err(), "nested variants should be a parse error");
    }
}
