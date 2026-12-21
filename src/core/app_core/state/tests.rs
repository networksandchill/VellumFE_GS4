//! Test module of the parent facade, split out for size —
//! `super` is still the parent module, so private access and
//! `use super::*` semantics are identical to the inline mod.

use super::*;
use crate::config::{BorderSides, Layout, SpacerWidgetData, TuiPlacement, WindowBase, WindowDef};

// Test helper to create a minimal WindowBase
fn test_window_base(name: &str) -> WindowBase {
    WindowBase {
        placement: TuiPlacement {
            row: crate::data::geometry::Row::new(0),
            col: crate::data::geometry::Col::new(0),
            rows: crate::data::geometry::Height::new(2),
            cols: crate::data::geometry::Width::new(5),
            min_rows: None,
            max_rows: None,
            min_cols: None,
            max_cols: None,
            visibility: crate::config::WindowVisibility::Shown,
            show_title: false,
            title_position: "top-left".to_string(),
            ..Default::default()
        },
        name: name.to_string(),
        show_border: false,
        border_style: "single".to_string(),
        border_sides: BorderSides::default(),
        border_color: None,
        title_color: None,
        title: None,
        background_color: None,
        text_color: None,
        transparent_background: false,
        locked: false,
        binding: None,
        content_align: None,
        tts_speak: false,
        text_size: None,
        font_family: None,
    }
}

#[test]
fn test_edit_picker_reaches_hidden_windows() {
    // A hidden spacer must appear in the edit picker's template map when
    // include_hidden is set, and stay out of the visible-only map.
    let mut base = test_window_base("spacer_1");
    base.placement.visibility = crate::config::WindowVisibility::Hidden;
    let layout = Layout {
        windows: vec![WindowDef::Spacer {
            base,
            data: SpacerWidgetData {},
        }],
        terminal_width: None,
        terminal_height: None,
        base_layout: None,
        theme: None,
        unknown_windows: Vec::new(),
        deleted_windows: Vec::new(),
    };

    let with_hidden = crate::core::local_catalog::layout_windows_by_category(&layout, false, true);
    assert!(with_hidden
        .get(&crate::config::WidgetCategory::Other)
        .is_some_and(|names| names.iter().any(|n| n == "spacer_1")));

    let visible_only = crate::core::local_catalog::visible_by_category(&layout, false);
    assert!(!visible_only
        .get(&crate::config::WidgetCategory::Other)
        .is_some_and(|names| names.iter().any(|n| n == "spacer_1")));
}

#[test]
fn test_format_category_label_standard() {
    assert_eq!(AppCore::format_category_label("cat_tools"), "Tools");
}

#[test]
fn test_format_category_label_single_char() {
    assert_eq!(AppCore::format_category_label("x"), "X");
}

#[test]
fn test_format_category_label_empty() {
    assert_eq!(AppCore::format_category_label(""), "Other");
}

// ========== calculate_window_positions characterization ==========
// This is the load/init positioning pass: it copies each window's EXACT
// col/row (no scaling — deliberately, so windows may sit offscreen) and
// clamps width/height to any min/max constraints. Pin that contract before
// a geometry newtype touches it.
