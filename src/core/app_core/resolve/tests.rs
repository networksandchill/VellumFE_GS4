use super::*;

/// Geometry of a real 154x49 profile (names and cells only): a fixed-ish
/// left panel, hands laid over the room window, a roundtime bar drawn on the
/// command line's text row, and a row of vitals bars under it.
/// `(name, widget_type, row, col, rows, cols, extra toml)`
const PROFILE: &[(&str, &str, u16, u16, u16, u16, &str)] = &[
    (
        "compass",
        "compass",
        0,
        15,
        5,
        10,
        "min_rows=5\nmax_rows=5\nmin_cols=10\nmax_cols=10",
    ),
    (
        "injuries",
        "injury_doll",
        0,
        1,
        6,
        8,
        "min_rows=6\nmax_rows=6\nmin_cols=8\nmax_cols=8",
    ),
    (
        "casttime",
        "countdown",
        44,
        11,
        1,
        6,
        "min_rows=1\nmax_rows=1\nmin_cols=6\nmax_cols=6",
    ),
    (
        "roundtime",
        "countdown",
        46,
        25,
        1,
        126,
        "min_rows=1\nmax_rows=1\nmin_cols=7\nmax_cols=126",
    ),
    ("left", "hand", 0, 95, 3, 30, "min_rows=3\nmax_rows=3"),
    ("right", "hand", 0, 124, 1, 29, "min_rows=1\nmax_rows=1"),
    (
        "health",
        "progress",
        48,
        26,
        1,
        31,
        "min_rows=1\nmax_rows=1",
    ),
    (
        "stamina",
        "progress",
        48,
        58,
        1,
        31,
        "min_rows=1\nmax_rows=1",
    ),
    ("mana", "progress", 48, 90, 1, 31, "min_rows=1\nmax_rows=1"),
    (
        "spirit",
        "progress",
        48,
        122,
        1,
        31,
        "min_rows=1\nmax_rows=1",
    ),
    (
        "encumlevel",
        "progress",
        9,
        1,
        1,
        22,
        "min_rows=1\nmax_rows=1\nmin_cols=19\nmax_cols=22",
    ),
    (
        "pbarStance",
        "progress",
        7,
        1,
        1,
        22,
        "min_rows=1\nmax_rows=1\nmin_cols=19\nmax_cols=22",
    ),
    (
        "mindState",
        "progress",
        8,
        1,
        1,
        22,
        "min_rows=1\nmax_rows=1\nmin_cols=19\nmax_cols=22",
    ),
    (
        "status_dashboard",
        "text",
        0,
        12,
        6,
        1,
        "min_rows=1\nmin_cols=1",
    ),
    (
        "targets",
        "text",
        10,
        0,
        10,
        25,
        "min_rows=3\nmin_cols=19\nmax_cols=30",
    ),
    (
        "buffs",
        "text",
        20,
        0,
        11,
        25,
        "min_rows=2\nmin_cols=19\nmax_cols=30",
    ),
    (
        "cooldowns",
        "text",
        31,
        0,
        10,
        25,
        "min_rows=3\nmin_cols=19\nmax_cols=30",
    ),
    (
        "debuffs",
        "text",
        41,
        0,
        4,
        25,
        "min_rows=3\nmin_cols=19\nmax_cols=30",
    ),
    (
        "active_spells",
        "text",
        45,
        0,
        4,
        25,
        "min_rows=3\nmin_cols=19\nmax_cols=30",
    ),
    ("room", "text", 1, 25, 7, 129, "min_rows=5"),
    ("main", "text", 8, 25, 37, 129, ""),
    (
        "command_input",
        "command_input",
        45,
        25,
        3,
        129,
        "min_rows=1\nmax_rows=3\nmin_cols=20",
    ),
];

fn layout_from(rows: &[(&str, &str, u16, u16, u16, u16, &str)], w: u16, h: u16) -> Layout {
    let mut toml = format!("terminal_width = {w}\nterminal_height = {h}\n");
    for (name, wtype, row, col, rows_, cols, extra) in rows {
        toml.push_str(&format!(
            "\n[[windows]]\nwidget_type = \"{wtype}\"\nname = \"{name}\"\nrow = {row}\ncol = {col}\nrows = {rows_}\ncols = {cols}\n{extra}\n"
        ));
    }
    let layout = Layout::parse_tolerant(&toml, "test").expect("fixture parses");
    assert_eq!(
        layout.windows.len(),
        rows.len(),
        "every fixture window parsed"
    );
    layout
}

fn profile() -> Layout {
    layout_from(PROFILE, 154, 49)
}

// --- AppCore glue ---------------------------------------------------------

// --- thresholds (resize_update.md items 3 and 4) ---------------------------

const LIMITS: Thresholds = Thresholds {
    story_only_rows: 30,
    narrow_cols: 75,
};

#[test]
fn story_only_below_the_row_threshold() {
    let store = profile();
    assert_eq!(
        resolve_layout_with(&store, (154, 30), LIMITS).mode,
        DisplayMode::Normal
    );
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
    assert_eq!(
        resolve_layout_with(&store, (75, 49), LIMITS).mode,
        DisplayMode::Normal
    );
    let r = resolve_layout_with(&store, (74, 49), LIMITS);
    assert_eq!(r.mode, DisplayMode::Narrow);
    let now: HashMap<String, Rect> = r.rects.iter().cloned().collect();
    let mut kept: Vec<&str> = now.keys().map(String::as_str).collect();
    kept.sort_unstable();
    assert_eq!(
        kept,
        [
            "command_input",
            "health",
            "left",
            "main",
            "mana",
            "right",
            "room",
            "roundtime",
            "spirit",
            "stamina"
        ]
    );
    for hidden in [
        "targets",
        "buffs",
        "compass",
        "injuries",
        "casttime",
        "status_dashboard",
    ] {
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
    assert_eq!(
        resolve_layout_with(&store, (60, 20), LIMITS).mode,
        DisplayMode::Essentials
    );
}

// --- edit detection (item 5) ------------------------------------------------
