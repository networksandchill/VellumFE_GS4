//! Spacer widget regression tests: template lookup, TOML round-trips,
//! and layout resize behavior for spacer windows.

use super::*;
use crate::data::geometry::{Col, Height, Row, Width};

/// The Other split: every former Other-dweller with a real home lands
/// in it; container/dialog runtime types get their own categories.
#[test]
fn widget_category_classification_covers_other_split() {
    use WidgetCategory as C;
    for (wt, want) in [
        ("inventory", C::Character),
        ("spells", C::Character),
        ("injury_doll", C::Character),
        ("gs4_experience", C::Character),
        ("encum", C::Character),
        ("room", C::Navigation),
        ("compass", C::Navigation),
        ("map", C::Navigation),
        ("quickbar", C::Hotbars),
        ("hotkeybar", C::Hotbars),
        ("minivitals", C::ProgressBar),
        ("container", C::Container),
        ("dialogpanel", C::Dialog),
        ("betrayer", C::Dialog),
        ("spacer", C::Other),
        ("command_input", C::Other),
    ] {
        assert_eq!(C::from_widget_type(wt), want, "widget type '{}'", wt);
    }
    // Round-trip: every ALL entry parses back from its Debug name.
    for c in C::ALL {
        assert_eq!(C::from_name(&format!("{:?}", c)), Some(c));
    }
}

#[test]
fn test_spacer_template_exists() {
    // RED: Spacer template should exist and be retrievable
    let template = Config::get_window_template("spacer");
    assert!(template.is_some(), "Spacer template should exist");
}

#[test]
fn test_spacer_template_returns_spacer_widget() {
    // RED: Template should return Spacer widget type
    let template = Config::get_window_template("spacer");
    assert!(template.is_some());

    match template.unwrap() {
        WindowDef::Spacer { .. } => {
            // Expected
        }
        _ => {
            panic!("Expected WindowDef::Spacer variant");
        }
    }
}

#[test]
fn test_spacer_template_widget_type() {
    // RED: widget_type() should return "spacer"
    let template = Config::get_window_template("spacer").expect("Spacer template exists");
    assert_eq!(template.widget_type(), "spacer");
}

#[test]
fn test_spacer_template_defaults() {
    // GREEN: Spacer template should have sensible defaults
    let template = Config::get_window_template("spacer").expect("Spacer template exists");

    if let WindowDef::Spacer { base, .. } = template {
        // Name should be empty (will be set by caller)
        assert_eq!(base.name, "");

        // Dimensions - minimal 2x2 spacer
        assert_eq!(base.placement.rows.get(), 2);
        assert_eq!(base.placement.cols.get(), 2);

        // Spacer should NOT show borders
        assert!(!base.show_border);

        // Spacer should NOT show title
        assert!(!base.placement.show_title);

        // Should NOT be transparent (respects theme background color)
        assert!(!base.transparent_background);

        // Should be visible
        assert!(base.placement.visibility.is_shown());
    } else {
        panic!("Expected WindowDef::Spacer variant");
    }
}

#[test]
fn test_spacer_in_templates_list() {
    // RED: Spacer should be in the list of available templates
    let templates = Config::list_window_templates();
    assert!(
        templates.contains(&"spacer".to_string()),
        "Spacer should be in available templates list"
    );
}

#[test]
fn test_spacer_widget_category() {
    // RED: Spacer should be categorized as "Other"
    let category = WidgetCategory::from_widget_type("spacer");
    assert_eq!(category, WidgetCategory::Other);
}

#[test]
fn test_spacer_in_templates_by_category() {
    // RED: Spacer should appear in templates by category under "Other"
    let by_category = Config::get_templates_by_category();

    if let Some(other_templates) = by_category.get(&WidgetCategory::Other) {
        assert!(
            other_templates.contains(&"spacer".to_string()),
            "Spacer should be in Other category"
        );
    } else {
        panic!("Other category should exist");
    }
}

#[test]
fn test_spacer_data_structure() {
    // RED: SpacerWidgetData should be valid
    let template = Config::get_window_template("spacer").expect("Spacer template exists");

    if let WindowDef::Spacer { data, .. } = template {
        // Should construct without issues
        let _data = SpacerWidgetData {};
        assert_eq!(data, SpacerWidgetData {});
    } else {
        panic!("Expected WindowDef::Spacer variant");
    }
}

#[test]
fn test_spacer_toml_serialization() {
    // RED: Spacer widget should serialize to TOML
    let spacer = WindowDef::Spacer {
        base: WindowBase {
            placement: TuiPlacement {
                row: Row::new(2),
                col: Col::new(5),
                rows: Height::new(3),
                cols: Width::new(8),
                min_rows: None,
                max_rows: None,
                min_cols: None,
                max_cols: None,
                visibility: crate::config::WindowVisibility::Shown,
                show_title: false,
                title_position: "top-left".to_string(),
                ..Default::default()
            },
            name: "spacer_1".to_string(),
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
        },
        data: SpacerWidgetData {},
    };

    let layout = Layout {
        windows: vec![spacer],
        terminal_width: Some(200),
        terminal_height: Some(50),
        base_layout: None,
        theme: None,
        unknown_windows: Vec::new(),
        deleted_windows: Vec::new(),
    };

    // Should serialize without error
    let toml_str = toml::to_string_pretty(&layout).expect("Failed to serialize layout");
    assert!(!toml_str.is_empty());
    assert!(toml_str.contains("spacer_1"));
}

#[test]
fn test_spacer_toml_deserialization() {
    // RED: Spacer widget should deserialize from TOML
    let toml_str = r#"
terminal_width = 200
terminal_height = 50

[[windows]]
widget_type = "spacer"
name = "spacer_1"
row = 2
col = 5
rows = 3
cols = 8
show_border = false
show_title = false
transparent_background = false
visible = true
"#;

    let layout: Layout = toml::from_str(toml_str).expect("Failed to deserialize layout");
    assert_eq!(layout.windows.len(), 1);
    assert_eq!(layout.windows[0].widget_type(), "spacer");
    assert_eq!(layout.windows[0].name(), "spacer_1");
}

#[test]
fn test_spacer_toml_round_trip() {
    // RED: Layout with spacer should survive serialize/deserialize round-trip
    let spacer = WindowDef::Spacer {
        base: WindowBase {
            placement: TuiPlacement {
                row: Row::new(5),
                col: Col::new(10),
                rows: Height::new(4),
                cols: Width::new(6),
                min_rows: None,
                max_rows: None,
                min_cols: None,
                max_cols: None,
                visibility: crate::config::WindowVisibility::Shown,
                show_title: false,
                title_position: "top-left".to_string(),
                ..Default::default()
            },
            name: "spacer_2".to_string(),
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
        },
        data: SpacerWidgetData {},
    };

    let original_layout = Layout {
        windows: vec![spacer],
        terminal_width: Some(240),
        terminal_height: Some(60),
        base_layout: Some("default".to_string()),
        theme: Some("classic".to_string()),
        unknown_windows: Vec::new(),
        deleted_windows: Vec::new(),
    };

    // Serialize to TOML
    let toml_str = toml::to_string_pretty(&original_layout).expect("Failed to serialize");

    // Deserialize back
    let restored_layout: Layout = toml::from_str(&toml_str).expect("Failed to deserialize");

    // Verify structure
    assert_eq!(restored_layout.windows.len(), 1);
    assert_eq!(restored_layout.terminal_width, Some(240));
    assert_eq!(restored_layout.terminal_height, Some(60));
    assert_eq!(restored_layout.base_layout, Some("default".to_string()));
    assert_eq!(restored_layout.theme, Some("classic".to_string()));

    // Verify spacer properties
    assert_eq!(restored_layout.windows[0].widget_type(), "spacer");
    assert_eq!(restored_layout.windows[0].name(), "spacer_2");
    let base = restored_layout.windows[0].base();
    assert_eq!(base.placement.row.get(), 5);
    assert_eq!(base.placement.col.get(), 10);
    assert_eq!(base.placement.rows.get(), 4);
    assert_eq!(base.placement.cols.get(), 6);
    assert!(!base.show_border);
    assert!(!base.placement.show_title);
    assert!(!base.transparent_background);
    assert!(base.placement.visibility.is_shown());
}

#[test]
fn test_multiple_spacers_toml_round_trip() {
    // RED: Layout with multiple spacers should preserve all of them
    let spacer1 = WindowDef::Spacer {
        base: WindowBase {
            placement: TuiPlacement {
                row: Row::new(0),
                col: Col::new(0),
                rows: Height::new(2),
                cols: Width::new(5),
                min_rows: None,
                max_rows: None,
                min_cols: None,
                max_cols: None,
                visibility: crate::config::WindowVisibility::Shown,
                show_title: false,
                title_position: "top-left".to_string(),
                ..Default::default()
            },
            name: "spacer_1".to_string(),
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
        },
        data: SpacerWidgetData {},
    };

    let spacer2 = WindowDef::Spacer {
        base: WindowBase {
            placement: TuiPlacement {
                row: Row::new(10),
                col: Col::new(20),
                rows: Height::new(3),
                cols: Width::new(8),
                min_rows: None,
                max_rows: None,
                min_cols: None,
                max_cols: None,
                visibility: crate::config::WindowVisibility::Shown,
                show_title: false,
                title_position: "top-left".to_string(),
                ..Default::default()
            },
            name: "spacer_2".to_string(),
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
        },
        data: SpacerWidgetData {},
    };

    let original_layout = Layout {
        windows: vec![spacer1, spacer2],
        terminal_width: Some(200),
        terminal_height: Some(50),
        base_layout: None,
        theme: None,
        unknown_windows: Vec::new(),
        deleted_windows: Vec::new(),
    };

    // Serialize and deserialize
    let toml_str = toml::to_string_pretty(&original_layout).expect("Failed to serialize");
    let restored_layout: Layout = toml::from_str(&toml_str).expect("Failed to deserialize");

    // Verify both spacers are present
    assert_eq!(restored_layout.windows.len(), 2);
    assert_eq!(restored_layout.windows[0].name(), "spacer_1");
    assert_eq!(restored_layout.windows[1].name(), "spacer_2");
    assert_eq!(restored_layout.windows[0].base().placement.row.get(), 0);
    assert_eq!(restored_layout.windows[1].base().placement.row.get(), 10);
}

#[test]
fn test_hidden_spacer_toml_round_trip() {
    // RED: Hidden spacers should persist in layout files
    let visible_spacer = WindowDef::Spacer {
        base: WindowBase {
            placement: TuiPlacement {
                row: Row::new(0),
                col: Col::new(0),
                rows: Height::new(2),
                cols: Width::new(5),
                min_rows: None,
                max_rows: None,
                min_cols: None,
                max_cols: None,
                visibility: crate::config::WindowVisibility::Shown,
                show_title: false,
                title_position: "top-left".to_string(),
                ..Default::default()
            },
            name: "spacer_1".to_string(),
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
        },
        data: SpacerWidgetData {},
    };

    let hidden_spacer = WindowDef::Spacer {
        base: WindowBase {
            placement: TuiPlacement {
                row: Row::new(5),
                col: Col::new(10),
                rows: Height::new(2),
                cols: Width::new(5),
                min_rows: None,
                max_rows: None,
                min_cols: None,
                max_cols: None,
                visibility: crate::config::WindowVisibility::Hidden,
                show_title: false,
                title_position: "top-left".to_string(),
                ..Default::default()
            },
            name: "spacer_2".to_string(),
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
            content_align: None, // Hidden!
            tts_speak: false,
            text_size: None,
            font_family: None,
        },
        data: SpacerWidgetData {},
    };

    let original_layout = Layout {
        windows: vec![visible_spacer, hidden_spacer],
        terminal_width: Some(200),
        terminal_height: Some(50),
        base_layout: None,
        theme: None,
        unknown_windows: Vec::new(),
        deleted_windows: Vec::new(),
    };

    // Serialize and deserialize
    let toml_str = toml::to_string_pretty(&original_layout).expect("Failed to serialize");
    let restored_layout: Layout = toml::from_str(&toml_str).expect("Failed to deserialize");

    // Verify both spacers are present, including hidden one
    assert_eq!(restored_layout.windows.len(), 2);
    assert_eq!(restored_layout.windows[0].name(), "spacer_1");
    assert_eq!(restored_layout.windows[1].name(), "spacer_2");

    // Verify visibility state is preserved
    assert!(restored_layout.windows[0]
        .base()
        .placement
        .visibility
        .is_shown());
    assert!(!restored_layout.windows[1]
        .base()
        .placement
        .visibility
        .is_shown());
}




/// The embedded catalog must parse and cover every key CATALOG lists.
///
/// `built_in_catalog()` panics on a malformed file — deliberately, since an
/// empty catalog would silently offer the user no windows. This is the
/// tripwire that turns that panic into a failing test instead of a broken
/// build for whoever runs it next.
#[test]
fn built_in_catalog_parses_and_covers_the_catalog_table() {
    let mut missing = Vec::new();
    for (key, _game) in crate::config::presets::CATALOG {
        if Config::get_window_template(key).is_none() {
            missing.push(*key);
        }
    }
    // Keys reached by NAME rather than through CATALOG. These have bitten
    // once: generating the catalog from CATALOG alone dropped all three, and
    // the failure surfaced as 36 unrelated headless-runtime tests panicking
    // on `default_windows()` (layout.rs:112), not as anything template-shaped.
    for extra in ["command_input", "performance", "injury_doll"] {
        if Config::get_window_template(extra).is_none() {
            missing.push(extra);
        }
    }
    assert!(
        missing.is_empty(),
        "catalog keys with no definition in window_catalog.toml: {missing:?}"
    );
}
