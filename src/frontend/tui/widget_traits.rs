//! Behavior traits for menu widgets
//!
//! These traits define common behaviors that widgets can implement,
//! enabling code reuse and consistent patterns across all menu widgets.

/// Trait for widgets that support list navigation
pub trait Navigable {
    /// Move selection up one item
    fn navigate_up(&mut self);

    /// Move selection down one item
    fn navigate_down(&mut self);
}

/// Trait for widgets with boolean toggles (checkboxes)
pub trait Toggleable {
    /// Toggle the focused boolean field
    /// Returns the new value if successful
    fn toggle_focused(&mut self) -> Option<bool>;
}

/// Trait for widgets that support field navigation (forms)
pub trait FieldNavigable {
    /// Move to next field (Tab)
    fn next_field(&mut self);

    /// Move to previous field (Shift+Tab)
    fn previous_field(&mut self);
}

// BrowserNavigable trait removed - browsers now implement Navigable + Selectable directly
