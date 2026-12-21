//! Haptic (rumble) event detection: core watches game-state transitions
//! and queues events; frontends drain the queue and drive whatever
//! vibration hardware they have (gilrs force feedback on desktop, the
//! Gamepad vibration API on phones). Detection is frontend-agnostic so
//! every frontend sees the same moments.

use super::AppCore;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HapticEvent {
    /// A highlight rule with a rumble pattern matched; carries the
    /// pattern name (resolved via `RumbleConfig::resolve_pattern`).
    Highlight(String),
}

impl AppCore {
    /// Move highlight-matched rumble patterns from the message pipeline
    /// into the haptic queue. A chatty rule can match many lines per
    /// second, so at most one highlight rumble passes per cooldown
    /// window; the rest are dropped, not queued.
    pub fn queue_highlight_rumbles(&mut self) {
        const COOLDOWN: std::time::Duration = std::time::Duration::from_millis(1500);
        if self.message_processor.pending_rumbles.is_empty() {
            return;
        }
        let mut names = std::mem::take(&mut self.message_processor.pending_rumbles);
        let now = std::time::Instant::now();
        if let Some(last) = self.last_highlight_rumble {
            if now.duration_since(last) < COOLDOWN {
                return;
            }
        }
        self.last_highlight_rumble = Some(now);
        self.pending_haptics
            .push(HapticEvent::Highlight(names.swap_remove(0)));
    }
}

#[cfg(test)]
mod tests {}
