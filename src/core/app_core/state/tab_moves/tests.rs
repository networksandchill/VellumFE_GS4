//! Phase 1 tests for the tab moves (spec `.beads/artifacts/tab-tear-out/
//! spec.md`, "Tests — Phase 1"). Headless: an `AppCore` with a layout,
//! `init_windows`, and assertions on defs, live buffers, routing and undo.

use super::*;

// ---- fixtures --------------------------------------------------------------

fn bare_tabbed_data(ids: &[TabId], next_tab_id: TabId) -> TabbedTextWidgetData {
    TabbedTextWidgetData {
        tabs: ids
            .iter()
            .map(|&id| TabbedTextTab {
                id,
                name: format!("t{id}"),
                ..Default::default()
            })
            .collect(),
        next_tab_id,
        buffer_size: 100,
        tab_bar_position: "top".into(),
        tab_separator: false,
        tab_bar_outside: false,
        tab_active_color: None,
        tab_inactive_color: None,
        tab_unread_color: None,
        tab_unread_prefix: None,
    }
}

fn ids_of(data: &TabbedTextWidgetData) -> Vec<TabId> {
    data.tabs.iter().map(|t| t.id).collect()
}

// ---- identity --------------------------------------------------------------

#[test]
fn legacy_tabs_get_sequential_ids_and_a_counter_above_them() {
    let mut data = bare_tabbed_data(&[0, 0, 0], 0);
    assert!(data.normalize_tab_ids());
    assert_eq!(ids_of(&data), vec![1, 2, 3]);
    assert_eq!(data.next_tab_id, 4);
    assert!(!data.normalize_tab_ids(), "idempotent");
}

#[test]
fn mixed_ids_are_reserved_before_repair() {
    let mut data = bare_tabbed_data(&[5, 0, 5, 7], 0);
    data.normalize_tab_ids();
    assert_eq!(ids_of(&data), vec![5, 8, 9, 7]);
    assert_eq!(data.next_tab_id, 10);
}

#[test]
fn a_stale_counter_is_raised_before_anything_allocates() {
    let mut data = bare_tabbed_data(&[5, 7], 2);
    data.normalize_tab_ids();
    assert_eq!(data.next_tab_id, 8);
    assert_eq!(data.alloc_tab_id(), 8);
}

// ---- tear-out --------------------------------------------------------------

// ---- join ------------------------------------------------------------------

// ---- wrap / reorder --------------------------------------------------------

// ---- undo ------------------------------------------------------------------

// ---- move_tab (tab-to-tab) ---------------------------------------------------
