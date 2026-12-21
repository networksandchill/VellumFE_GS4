//! Creature cards: sprite-based creature display (the `creaturefield`
//! widget). This module grows phase by phase; P0 is the vocabulary layer.
//!
//! Settled decisions (see the creature-cards plan):
//! - Noun/family for art resolution come from Vellum's own room-objs parse,
//!   never from Lich/CreatureBar's Ruby side.
//! - Creatures take wounds only (injury1-3 + healthy) — no scars. The doll
//!   loader's scar states are optional-and-absent on the creature side.
//! - Status overlay art is shared across all families, never per-family.
//! - CreatureBar's 16-part vocabulary maps onto the doll's 14 parts at this
//!   adapter rather than rippling foot parts and a `nerves` rename into the
//!   player-doll ecosystem and its published assets.

pub mod geometry;
pub mod naming;
pub mod solver;

use crate::core::state::GameState;

/// World units per foot of bestiary height: a 6 ft human is the 1.2-unit
/// default card. Shared with the template-canvas art path (a sidecar
/// `px_per_foot` maps canvas pixels → feet → world units through this).
pub const UNITS_PER_FOOT: f32 = 0.2;

/// Whether a room creature belongs on the creature field. The targets-list
/// gate (hostile + valid_target) EXCEPT death: a corpse keeps its card,
/// tinted, until looting drops it from the roster — its square frees then.
pub fn field_member(c: &crate::core::state::Creature, excluded_nouns: &[String]) -> bool {
    let hostile = c.flags.as_ref().is_some_and(|f| f.hostile);
    hostile && (c.is_valid_target(excluded_nouns) || c.is_dead())
}

/// Card size for one creature, resolved at arrival — synchronously, so
/// the solver reserves the right room before any art has loaded.
///
/// Scale cascade: bestiary `height` (feet; a ~6 ft human is the 1.2-unit
/// default card) → bestiary `size` bucket → default. Clamped so extremes
/// stay readable — a rat still gets a visible card, a dragon still fits
/// the stage; relative size within the clamp is information and is never
/// normalized away. Bosses keep at least the old visibility bump on top.
pub fn card_size_for(c: &crate::core::state::Creature) -> solver::CardSize {
    let (standing, prone) = card_boxes_for(c);
    let lying = c.is_dead() || c.flags.as_ref().is_some_and(|f| f.has_flag("prone"));
    if lying {
        prone
    } else {
        standing
    }
}

/// Both pose boxes for one creature, pose-agnostic: (standing, prone).
/// The solver reserves the union of the two (the fall envelope) at
/// arrival, so a later pose swap never needs to move anyone.
///
/// Resolved through the SHARED geometry contract (`geometry` module):
/// bestiary reference height + the art's cached calibration (sidecar
/// `size` absolute override, content aspect, footprint span), so the
/// reservation and hit rectangle agree with what the renderer draws.
/// Calibration comes from the process-wide store, fed by the frontend's
/// art prepare pass (sidecar TOML + alpha bounds, read there — never
/// inside placement loops); tokens without an entry get the historical
/// deterministic fallback, and the store revision recalibrates placed
/// units in place when metadata arrives later.
pub fn card_boxes_for(c: &crate::core::state::Creature) -> (solver::CardSize, solver::CardSize) {
    let g = geometry_for(c);
    (g.standing, g.prone)
}

/// The full shared geometry for one creature, calibration included.
pub fn geometry_for(c: &crate::core::state::Creature) -> geometry::CreatureGeometry {
    let token = naming::name_token(&c.name);
    let cal = geometry::calibrations()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .resolve(&token);
    geometry::resolve_geometry(c, cal.as_ref())
}

/// Bestiary body type (`biped`/`quadruped`/`avian`/`ooze`…), lowercased,
/// matched with the same exact-name-then-noun-agreement discipline as
/// [`bestiary_height_units`].
fn bestiary_body_type(name: &str, noun: Option<&str>) -> Option<String> {
    let canonical = naming::canonical_name(name);
    let noun = noun
        .filter(|n| !n.trim().is_empty())
        .map(str::to_string)
        .or_else(|| canonical.split_whitespace().last().map(str::to_string))?;
    let db = crate::core::bestiary::format::shared();
    let entries = db.by_noun(&noun);
    let of = |e: &&crate::core::bestiary::CreatureEntry| -> Option<String> {
        e.creature_type
            .as_deref()
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
    };
    if let Some(entry) = entries
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(&canonical))
    {
        return of(&entry);
    }
    let mut types = entries.iter().filter_map(|e| of(&e));
    let first = types.next()?;
    types.all(|t| t == first).then_some(first)
}

/// World-unit height for a creature from the bundled bestiary, plus
/// whether it came from the `height` field (true) or the size bucket
/// (false). Matching keys on the boon-stripped canonical name (the wire
/// name may carry a boon adjective the templates never do), falling back
/// to the noun when every entry sharing it agrees — the same discipline
/// as [`family_for_noun`], so an ambiguous noun never guesses.
fn bestiary_height_units(name: &str, noun: Option<&str>) -> Option<(f32, bool)> {
    let canonical = naming::canonical_name(name);
    let noun = noun
        .filter(|n| !n.trim().is_empty())
        .map(str::to_string)
        .or_else(|| canonical.split_whitespace().last().map(str::to_string))?;
    let db = crate::core::bestiary::format::shared();
    let entries = db.by_noun(&noun);
    let of = |e: &crate::core::bestiary::CreatureEntry| -> Option<(f32, bool)> {
        if let Some(feet) = e.height {
            // 6 ft ≡ the 1.2-unit default card.
            return Some((feet as f32 * UNITS_PER_FOOT, true));
        }
        match e.size.as_deref().map(str::trim) {
            Some(s) if s.eq_ignore_ascii_case("tiny") => Some((0.55, false)),
            Some(s) if s.eq_ignore_ascii_case("small") => Some((0.85, false)),
            Some(s) if s.eq_ignore_ascii_case("medium") => Some((1.2, false)),
            Some(s) if s.eq_ignore_ascii_case("large") => Some((1.6, false)),
            Some(s) if s.eq_ignore_ascii_case("huge") => Some((2.1, false)),
            _ => None,
        }
    };
    if let Some(entry) = entries
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(&canonical))
    {
        return of(entry);
    }
    // No exact name: only trust the noun when its entries agree.
    let mut heights = entries.iter().filter_map(|e| of(e));
    let first = heights.next()?;
    heights
        .all(|(h, _)| (h - first.0).abs() < 0.05)
        .then_some(first)
}

/// Event-driven roster sync: diff the field's units against the room's
/// creatures. Arrivals place (permanently), departures free their square.
/// Cheap no-op while the roster generation is unchanged, so calling it
/// once per frame costs one comparison.
/// Resolve the creature field's params from the layered camera/solver
/// sources: built-in defaults → the "default" scene (the global camera
/// home) → the active scene's embedded camera+solver → the blanket
/// override → that scene's own override. Field-by-field via
/// `apply_camera`/`apply_solver`, so unset keys at any layer fall through
/// (room scenes save sparse — only what differs from the default scene).
///
/// Pass `default_scene: None` when the active scene IS the default, so it
/// isn't applied twice. `scene_name` keys the per-scene override lookup;
/// disabled overrides keep their values but skip.
pub fn resolve_field_params(
    default_scene: Option<&crate::config::scenes::StageScene>,
    scene: Option<&crate::config::scenes::StageScene>,
    scene_name: Option<&str>,
    overrides: &crate::config::creature_field::FieldOverrides,
) -> solver::FieldParams {
    let mut params = solver::FieldParams::default();
    if let Some(scene) = default_scene {
        params.apply_camera(&scene.camera);
        params.apply_solver(&scene.solver);
    }
    if let Some(scene) = scene {
        params.apply_camera(&scene.camera);
        params.apply_solver(&scene.solver);
    }
    if overrides.blanket.enabled {
        params.apply_camera(&overrides.blanket.camera);
        params.apply_solver(&overrides.blanket.solver);
    }
    if let Some(entry) = scene_name.and_then(|name| overrides.scenes.get(name)) {
        if entry.enabled {
            params.apply_camera(&entry.camera);
            params.apply_solver(&entry.solver);
        }
    }
    params
}

/// AUTHORED exclusion metadata for a scene's props, from each prop
/// image's sidecar: calibrated `exclude` edges + recorded `aspect` give
/// the exclusion extents in WORLD units around the prop's foot point.
/// Projection-free by design (finding 3): the solver projects these
/// through the CURRENT placement geometry — column growth included — via
/// `CreatureField::obstacle_span`, so spans can never go stale against
/// the camera or the floor. Props without calibration (or without a
/// sidecar at all) exclude nothing — the calibrator IS the data.
pub fn scene_obstacles(scene: Option<&crate::config::scenes::StageScene>) -> Vec<solver::Obstacle> {
    let Some(scene) = scene else {
        return Vec::new();
    };
    let Ok(pool_root) = crate::config::Config::global_images_dir() else {
        return Vec::new();
    };
    scene
        .props
        .iter()
        .filter_map(|prop| {
            let abs = pool_root.join(&prop.image);
            let sidecar: crate::config::pool::CreatureSidecar =
                crate::config::pool::read_sidecar(&abs)?;
            let [left, right] = sidecar.exclude?;
            let aspect = sidecar.aspect?;
            let world_h = sidecar.size.unwrap_or(1.0) * prop.scale.max(0.01);
            // The prop's drawn width in world units; exclusion edges are
            // fractions of it, measured from the feet anchor.
            let world_w = world_h * aspect.max(0.01);
            let feet_x = sidecar
                .anchors
                .get("feet")
                .map(|anchor| anchor[0])
                .unwrap_or(0.5);
            let lo = left.min(right).clamp(0.0, 1.0);
            let hi = left.max(right).clamp(0.0, 1.0);
            Some(solver::Obstacle {
                x: prop.x,
                z: prop.z,
                left_w: (feet_x - lo) * world_w,
                right_w: (hi - feet_x) * world_w,
            })
        })
        .collect()
}

pub fn sync_field(
    field: &mut solver::CreatureField,
    synced_gen: &mut u64,
    synced_cal: &mut u64,
    gs: &GameState,
    excluded_nouns: &[String],
) {
    // Calibration metadata arrived or reloaded since the last sync:
    // re-derive every placed unit's boxes through the shared geometry.
    // A unit whose boxes still fit stays exactly put; one whose enlarged
    // envelope now breaks the arrival hard bound is re-homed by
    // `recalibrate`'s conflict policy (nearest valid square; neighbours
    // never move) — the fall envelopes future arrivals reserve against
    // stop being stale and no overlap outlives the reload.
    let cal_rev = geometry::calibrations()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .revision();
    let recalibrate = *synced_cal != cal_rev;
    *synced_cal = cal_rev;
    if recalibrate {
        for c in gs
            .room_creatures
            .iter()
            .filter(|c| field_member(c, excluded_nouns))
        {
            let primary = field
                .unit_of(&c.id)
                .is_some_and(|u| u.members.first().map(String::as_str) == Some(c.id.as_str()));
            if primary {
                let (standing, prone) = card_boxes_for(c);
                field.recalibrate(&c.id, standing, prone, card_size_for(c));
            }
        }
    }
    if *synced_gen == gs.room_creatures_generation {
        return;
    }
    *synced_gen = gs.room_creatures_generation;
    let wanted: Vec<&crate::core::state::Creature> = gs
        .room_creatures
        .iter()
        .filter(|c| field_member(c, excluded_nouns))
        .collect();
    // Departures first, so a full room swap frees the floor before the new
    // room's creatures fit themselves in.
    let gone: Vec<String> = field
        .units()
        .iter()
        .flat_map(|u| u.members.iter())
        .filter(|m| !wanted.iter().any(|c| &c.id == *m))
        .cloned()
        .collect();
    for exist in gone {
        field.depart(&exist);
    }
    for c in wanted {
        // Pose changes (prone/stand/death) bump the generation via
        // crtrStatus, so already-placed units re-derive their box here;
        // resize only through the unit's primary member so a rider's pose
        // never clobbers the mount's footprint.
        let primary = field
            .unit_of(&c.id)
            .map(|u| u.members.first().map(String::as_str) == Some(c.id.as_str()));
        match primary {
            None => {
                let (standing, prone) = card_boxes_for(c);
                field.arrive(&c.id, standing, prone);
                // The creature may already be down on arrival (we walked
                // in on it); the box swaps to the current pose here.
                field.resize(&c.id, card_size_for(c));
            }
            Some(true) => field.resize(&c.id, card_size_for(c)),
            Some(false) => {}
        }
    }
}

/// Map an external creature body-part name (CreatureBar vocabulary) onto
/// the canonical doll part key used everywhere in Vellum. Differences:
/// `nerves` -> `nsys`, and foot wounds fold into the matching leg. Canonical
/// names pass through unchanged (case-insensitively); unknown parts return
/// None and are dropped, same as the doll loader does.
pub fn canonical_part(name: &str) -> Option<&'static str> {
    let folded = match name.to_ascii_lowercase().as_str() {
        "nerves" => "nsys",
        "leftfoot" => "leftLeg",
        "rightfoot" => "rightLeg",
        other => {
            return crate::config::INJURY_AREAS
                .iter()
                .find(|part| part.eq_ignore_ascii_case(other))
                .copied();
        }
    };
    Some(folded)
}

#[cfg(test)]
mod card_tests {}

#[cfg(test)]
mod wound_convention_tests {}

#[cfg(test)]
mod resolve_params_tests {
    use super::*;
    use crate::config::creature_field::{FieldOverride, FieldOverrides};
    use crate::config::scenes::StageScene;
    use crate::config::skins::{CreatureFieldCamera, CreatureFieldSolver};

    fn scene_with_camera() -> StageScene {
        StageScene {
            camera: CreatureFieldCamera {
                focal: Some(500.0),
                horizon: Some(160.0),
                ..Default::default()
            },
            solver: CreatureFieldSolver {
                zone: Some("grid".to_string()),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn no_layers_is_default() {
        let params = resolve_field_params(None, None, None, &FieldOverrides::default());
        assert_eq!(params, solver::FieldParams::default());
    }

    #[test]
    fn default_scene_layers_under_the_matched_scene() {
        // Default scene = the global camera home; room scenes save sparse
        // and inherit anything they didn't pin.
        let default_scene = StageScene {
            camera: CreatureFieldCamera {
                focal: Some(480.0),
                eye_height: Some(0.9),
                ..Default::default()
            },
            ..Default::default()
        };
        let room = StageScene {
            camera: CreatureFieldCamera {
                focal: Some(520.0),
                ..Default::default()
            },
            ..Default::default()
        };
        let params = resolve_field_params(
            Some(&default_scene),
            Some(&room),
            Some("cave"),
            &FieldOverrides::default(),
        );
        assert_eq!(params.focal, 520.0, "room scene pins focal");
        assert_eq!(
            params.cam_h, 0.9,
            "unpinned eye_height inherits from the default scene"
        );
    }

    #[test]
    fn scene_layers_over_defaults_field_by_field() {
        let scene = scene_with_camera();
        let params =
            resolve_field_params(None, Some(&scene), Some("cave"), &FieldOverrides::default());
        assert_eq!(params.focal, 500.0);
        assert_eq!(params.horizon, 160.0);
        // Unset scene keys keep defaults.
        assert_eq!(params.cam_h, solver::FieldParams::default().cam_h);
        assert!(!params.solver.zone_on, "scene solver zone=grid applied");
    }

    #[test]
    fn blanket_beats_scene_and_per_scene_beats_blanket() {
        let scene = scene_with_camera();
        let mut overrides = FieldOverrides::default();
        overrides.blanket.camera.focal = Some(600.0);
        overrides.scenes.insert(
            "cave".to_string(),
            FieldOverride {
                camera: CreatureFieldCamera {
                    focal: Some(700.0),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        let params = resolve_field_params(None, Some(&scene), Some("cave"), &overrides);
        assert_eq!(params.focal, 700.0, "per-scene wins");
        assert_eq!(
            params.horizon, 160.0,
            "unset override keys fall through to the scene"
        );
        // A different scene name only gets the blanket.
        let params = resolve_field_params(None, Some(&scene), Some("desert"), &overrides);
        assert_eq!(params.focal, 600.0, "blanket wins where no per-scene entry");
    }

    #[test]
    fn disabled_overrides_are_skipped() {
        let mut overrides = FieldOverrides::default();
        overrides.blanket.camera.focal = Some(600.0);
        overrides.blanket.enabled = false;
        let params = resolve_field_params(None, None, None, &overrides);
        assert_eq!(params.focal, solver::FieldParams::default().focal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creaturebar_specific_parts_fold_onto_doll_parts() {
        assert_eq!(canonical_part("nerves"), Some("nsys"));
        assert_eq!(canonical_part("leftFoot"), Some("leftLeg"));
        assert_eq!(canonical_part("rightFoot"), Some("rightLeg"));
    }

    #[test]
    fn canonical_parts_pass_through_any_casing() {
        assert_eq!(canonical_part("head"), Some("head"));
        assert_eq!(canonical_part("leftArm"), Some("leftArm"));
        assert_eq!(canonical_part("leftarm"), Some("leftArm"));
        assert_eq!(canonical_part("NSYS"), Some("nsys"));
    }

    #[test]
    fn unknown_parts_are_dropped() {
        assert_eq!(canonical_part("tail"), None);
        assert_eq!(canonical_part(""), None);
    }

    /// Every CreatureBar part resolves to a doll part — the adapter is
    /// total over the external vocabulary, so no wound is ever lost.
    #[test]
    fn adapter_is_total_over_creaturebar_vocabulary() {
        for part in [
            "abdomen",
            "back",
            "chest",
            "head",
            "leftArm",
            "leftEye",
            "leftFoot",
            "leftHand",
            "leftLeg",
            "neck",
            "nerves",
            "rightArm",
            "rightEye",
            "rightFoot",
            "rightHand",
            "rightLeg",
        ] {
            assert!(
                canonical_part(part).is_some(),
                "CreatureBar part {part} must map to a doll part"
            );
        }
    }

    /// Card scale resolves the bundled bestiary's height (feet, 6 ft ≡ the
    /// 1.2-unit default) with the size bucket as fallback; boon adjectives
    /// on the wire name never break the match; unknowns keep the default.
    #[test]
    fn card_size_resolves_bestiary_height_with_boon_and_fallback() {
        let creature = |name: &str, noun: &str| crate::core::state::Creature {
            name: name.to_string(),
            noun: (!noun.is_empty()).then(|| noun.to_string()),
            id: "1".into(),
            status: None,
            flags: None,
        };
        // big ugly kobold: height 4 ft -> 0.8 units.
        let kobold = card_size_for(&creature("big ugly kobold", "kobold"));
        assert!((kobold.h - 0.8).abs() < 0.01, "kobold h = {}", kobold.h);
        // A boon adjective on the wire name still matches the template.
        let boon = card_size_for(&creature("dazzling big ugly kobold", "kobold"));
        assert!((boon.h - kobold.h).abs() < 0.001);
        // Unknown creature: the default card.
        let unknown = card_size_for(&creature("test dummy", "dummy"));
        assert!((unknown.h - solver::CardSize::default().h).abs() < 0.001);
        // Clamp: nothing renders below 0.55 or above 2.6 units.
        for e in crate::core::bestiary::format::shared().by_noun("rat") {
            let c = card_size_for(&creature(&e.name, "rat"));
            assert!(c.h >= 0.55 && c.h <= 2.6);
        }
    }
}
