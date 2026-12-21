use super::*;
use crate::core::AppCore;

/// Geometry of a real 154x49 profile (names and cells only): a fixed-ish
/// left panel, hands laid over the room window, a roundtime bar drawn on the
/// command line's text row, and a row of vitals bars under it.
/// `(name, widget_type, row, col, rows, cols, extra toml)`
const PROFILE: &[(&str, &str, u16, u16, u16, u16, &str)] = &[
    ("compass", "compass", 0, 15, 5, 10, "min_rows=5\nmax_rows=5\nmin_cols=10\nmax_cols=10"),
    ("injuries", "injury_doll", 0, 1, 6, 8, "min_rows=6\nmax_rows=6\nmin_cols=8\nmax_cols=8"),
    ("casttime", "countdown", 44, 11, 1, 6, "min_rows=1\nmax_rows=1\nmin_cols=6\nmax_cols=6"),
    ("roundtime", "countdown", 46, 25, 1, 126, "min_rows=1\nmax_rows=1\nmin_cols=7\nmax_cols=126"),
    ("left", "hand", 0, 95, 3, 30, "min_rows=3\nmax_rows=3"),
    ("right", "hand", 0, 124, 1, 29, "min_rows=1\nmax_rows=1"),
    ("health", "progress", 48, 26, 1, 31, "min_rows=1\nmax_rows=1"),
    ("stamina", "progress", 48, 58, 1, 31, "min_rows=1\nmax_rows=1"),
    ("mana", "progress", 48, 90, 1, 31, "min_rows=1\nmax_rows=1"),
    ("spirit", "progress", 48, 122, 1, 31, "min_rows=1\nmax_rows=1"),
    ("encumlevel", "progress", 9, 1, 1, 22, "min_rows=1\nmax_rows=1\nmin_cols=19\nmax_cols=22"),
    ("pbarStance", "progress", 7, 1, 1, 22, "min_rows=1\nmax_rows=1\nmin_cols=19\nmax_cols=22"),
    ("mindState", "progress", 8, 1, 1, 22, "min_rows=1\nmax_rows=1\nmin_cols=19\nmax_cols=22"),
    ("status_dashboard", "text", 0, 12, 6, 1, "min_rows=1\nmin_cols=1"),
    ("targets", "text", 10, 0, 10, 25, "min_rows=3\nmin_cols=19\nmax_cols=30"),
    ("buffs", "text", 20, 0, 11, 25, "min_rows=2\nmin_cols=19\nmax_cols=30"),
    ("cooldowns", "text", 31, 0, 10, 25, "min_rows=3\nmin_cols=19\nmax_cols=30"),
    ("debuffs", "text", 41, 0, 4, 25, "min_rows=3\nmin_cols=19\nmax_cols=30"),
    ("active_spells", "text", 45, 0, 4, 25, "min_rows=3\nmin_cols=19\nmax_cols=30"),
    ("room", "text", 1, 25, 7, 129, "min_rows=5"),
    ("main", "text", 8, 25, 37, 129, ""),
    ("command_input", "command_input", 45, 25, 3, 129, "min_rows=1\nmax_rows=3\nmin_cols=20"),
];

fn layout_from(rows: &[(&str, &str, u16, u16, u16, u16, &str)], w: u16, h: u16) -> Layout {
    let mut toml = format!("terminal_width = {w}\nterminal_height = {h}\n");
    for (name, wtype, row, col, rows_, cols, extra) in rows {
        toml.push_str(&format!(
            "\n[[windows]]\nwidget_type = \"{wtype}\"\nname = \"{name}\"\nrow = {row}\ncol = {col}\nrows = {rows_}\ncols = {cols}\n{extra}\n"
        ));
    }
    let layout = Layout::parse_tolerant(&toml, "test").expect("fixture parses");
    assert_eq!(layout.windows.len(), rows.len(), "every fixture window parsed");
    layout
}

fn profile() -> Layout {
    layout_from(PROFILE, 154, 49)
}

fn rects(store: &Layout, w: u16, h: u16) -> HashMap<String, Rect> {
    resolve_layout(store, (w, h)).rects.into_iter().collect()
}

fn stored(store: &Layout) -> HashMap<String, Rect> {
    store
        .windows
        .iter()
        .map(|d| {
            let p = &d.base().placement;
            (
                d.name().to_string(),
                (p.col.get(), p.row.get(), p.cols.get(), p.rows.get()),
            )
        })
        .collect()
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

const SIZES: &[(u16, u16)] = &[
    (154, 49),
    (200, 60),
    (240, 70),
    (120, 40),
    (100, 30),
    (154, 30),
    (90, 49),
    (300, 90),
];

#[test]
fn design_size_is_the_identity() {
    let store = profile();
    assert_eq!(rects(&store, 154, 49), stored(&store));
    assert_eq!(resolve_layout(&store, (154, 49)).mode, DisplayMode::Normal);
}

#[test]
fn every_window_stays_on_screen_at_every_size() {
    let store = profile();
    for &(w, h) in SIZES {
        let resolved = resolve_layout(&store, (w, h));
        for (name, (x, y, cw, ch)) in &resolved.rects {
            assert!(
                x + cw <= w && y + ch <= h && *cw >= 1 && *ch >= 1,
                "{name} off screen at {w}x{h}: {x},{y} {cw}x{ch}"
            );
        }
    }
}

#[test]
fn no_overlap_is_created_and_none_is_lost() {
    let store = profile();
    let base = stored(&store);
    let names: Vec<&String> = base.keys().collect();
    for &(w, h) in SIZES {
        let resolved = resolve_layout(&store, (w, h));
        if resolved.mode != DisplayMode::Normal {
            continue;
        }
        let now: HashMap<String, Rect> = resolved.rects.into_iter().collect();
        for a in &names {
            for b in &names {
                if a < b {
                    let (was, is) = (overlaps(base[*a], base[*b]), overlaps(now[*a], now[*b]));
                    // Never created. When shrinking, a sliver of overlap may
                    // collapse to zero (the windows then merely touch).
                    let shrinking = w < 154 || h < 49;
                    assert!(
                        was == is || (was && !is && shrinking),
                        "overlap between {a} and {b} changed at {w}x{h}: {:?} {:?}",
                        now[*a],
                        now[*b]
                    );
                }
            }
        }
    }
}

#[test]
fn command_line_height_never_changes() {
    let store = profile();
    for w in (30..=300).step_by(9) {
        for h in (8..=100).step_by(3) {
            let now = rects(&store, w, h);
            let cmd = now["command_input"];
            assert_eq!(cmd.3, 3, "command line height at {w}x{h}");
            assert_eq!(cmd.1 + cmd.3, h.min(cmd.1 + cmd.3), "command line on screen at {w}x{h}");
            assert!(cmd.1 + cmd.3 <= h, "command line bottom at {w}x{h}");
        }
    }
}

#[test]
fn roundtime_rides_the_command_line() {
    let store = profile();
    for w in (30..=300).step_by(9) {
        for h in (8..=100).step_by(3) {
            let now = rects(&store, w, h);
            let (cmd, rt) = (now["command_input"], now["roundtime"]);
            assert_eq!(rt.0, cmd.0, "same left edge at {w}x{h}");
            assert_eq!(rt.1, cmd.1 + 1, "on the text row at {w}x{h}");
            assert_eq!(rt.3, 1, "one row at {w}x{h}");
            assert_eq!(rt.2, cmd.2 - 3, "3 cols narrower at {w}x{h}");
        }
    }
}

#[test]
fn fixed_windows_keep_their_size() {
    let store = profile();
    let base = stored(&store);
    for &(w, h) in SIZES {
        let resolved = resolve_layout(&store, (w, h));
        if resolved.mode != DisplayMode::Normal {
            continue;
        }
        let now: HashMap<String, Rect> = resolved.rects.into_iter().collect();
        for name in ["compass", "injuries", "casttime"] {
            assert_eq!((now[name].2, now[name].3), (base[name].2, base[name].3), "{name} at {w}x{h}");
        }
        for name in ["health", "mana", "stamina", "spirit", "left", "right", "pbarStance"] {
            assert_eq!(now[name].3, base[name].3, "{name} height at {w}x{h}");
        }
    }
}

#[test]
fn main_takes_the_extra_room() {
    let store = profile();
    let now = rects(&store, 200, 60);
    let main = now["main"];
    assert!(main.2 >= 129 + 40, "main widened: {main:?}");
    assert!(main.3 >= 37 + 9, "main got taller: {main:?}");
    // The bottom rows stay glued to the bottom edge.
    assert_eq!(now["health"].1, 59);
    assert_eq!(now["command_input"].1, 56);
    // The right-hand column still ends at the terminal edge.
    assert_eq!(main.0 + main.2, 200);
}

#[test]
fn shrink_then_grow_returns_the_original() {
    // Resolve is a pure function of (store, size): nothing carries over.
    let store = profile();
    let _ = rects(&store, 80, 20);
    let _ = rects(&store, 300, 90);
    assert_eq!(rects(&store, 154, 49), stored(&store));
    assert_eq!(rects(&store, 120, 40), rects(&store, 120, 40));
}

#[test]
fn too_small_shows_only_story_and_command_line() {
    let store = profile();
    let resolved = resolve_layout(&store, (60, 15));
    assert_eq!(resolved.mode, DisplayMode::Essentials);
    let now: HashMap<String, Rect> = resolved.rects.iter().cloned().collect();
    assert_eq!(now.len(), 3, "main, command line, roundtime: {now:?}");
    assert_eq!(now["command_input"], (0, 12, 60, 3));
    assert_eq!(now["main"], (0, 0, 60, 12));
    assert_eq!(now["roundtime"], (0, 13, 57, 1));
    assert_eq!(resolved.hidden.len(), PROFILE.len() - 3);
    assert!(resolved.hidden.iter().any(|n| n == "health"));
}

#[test]
fn simple_stack_grows_proportionally() {
    let store = layout_from(
        &[
            ("top", "text", 0, 0, 10, 80, ""),
            ("bottom", "text", 10, 0, 14, 80, ""),
        ],
        80,
        24,
    );
    let now = rects(&store, 80, 48);
    assert_eq!(now["top"], (0, 0, 80, 20));
    assert_eq!(now["bottom"], (0, 20, 80, 28));
    let now = rects(&store, 100, 24);
    assert_eq!(now["top"].2, 100);
}

#[test]
fn side_by_side_windows_share_width_and_keep_gaps() {
    let store = layout_from(
        &[
            ("a", "text", 0, 0, 24, 30, ""),
            // one-column gutter between them
            ("b", "text", 0, 31, 24, 49, ""),
        ],
        80,
        24,
    );
    let now = rects(&store, 160, 24);
    assert_eq!(now["a"].0, 0);
    assert_eq!(now["b"].0 + now["b"].2, 160, "right edge follows the terminal");
    assert!(now["b"].0 >= now["a"].0 + now["a"].2, "gutter did not invert");
    assert!(now["a"].2 >= 58 && now["b"].2 >= 96, "{now:?}");
}

#[test]
fn main_over_fixed_command_line_shrinks_cleanly() {
    let store = layout_from(
        &[
            ("main", "text", 0, 0, 37, 120, ""),
            ("command_input", "command_input", 37, 0, 3, 120, ""),
        ],
        120,
        40,
    );
    for h in [39u16, 30, 20, 14, 13] {
        let now = rects(&store, 120, h);
        assert_eq!(now["command_input"], (0, h - 3, 120, 3), "h={h}");
        assert_eq!(now["main"], (0, 0, 120, h - 3), "h={h}");
    }
}

#[test]
fn min_sizes_are_floors_not_stored_values() {
    let store = layout_from(
        &[
            ("small", "text", 0, 0, 4, 80, "min_rows=3"),
            ("big", "text", 4, 0, 45, 80, ""),
        ],
        80,
        49,
    );
    let now = rects(&store, 80, 18);
    assert_eq!(now["small"].3, 3, "clamped to its floor");
    assert_eq!(now["big"], (0, 3, 80, 15));
    assert_eq!(rects(&store, 80, 49), stored(&store), "and back, exactly");
}

#[test]
fn explicit_scale_and_pin_and_attach() {
    let store = layout_from(
        &[
            ("side", "text", 0, 0, 24, 20, "scale_cols = \"fixed\""),
            ("main", "text", 0, 20, 24, 60, ""),
            ("badge", "text", 20, 70, 3, 8, "pin = \"bottom-right\""),
            ("tag", "text", 2, 22, 1, 10, "attach_to = \"main\"\nscale_cols = \"fixed\"\nscale_rows = \"fixed\""),
        ],
        80,
        24,
    );
    let now = rects(&store, 120, 40);
    assert_eq!(now["side"], (0, 0, 20, 40), "fixed width, full height");
    assert_eq!(now["main"], (20, 0, 100, 40));
    assert_eq!(now["badge"], (110, 36, 8, 3), "same distance to the bottom-right corner");
    assert_eq!(now["tag"], (22, 2, 10, 1), "same offset inside its host");
    assert_eq!(rects(&store, 80, 24), stored(&store));
}

// --- AppCore glue ---------------------------------------------------------

fn core_with(store: Layout) -> AppCore {
    let mut core = AppCore::new_for_test();
    for def in &store.windows {
        let mut state = crate::data::WindowState::new_text(def.name().to_string(), 100);
        state.visible = true;
        core.ui_state.set_window(def.name().to_string(), state);
    }
    core.layout = store;
    core
}

fn shown(core: &AppCore, name: &str) -> Rect {
    rect_of(&core.ui_state.windows[name].position)
}

#[test]
fn resolving_never_writes_the_store() {
    let mut core = core_with(profile());
    let before = stored(&core.layout);
    for &(w, h) in SIZES {
        core.resolve_display(w, h);
    }
    core.resolve_display(60, 15);
    assert_eq!(stored(&core.layout), before);
    assert_eq!((core.layout.terminal_width, core.layout.terminal_height), (Some(154), Some(49)));
}

#[test]
fn essentials_hides_and_restores_windows() {
    let mut core = core_with(profile());
    core.resolve_display(60, 15);
    assert!(core.display_is_reduced());
    assert!(!core.ui_state.windows["health"].visible);
    assert!(core.ui_state.windows["main"].visible);
    assert_eq!(shown(&core, "main"), (0, 0, 60, 12));
    assert!(!core.rebase_store_to_display(), "edits are not saved in essentials mode");

    core.resolve_display(154, 49);
    assert!(!core.display_is_reduced());
    assert!(core.ui_state.windows["health"].visible);
    assert_eq!(shown(&core, "main"), (25, 8, 129, 37));
}

#[test]
fn stray_position_writes_are_corrected_on_the_next_frame() {
    let mut core = core_with(profile());
    core.resolve_display(200, 60);
    let want = shown(&core, "main");
    // e.g. a reload copies raw store cells into ui_state
    core.ui_state.windows.get_mut("main").unwrap().position = position_of((25, 8, 129, 37));
    core.resolve_display(200, 60);
    assert_eq!(shown(&core, "main"), want);
}

#[test]
fn rebase_saves_what_is_on_screen() {
    let mut core = core_with(profile());
    core.resolve_display(200, 60);
    let on_screen: HashMap<String, Rect> = core
        .layout
        .windows
        .iter()
        .map(|d| (d.name().to_string(), shown(&core, d.name())))
        .collect();
    assert!(core.rebase_store_to_display());
    assert_eq!(stored(&core.layout), on_screen);
    assert_eq!((core.layout.terminal_width, core.layout.terminal_height), (Some(200), Some(60)));
    // and the new store resolves to exactly the same screen
    core.resolve_display(200, 60);
    for (name, rect) in &on_screen {
        assert_eq!(shown(&core, name), *rect, "{name}");
    }
}

#[test]
fn rebase_is_a_no_op_at_the_design_size() {
    let mut core = core_with(profile());
    core.resolve_display(154, 49);
    let before = stored(&core.layout);
    assert!(core.rebase_store_to_display());
    assert_eq!(stored(&core.layout), before);
}

// --- thresholds (resize_update.md items 3 and 4) ---------------------------

const LIMITS: Thresholds = Thresholds {
    story_only_rows: 30,
    narrow_cols: 75,
};

#[test]
fn story_only_below_the_row_threshold() {
    let store = profile();
    assert_eq!(resolve_layout_with(&store, (154, 30), LIMITS).mode, DisplayMode::Normal);
    let r = resolve_layout_with(&store, (154, 29), LIMITS);
    assert_eq!(r.mode, DisplayMode::Essentials);
    let now: HashMap<String, Rect> = r.rects.into_iter().collect();
    assert_eq!(now.len(), 3);
    assert_eq!(now["main"], (0, 0, 154, 26));
    assert_eq!(now["command_input"], (0, 26, 154, 3));
}

#[test]
fn narrow_below_the_column_threshold_keeps_the_play_windows() {
    let store = profile();
    assert_eq!(resolve_layout_with(&store, (75, 49), LIMITS).mode, DisplayMode::Normal);
    let r = resolve_layout_with(&store, (74, 49), LIMITS);
    assert_eq!(r.mode, DisplayMode::Narrow);
    let now: HashMap<String, Rect> = r.rects.iter().cloned().collect();
    let mut kept: Vec<&str> = now.keys().map(String::as_str).collect();
    kept.sort_unstable();
    assert_eq!(
        kept,
        [
            "command_input", "health", "left", "main", "mana", "right", "room", "roundtime",
            "spirit", "stamina"
        ]
    );
    for hidden in ["targets", "buffs", "compass", "injuries", "casttime", "status_dashboard"] {
        assert!(r.hidden.iter().any(|n| n == hidden), "{hidden} hidden");
    }
    // The kept windows spread over the whole width: no empty left panel.
    assert_eq!(now["main"].0, 0);
    assert_eq!(now["main"].0 + now["main"].2, 74);
    assert_eq!(now["command_input"], (0, 45, 74, 3));
    assert_eq!(now["room"].0, 0);
    assert_eq!(now["roundtime"], (0, 46, 71, 1));
    assert_eq!(now["health"].1, 48);
    assert_eq!(now["spirit"].0 + now["spirit"].2, 74);
    for (name, (x, y, w, h)) in &now {
        assert!(x + w <= 74 && y + h <= 49, "{name} on screen");
    }
}

#[test]
fn short_and_narrow_is_story_only() {
    let store = profile();
    assert_eq!(resolve_layout_with(&store, (60, 20), LIMITS).mode, DisplayMode::Essentials);
}

#[test]
fn thresholds_come_from_config_and_zero_disables_them() {
    let mut core = core_with(profile());
    assert_eq!(core.config.ui.resize_story_only_rows, 30);
    assert_eq!(core.config.ui.resize_narrow_cols, 75);
    core.resolve_display(70, 49);
    assert_eq!(core.display_mode(), DisplayMode::Narrow);
    assert!(!core.ui_state.windows["targets"].visible);
    assert!(core.ui_state.windows["health"].visible);
    assert!(!core.rebase_store_to_display(), "narrow mode is not saved either");

    core.config.ui.resize_narrow_cols = 60;
    core.resolve_display(70, 49);
    assert_eq!(core.display_mode(), DisplayMode::Normal);
    assert!(core.ui_state.windows["targets"].visible);

    core.config.ui.resize_story_only_rows = 0;
    core.resolve_display(154, 26);
    assert_eq!(core.display_mode(), DisplayMode::Normal);
}

// --- edit detection (item 5) ------------------------------------------------

#[test]
fn editor_shows_screen_geometry_and_an_untouched_def_changes_nothing() {
    let mut core = core_with(profile());
    core.resolve_display(200, 60);
    let before = stored(&core.layout);

    let mut def = core.def_for_editing("main").unwrap();
    let p = &def.base().placement;
    assert_eq!(
        (p.col.get(), p.row.get(), p.cols.get(), p.rows.get()),
        shown(&core, "main"),
        "the editor is handed what is on screen"
    );
    // Saved without touching geometry (e.g. a colour change, or cancelled).
    core.prepare_edited_def(&mut def, false);
    let p = &def.base().placement;
    assert_eq!((p.col.get(), p.row.get(), p.cols.get(), p.rows.get()), before["main"]);
    assert_eq!(stored(&core.layout), before, "no rebase");
    assert_eq!(core.layout.terminal_width, Some(154));
}

#[test]
fn editor_geometry_change_rebases_then_applies() {
    let mut core = core_with(profile());
    core.resolve_display(200, 60);
    let mut def = core.def_for_editing("room").unwrap();
    def.base_mut().placement.rows = Height::new(9);
    core.prepare_edited_def(&mut def, false);
    assert_eq!(
        (core.layout.terminal_width, core.layout.terminal_height),
        (Some(200), Some(60)),
        "a real change is saved at the size it was made"
    );
    assert_eq!(def.base().placement.rows.get(), 9);
}

#[test]
fn print_profile_at_sizes() {
    // Not an assertion: `cargo test print_profile -- --nocapture` to eyeball.
    let store = profile();
    for &(w, h) in &[(200u16, 60u16), (120, 40), (100, 30)] {
        let r = resolve_layout(&store, (w, h));
        println!("--- {w}x{h} {:?}", r.mode);
        for (name, (x, y, cw, ch)) in &r.rects {
            println!("{name:<18} r{y:<3} c{x:<4} h{ch:<3} w{cw}");
        }
    }
}
