use crate::config::{Config, Layout};
use crate::data::WindowPosition;

use super::AppCore;

/// Minimum usable size `(cols, rows)` per widget type.
pub(super) fn widget_min_size_for(widget_type: &str) -> (u16, u16) {
    match widget_type {
        "indicator" => (2, 1),
        "progress" | "countdown" | "hands" | "hand" => (10, 1),
        "compass" => (13, 5),
        "map" => (10, 5),
        "injury_doll" => (20, 10),
        "dashboard" => (15, 3),
        // A card is ~140pt wide and stacks several bars; below this the
        // cards clip rather than wrap.
        "multiaccount" => (24, 6),
        "command_input" => (20, 1),
        "quickbar" => (20, 1),
        "hotkeybar" => (20, 1),
        "dialogpanel" => (14, 4),
        // The perspective floor needs real area before cards read.
        "creaturefield" => (30, 8),
        // Spacers are pure layout padding (1x1 minimum, per docs). Without
        // this arm they fell to the (5, 3) text default, so distribute_1d
        // clamped a thin 2x2 alignment spacer up to 5x3 on ANY resize and
        // displaced the layout after it.
        "spacer" => (1, 1),
        _ => (5, 3), // text, room, tabbed, etc.
    }
}

impl AppCore {
    /// Apply a layout-provided theme, returning the applied theme (if changed)
    pub(super) fn apply_layout_theme(
        &mut self,
        theme_name: Option<&str>,
    ) -> Option<(String, crate::theme::AppTheme)> {
        let theme_id = theme_name?;
        if theme_id == self.config.active_theme {
            return None;
        }

        // all_with_custom takes a config base dir, not a character name (see
        // colors.rs get_theme) — None resolves to ~/.vellum-fe/themes/.
        let theme_presets = crate::theme::ThemePresets::all_with_custom(None);

        if let Some(theme) = theme_presets.get(theme_id) {
            self.config.active_theme = theme_id.to_string();
            if let Err(e) = self.config.save(self.config.character.as_deref()) {
                tracing::warn!("Failed to save config after applying layout theme: {}", e);
            }
            Some((theme_id.to_string(), theme.clone()))
        } else {
            tracing::warn!(
                "Layout requested unknown theme '{}', keeping current theme '{}'",
                theme_id,
                self.config.active_theme
            );
            None
        }
    }

    /// Load a saved layout and update window positions/configs
    ///
    /// Loads layout at exact positions specified in file.
    /// Use .resize command for delta-based proportional scaling after loading.
    pub fn load_layout(
        &mut self,
        name: &str,
        terminal_width: u16,
        terminal_height: u16,
    ) -> Option<(String, crate::theme::AppTheme)> {
        tracing::info!("========== LOAD LAYOUT: '{}' START ==========", name);
        tracing::info!(
            "Current terminal size: {}x{}",
            terminal_width,
            terminal_height
        );
        tracing::info!("Current layout has {} windows", self.layout.windows.len());
        tracing::info!(
            "Current UI state has {} windows",
            self.ui_state.windows.len()
        );

        let layout_path = match Config::layout_path(name) {
            Ok(path) => path,
            Err(e) => {
                tracing::error!("Failed to get layout path for '{}': {}", name, e);
                self.add_system_message(&format!("Failed to get layout path: {}", e));
                return None;
            }
        };

        tracing::info!("Loading layout from: {}", layout_path.display());

        match Layout::load_from_file(&layout_path) {
            Ok(new_layout) => {
                let theme_update = self.apply_layout_theme(new_layout.theme.as_deref());
                tracing::info!("Layout file loaded successfully");
                tracing::info!("Loaded layout has {} windows", new_layout.windows.len());
                tracing::info!(
                    "Loaded layout terminal size: {}x{}",
                    new_layout.terminal_width.unwrap_or(0),
                    new_layout.terminal_height.unwrap_or(0)
                );

                // Log all windows in the loaded layout
                for (idx, window_def) in new_layout.windows.iter().enumerate() {
                    let base = window_def.base();
                    tracing::info!(
                        "  [{}] Window '{}' ({}): pos=({},{}) size={}x{}",
                        idx,
                        window_def.name(),
                        window_def.widget_type(),
                        base.placement.col.get(),
                        base.placement.row.get(),
                        base.placement.cols.get(),
                        base.placement.rows.get()
                    );
                }

                // Store new layout
                let old_layout = std::mem::replace(&mut self.layout, new_layout);
                self.invalidate_display();

                tracing::info!("Calling sync_layout_to_ui_state to apply changes...");

                // Update positions for existing windows, create new ones, remove old ones
                self.sync_layout_to_ui_state(terminal_width, terminal_height, &old_layout);

                tracing::info!(
                    "After sync: UI state now has {} windows",
                    self.ui_state.windows.len()
                );
                tracing::info!("========== LOAD LAYOUT: '{}' SUCCESS ==========", name);

                self.add_system_message(&format!("Layout '{}' loaded", name));

                // Clear modified flag and update base layout name
                self.layout_modified_since_save = false;
                self.base_layout_name = Some(name.to_string());
                // Persist the loaded layout to the auto-save slot right away,
                // so it comes back on next launch even if this session ends
                // without a clean quit.
                self.autosave_layout();
                self.needs_render = true;
                return theme_update;
            }
            Err(e) => {
                tracing::error!("Failed to load layout file '{}': {}", name, e);
                tracing::info!("========== LOAD LAYOUT: '{}' FAILED ==========", name);
                self.add_system_message(&format!("Failed to load layout: {}", e));
            }
        }

        None
    }

    /// `.resize`: re-fit every window to the current terminal size.
    ///
    /// Fitting is automatic (see `resolve.rs`); this forces a fresh pass.
    /// The stored layout is not modified — positions on screen are always
    /// derived from it.
    pub fn resize_windows(&mut self, terminal_width: u16, terminal_height: u16) {
        self.invalidate_display();
        self.resolve_display(terminal_width, terminal_height);
        self.needs_render = true;
        let message = match self.display_mode() {
            super::resolve::DisplayMode::Normal => format!(
                "Layout fitted to {}x{}",
                terminal_width, terminal_height
            ),
            super::resolve::DisplayMode::Narrow => format!(
                "Layout fitted to {}x{} (narrow: side panels hidden)",
                terminal_width, terminal_height
            ),
            super::resolve::DisplayMode::Essentials => format!(
                "{}x{} is too small for this layout - showing the story window and command line only",
                terminal_width, terminal_height
            ),
        };
        self.add_system_message(&message);
    }

    /// Helper to get minimum widget size based on widget type (from VellumFE)
    fn widget_min_size(&self, widget_type: &str) -> (u16, u16) {
        widget_min_size_for(widget_type)
    }

    pub fn window_min_size(&self, window_name: &str) -> (u16, u16) {
        if let Some(window_def) = self.layout.windows.iter().find(|w| w.name() == window_name) {
            let (default_min_cols, default_min_rows) =
                self.widget_min_size(window_def.widget_type());
            let base = window_def.base();
            let min_cols = base.placement.min_cols.unwrap_or(default_min_cols);
            let min_rows = base.placement.min_rows.unwrap_or(default_min_rows);
            (min_cols, min_rows)
        } else {
            self.widget_min_size("text")
        }
    }

    /// Sync layout WindowDefs to ui_state WindowStates without destroying content
    ///
    /// Uses exact positions from layout file.
    /// Use .resize command for delta-based proportional scaling.
    pub fn sync_layout_to_ui_state(
        &mut self,
        terminal_width: u16,
        terminal_height: u16,
        _old_layout: &Layout,
    ) {
        tracing::info!("--- sync_layout_to_ui_state START ---");
        tracing::info!("Terminal size: {}x{}", terminal_width, terminal_height);
        tracing::info!("New layout has {} windows", self.layout.windows.len());

        // Use exact positions from layout file
        tracing::debug!("Using exact positions from layout file");

        // Track which windows are in the new layout AND visible
        let new_window_names: std::collections::HashSet<String> = self
            .layout
            .windows
            .iter()
            .filter(|w| w.base().placement.visibility.is_shown())
            .map(|w| w.name().to_string())
            .collect();

        tracing::info!("Visible windows in new layout: {:?}", new_window_names);

        let current_window_names: std::collections::HashSet<String> =
            self.ui_state.windows.keys().cloned().collect();
        tracing::info!("Windows currently in UI state: {:?}", current_window_names);

        // Collect windows to create (can't create while iterating due to borrow checker)
        let mut windows_to_create: Vec<crate::config::WindowDef> = Vec::new();
        let mut windows_to_update = 0;

        // Update existing windows' positions
        for window_def in &self.layout.windows {
            let window_name = window_def.name().to_string();
            let base = window_def.base();

            // Skip windows that shouldn't render (Hidden)
            if !base.placement.visibility.is_shown() {
                tracing::debug!("Skipping hidden window '{}'", window_name);
                continue;
            }

            // Use exact position from layout file
            let position = WindowPosition {
                x: base.placement.col,
                y: base.placement.row,
                width: base.placement.cols,
                height: base.placement.rows,
            };

            tracing::debug!(
                "Processing window '{}': exact pos=({},{}) size={}x{}",
                window_name,
                position.x.get(),
                position.y.get(),
                position.width.get(),
                position.height.get()
            );

            if let Some(window_state) = self.ui_state.windows.get_mut(&window_name) {
                // Window exists - just update position (preserve content!)
                let old_pos = window_state.position.clone();
                window_state.position = position.clone();
                windows_to_update += 1;
                tracing::info!(
                    "UPDATING window '{}': pos ({},{})ΓåÆ({},{}) size {}x{}ΓåÆ{}x{}",
                    window_name,
                    old_pos.x.get(),
                    old_pos.y.get(),
                    position.x.get(),
                    position.y.get(),
                    old_pos.width.get(),
                    old_pos.height.get(),
                    position.width.get(),
                    position.height.get()
                );
            } else {
                // Window doesn't exist - queue for creation
                tracing::info!(
                    "Window '{}' not in UI state - queuing for creation",
                    window_name
                );
                windows_to_create.push(window_def.clone());
            }
        }

        tracing::info!(
            "Summary: {} windows to update, {} windows to create",
            windows_to_update,
            windows_to_create.len()
        );

        // Create new windows
        if !windows_to_create.is_empty() {
            tracing::info!("Creating {} new windows...", windows_to_create.len());
            for window_def in windows_to_create {
                let window_name = window_def.name().to_string();
                tracing::info!(
                    "CREATING window '{}' ({})",
                    window_name,
                    window_def.widget_type()
                );
                self.add_new_window(&window_def, terminal_width, terminal_height);
            }
        }

        // Remove windows that are no longer in the layout
        let windows_to_remove: Vec<String> = self
            .ui_state
            .windows
            .keys()
            .filter(|name| !new_window_names.contains(*name))
            .cloned()
            .collect();

        if !windows_to_remove.is_empty() {
            tracing::info!(
                "Removing {} windows not in new layout: {:?}",
                windows_to_remove.len(),
                windows_to_remove
            );
            for window_name in windows_to_remove {
                self.ui_state.remove_window(&window_name);
                tracing::info!("REMOVED window '{}'", window_name);
            }
        } else {
            tracing::info!("No windows to remove");
        }

        tracing::info!("--- sync_layout_to_ui_state COMPLETE ---");
    }

    /// Load a saved layout with terminal size for immediate reinitialization
    pub fn load_layout_with_size(&mut self, name: &str, width: u16, height: u16) {
        let layout_path = match Config::layout_path(name) {
            Ok(path) => path,
            Err(e) => {
                self.add_system_message(&format!("Failed to get layout path: {}", e));
                return;
            }
        };

        match Layout::load_from_file(&layout_path) {
            Ok(new_layout) => {
                self.apply_layout_theme(new_layout.theme.as_deref());
                self.layout = new_layout;
                self.invalidate_display();
                self.add_system_message(&format!("Layout '{}' loaded", name));

                // Clear modified flag and update base layout name
                self.layout_modified_since_save = false;
                self.base_layout_name = Some(name.to_string());

                // Reinitialize windows from new layout with actual terminal size
                self.init_windows(width, height);
                self.needs_render = true;

                // Signal frontend to reset widget caches
                self.ui_state.needs_widget_reset = true;
            }
            Err(e) => self.add_system_message(&format!("Failed to load layout: {}", e)),
        }
    }

    /// List all saved layouts
    pub fn list_layouts(&mut self) {
        match Config::list_layouts() {
            Ok(layouts) => {
                if layouts.is_empty() {
                    self.add_system_message("No saved layouts");
                } else {
                    self.add_system_message(&format!("=== Saved Layouts ({}) ===", layouts.len()));
                    for layout in layouts {
                        self.add_system_message(&format!("  {}", layout));
                    }
                }
            }
            Err(e) => self.add_system_message(&format!("Failed to list layouts: {}", e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{
        BorderSides, Layout, SpacerWidgetData, TuiPlacement, WindowBase, WindowDef,
    };

    // ========== Test helpers ==========

    /// Helper to create a minimal WindowBase for testing
    fn test_window_base(name: &str, col: u16, row: u16, cols: u16, rows: u16) -> WindowBase {
        WindowBase {
            placement: TuiPlacement {
                row: crate::data::geometry::Row::new(row),
                col: crate::data::geometry::Col::new(col),
                rows: crate::data::geometry::Height::new(rows),
                cols: crate::data::geometry::Width::new(cols),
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

    fn test_layout_empty() -> Layout {
        Layout {
            windows: vec![],
            terminal_width: Some(80),
            terminal_height: Some(24),
            base_layout: None,
            theme: None,
            unknown_windows: Vec::new(),
            deleted_windows: Vec::new(),
        }
    }

    fn test_layout_with_windows(windows: Vec<WindowDef>) -> Layout {
        Layout {
            windows,
            terminal_width: Some(80),
            terminal_height: Some(24),
            base_layout: None,
            theme: None,
            unknown_windows: Vec::new(),
            deleted_windows: Vec::new(),
        }
    }

    // ========== Widget min size tests ==========

    /// Helper that replicates widget_min_size logic for testing
    fn widget_min_size_standalone(widget_type: &str) -> (u16, u16) {
        match widget_type {
            "indicator" => (2, 1),
            "progress" | "countdown" | "hands" | "hand" => (10, 1),
            "compass" => (13, 5),
            "map" => (10, 5),
            "injury_doll" => (20, 10),
            "dashboard" => (15, 3),
            "command_input" => (20, 1),
            "quickbar" => (20, 1),
            "hotkeybar" => (20, 1),
            "dialogpanel" => (14, 4),
            "spacer" => (1, 1),
            _ => (5, 3), // text, room, tabbed, etc.
        }
    }

    /// Guard: the standalone replica above must stay in sync with the real
    /// `AppCore::widget_min_size`. This copy silently drifted once already
    /// (it was missing the "map" arm), so pin every type against the source.
    #[test]
    fn widget_min_size_standalone_matches_real_impl() {
        let core = AppCore::new_for_test();
        for wt in [
            "indicator",
            "progress",
            "countdown",
            "hands",
            "hand",
            "compass",
            "map",
            "injury_doll",
            "dashboard",
            "command_input",
            "quickbar",
            "hotkeybar",
            "dialogpanel",
            "spacer",
            "text",
            "room",
            "tabbedtext",
            "unknown_type",
        ] {
            assert_eq!(
                widget_min_size_standalone(wt),
                core.widget_min_size(wt),
                "widget_min_size mismatch for '{wt}' — standalone replica drifted from the real impl"
            );
        }
    }

    #[test]
    fn test_widget_min_size_indicator() {
        let (cols, rows) = widget_min_size_standalone("indicator");
        assert_eq!(cols, 2);
        assert_eq!(rows, 1);
    }

    #[test]
    fn test_widget_min_size_progress() {
        let (cols, rows) = widget_min_size_standalone("progress");
        assert_eq!(cols, 10);
        assert_eq!(rows, 1);
    }

    #[test]
    fn test_widget_min_size_countdown() {
        let (cols, rows) = widget_min_size_standalone("countdown");
        assert_eq!(cols, 10);
        assert_eq!(rows, 1);
    }

    #[test]
    fn test_widget_min_size_hands() {
        let (cols, rows) = widget_min_size_standalone("hands");
        assert_eq!(cols, 10);
        assert_eq!(rows, 1);
    }

    #[test]
    fn test_widget_min_size_hand() {
        let (cols, rows) = widget_min_size_standalone("hand");
        assert_eq!(cols, 10);
        assert_eq!(rows, 1);
    }

    #[test]
    fn test_widget_min_size_compass() {
        let (cols, rows) = widget_min_size_standalone("compass");
        assert_eq!(cols, 13);
        assert_eq!(rows, 5);
    }

    #[test]
    fn test_widget_min_size_injury_doll() {
        let (cols, rows) = widget_min_size_standalone("injury_doll");
        assert_eq!(cols, 20);
        assert_eq!(rows, 10);
    }

    #[test]
    fn test_widget_min_size_dashboard() {
        let (cols, rows) = widget_min_size_standalone("dashboard");
        assert_eq!(cols, 15);
        assert_eq!(rows, 3);
    }

    #[test]
    fn test_widget_min_size_command_input() {
        let (cols, rows) = widget_min_size_standalone("command_input");
        assert_eq!(cols, 20);
        assert_eq!(rows, 1);
    }

    #[test]
    fn test_widget_min_size_quickbar() {
        let (cols, rows) = widget_min_size_standalone("quickbar");
        assert_eq!(cols, 20);
        assert_eq!(rows, 1);
    }

    #[test]
    fn test_widget_min_size_text() {
        let (cols, rows) = widget_min_size_standalone("text");
        assert_eq!(cols, 5);
        assert_eq!(rows, 3);
    }

    #[test]
    fn test_widget_min_size_room() {
        let (cols, rows) = widget_min_size_standalone("room");
        assert_eq!(cols, 5);
        assert_eq!(rows, 3);
    }

    #[test]
    fn test_widget_min_size_tabbed() {
        let (cols, rows) = widget_min_size_standalone("tabbed");
        assert_eq!(cols, 5);
        assert_eq!(rows, 3);
    }

    #[test]
    fn test_widget_min_size_unknown() {
        let (cols, rows) = widget_min_size_standalone("unknown_type");
        assert_eq!(cols, 5);
        assert_eq!(rows, 3);
    }

    // ========== Static widget categorization tests ==========

    /// Widget types that should not resize (both dimensions)
    fn is_static_both(widget_type: &str) -> bool {
        matches!(widget_type, "indicator")
    }

    /// Widget types that should not resize height
    fn is_static_height(widget_type: &str) -> bool {
        matches!(
            widget_type,
            "progress"
                | "countdown"
                | "hands"
                | "hand"
                | "left"
                | "right"
                | "spell"
                | "lefthand"
                | "righthand"
                | "spellhand"
                | "command_input"
                | "quickbar"
        )
    }

    #[test]
    fn test_compass_is_scalable() {
        assert!(!is_static_both("compass"));
    }

    #[test]
    fn test_injury_doll_is_scalable() {
        assert!(!is_static_both("injury_doll"));
    }

    #[test]
    fn test_dashboard_is_scalable() {
        // Dashboard should scale with terminal resize (not static)
        assert!(!is_static_both("dashboard"));
    }

    #[test]
    fn test_static_both_indicator() {
        assert!(is_static_both("indicator"));
    }

    #[test]
    fn test_static_both_text_is_scalable() {
        assert!(!is_static_both("text"));
    }

    #[test]
    fn test_static_both_room_is_scalable() {
        assert!(!is_static_both("room"));
    }

    #[test]
    fn test_static_height_progress() {
        assert!(is_static_height("progress"));
    }

    #[test]
    fn test_static_height_countdown() {
        assert!(is_static_height("countdown"));
    }

    #[test]
    fn test_static_height_hands() {
        assert!(is_static_height("hands"));
        assert!(is_static_height("hand"));
        assert!(is_static_height("lefthand"));
        assert!(is_static_height("righthand"));
        assert!(is_static_height("spellhand"));
    }

    #[test]
    fn test_static_height_command_input() {
        assert!(is_static_height("command_input"));
    }

    #[test]
    fn test_static_height_quickbar() {
        assert!(is_static_height("quickbar"));
    }

    #[test]
    fn test_static_height_text_is_scalable() {
        assert!(!is_static_height("text"));
    }

    // ========== Layout structure tests ==========

    #[test]
    fn test_empty_layout() {
        let layout = test_layout_empty();
        assert!(layout.windows.is_empty());
        assert_eq!(layout.terminal_width, Some(80));
        assert_eq!(layout.terminal_height, Some(24));
    }

    #[test]
    fn test_layout_with_theme() {
        let mut layout = test_layout_empty();
        layout.theme = Some("dark".to_string());
        assert_eq!(layout.theme, Some("dark".to_string()));
    }

    #[test]
    fn test_layout_terminal_size() {
        let mut layout = test_layout_empty();
        layout.terminal_width = Some(120);
        layout.terminal_height = Some(40);
        assert_eq!(layout.terminal_width, Some(120));
        assert_eq!(layout.terminal_height, Some(40));
    }

    // ========== Delta calculation tests ==========

    #[test]
    fn test_delta_calculation_grow() {
        let baseline_width: u16 = 80;
        let baseline_height: u16 = 24;
        let terminal_width: u16 = 100;
        let terminal_height: u16 = 30;

        let width_delta = terminal_width as i32 - baseline_width as i32;
        let height_delta = terminal_height as i32 - baseline_height as i32;

        assert_eq!(width_delta, 20);
        assert_eq!(height_delta, 6);
    }

    #[test]
    fn test_delta_calculation_shrink() {
        let baseline_width: u16 = 100;
        let baseline_height: u16 = 40;
        let terminal_width: u16 = 80;
        let terminal_height: u16 = 24;

        let width_delta = terminal_width as i32 - baseline_width as i32;
        let height_delta = terminal_height as i32 - baseline_height as i32;

        assert_eq!(width_delta, -20);
        assert_eq!(height_delta, -16);
    }

    #[test]
    fn test_delta_calculation_no_change() {
        let baseline_width: u16 = 80;
        let baseline_height: u16 = 24;
        let terminal_width: u16 = 80;
        let terminal_height: u16 = 24;

        let width_delta = terminal_width as i32 - baseline_width as i32;
        let height_delta = terminal_height as i32 - baseline_height as i32;

        assert_eq!(width_delta, 0);
        assert_eq!(height_delta, 0);
    }

    // ========== Proportional distribution tests ==========

    #[test]
    fn test_proportional_share_calculation() {
        // If window is 40 cols out of 80 total, it gets 50% of delta
        let window_cols: u16 = 40;
        let total_cols: u16 = 80;
        let width_delta: i32 = 20;

        let proportion = window_cols as f64 / total_cols as f64;
        let share = (proportion * width_delta as f64).floor() as i32;

        assert_eq!(proportion, 0.5);
        assert_eq!(share, 10);
    }

    #[test]
    fn test_proportional_share_uneven() {
        // If window is 30 cols out of 80 total (37.5%)
        let window_cols: u16 = 30;
        let total_cols: u16 = 80;
        let width_delta: i32 = 16;

        let proportion = window_cols as f64 / total_cols as f64;
        let share = (proportion * width_delta as f64).floor() as i32;

        assert_eq!(proportion, 0.375);
        assert_eq!(share, 6); // floor(0.375 * 16) = floor(6) = 6
    }

    #[test]
    fn test_proportional_share_negative_delta() {
        // Shrinking: 40 cols out of 80 total, -20 delta
        let window_cols: u16 = 40;
        let total_cols: u16 = 80;
        let width_delta: i32 = -20;

        let proportion = window_cols as f64 / total_cols as f64;
        let share = (proportion * width_delta as f64).floor() as i32;

        assert_eq!(share, -10);
    }

    // ========== Min constraint tests ==========

    #[test]
    fn test_min_constraint_applied() {
        let original_cols: u16 = 20;
        let delta: i32 = -25; // Would make it -5
        let min_cols: u16 = 5;

        let new_cols = ((original_cols as i32 + delta).max(min_cols as i32)) as u16;

        assert_eq!(new_cols, 5); // Clamped to minimum
    }

    #[test]
    fn test_min_constraint_not_needed() {
        let original_cols: u16 = 20;
        let delta: i32 = -10; // Would make it 10
        let min_cols: u16 = 5;

        let new_cols = ((original_cols as i32 + delta).max(min_cols as i32)) as u16;

        assert_eq!(new_cols, 10); // No clamping needed
    }

    // ========== Max constraint tests ==========

    #[test]
    fn test_max_constraint_applied() {
        let original_cols: u16 = 20;
        let delta: i32 = 30; // Would make it 50
        let max_cols: Option<u16> = Some(40);

        let mut new_cols = (original_cols as i32 + delta) as u16;
        if let Some(max) = max_cols {
            new_cols = new_cols.min(max);
        }

        assert_eq!(new_cols, 40); // Clamped to maximum
    }

    #[test]
    fn test_max_constraint_not_needed() {
        let original_cols: u16 = 20;
        let delta: i32 = 10; // Would make it 30
        let max_cols: Option<u16> = Some(40);

        let mut new_cols = (original_cols as i32 + delta) as u16;
        if let Some(max) = max_cols {
            new_cols = new_cols.min(max);
        }

        assert_eq!(new_cols, 30); // No clamping needed
    }

    #[test]
    fn test_no_max_constraint() {
        let original_cols: u16 = 20;
        let delta: i32 = 100; // Would make it 120
        let max_cols: Option<u16> = None;

        let mut new_cols = (original_cols as i32 + delta) as u16;
        if let Some(max) = max_cols {
            new_cols = new_cols.min(max);
        }

        assert_eq!(new_cols, 120); // No maximum constraint
    }

    // ========== Terminal size validation tests ==========

    #[test]
    fn test_terminal_size_sufficient() {
        let window_col: u16 = 0;
        let window_cols: u16 = 80;
        let window_row: u16 = 0;
        let window_rows: u16 = 24;
        let terminal_width: u16 = 80;
        let terminal_height: u16 = 24;

        let required_width = window_col + window_cols;
        let required_height = window_row + window_rows;

        let fits = terminal_width >= required_width && terminal_height >= required_height;
        assert!(fits);
    }

    #[test]
    fn test_terminal_size_too_small_width() {
        let window_col: u16 = 0;
        let window_cols: u16 = 100;
        let terminal_width: u16 = 80;

        let required_width = window_col + window_cols;
        let fits = terminal_width >= required_width;
        assert!(!fits);
    }

    #[test]
    fn test_terminal_size_too_small_height() {
        let window_row: u16 = 10;
        let window_rows: u16 = 20;
        let terminal_height: u16 = 24;

        let required_height = window_row + window_rows;
        let fits = terminal_height >= required_height;
        assert!(!fits); // 10 + 20 = 30 > 24
    }

    #[test]
    fn test_terminal_size_offset_window() {
        // Window at position (20, 10) with size 40x10
        let window_col: u16 = 20;
        let window_cols: u16 = 40;
        let window_row: u16 = 10;
        let window_rows: u16 = 10;
        let terminal_width: u16 = 80;
        let terminal_height: u16 = 24;

        let required_width = window_col + window_cols; // 20 + 40 = 60
        let required_height = window_row + window_rows; // 10 + 10 = 20

        let fits = terminal_width >= required_width && terminal_height >= required_height;
        assert!(fits); // 60 <= 80 and 20 <= 24
    }

    // ========== WindowDef extraction tests ==========

    #[test]
    fn test_window_def_name() {
        let base = test_window_base("main", 0, 0, 80, 24);
        let spacer = WindowDef::Spacer {
            base,
            data: SpacerWidgetData {},
        };
        assert_eq!(spacer.name(), "main");
    }

    #[test]
    fn test_window_def_widget_type_spacer() {
        let base = test_window_base("spacer_1", 0, 0, 5, 1);
        let spacer = WindowDef::Spacer {
            base,
            data: SpacerWidgetData {},
        };
        assert_eq!(spacer.widget_type(), "spacer");
    }

    #[test]
    fn test_window_def_base_position() {
        let base = test_window_base("test", 10, 20, 40, 15);
        let spacer = WindowDef::Spacer {
            base,
            data: SpacerWidgetData {},
        };
        let b = spacer.base();
        assert_eq!(b.placement.col.get(), 10);
        assert_eq!(b.placement.row.get(), 20);
        assert_eq!(b.placement.cols.get(), 40);
        assert_eq!(b.placement.rows.get(), 15);
    }

    #[test]
    fn test_window_base_visibility() {
        let mut base = test_window_base("test", 0, 0, 10, 10);
        assert!(base.placement.visibility.is_shown());

        base.placement.visibility = crate::config::WindowVisibility::Hidden;
        assert!(!base.placement.visibility.is_shown());
    }

    // ========== Layout window collection tests ==========

    #[test]
    fn test_layout_window_names() {
        let windows = vec![
            WindowDef::Spacer {
                base: test_window_base("main", 0, 0, 60, 20),
                data: SpacerWidgetData {},
            },
            WindowDef::Spacer {
                base: test_window_base("sidebar", 60, 0, 20, 20),
                data: SpacerWidgetData {},
            },
        ];
        let layout = test_layout_with_windows(windows);

        let names: Vec<&str> = layout.windows.iter().map(|w| w.name()).collect();
        assert_eq!(names, vec!["main", "sidebar"]);
    }

    #[test]
    fn test_layout_visible_windows() {
        let mut hidden_base = test_window_base("hidden", 0, 0, 10, 10);
        hidden_base.placement.visibility = crate::config::WindowVisibility::Hidden;

        let windows = vec![
            WindowDef::Spacer {
                base: test_window_base("visible1", 0, 0, 40, 20),
                data: SpacerWidgetData {},
            },
            WindowDef::Spacer {
                base: hidden_base,
                data: SpacerWidgetData {},
            },
            WindowDef::Spacer {
                base: test_window_base("visible2", 40, 0, 40, 20),
                data: SpacerWidgetData {},
            },
        ];
        let layout = test_layout_with_windows(windows);

        let visible_count = layout
            .windows
            .iter()
            .filter(|w| w.base().placement.visibility.is_shown())
            .count();
        assert_eq!(visible_count, 2);
    }

    // ========== Window position tests ==========

    #[test]
    fn test_window_position_clone() {
        let pos = WindowPosition {
            x: crate::data::geometry::Col::new(10),
            y: crate::data::geometry::Row::new(20),
            width: crate::data::geometry::Width::new(80),
            height: crate::data::geometry::Height::new(24),
        };
        let cloned = pos.clone();
        assert_eq!(pos.x, cloned.x);
        assert_eq!(pos.y, cloned.y);
        assert_eq!(pos.width, cloned.width);
        assert_eq!(pos.height, cloned.height);
    }

    #[test]
    fn test_window_position_from_base() {
        let base = test_window_base("test", 15, 5, 50, 18);
        let pos = WindowPosition {
            x: base.placement.col,
            y: base.placement.row,
            width: base.placement.cols,
            height: base.placement.rows,
        };
        assert_eq!(pos.x.get(), 15);
        assert_eq!(pos.y.get(), 5);
        assert_eq!(pos.width.get(), 50);
        assert_eq!(pos.height.get(), 18);
    }

    // ========== Remainder distribution tests ==========

    #[test]
    fn test_remainder_positive() {
        let total_delta: i32 = 17;
        let distributed: i32 = 15; // Proportional distribution gave 15
        let remainder = total_delta - distributed;
        assert_eq!(remainder, 2); // 2 extra columns to distribute
    }

    #[test]
    fn test_remainder_negative() {
        let total_delta: i32 = -17;
        let distributed: i32 = -15; // Proportional distribution gave -15
        let remainder = total_delta - distributed;
        assert_eq!(remainder, -2); // 2 columns still to remove
    }

    #[test]
    fn test_remainder_zero() {
        let total_delta: i32 = 20;
        let distributed: i32 = 20;
        let remainder = total_delta - distributed;
        assert_eq!(remainder, 0); // Perfect distribution
    }

}
