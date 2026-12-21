//! Alert plumbing on `AppCore`: draining pattern-matched triggers, evaluating
//! condition gates each frame, and retiring expired alerts.
//!
//! Split out of `state.rs` to keep that file a facade. The decision logic
//! itself lives in `core::alerts`; this module is the wiring between the
//! message pump, the game state, and that engine.

use super::AppCore;

/// Is this gate empty of any actual test?
///
/// `Condition::All { conditions: [] }` evaluates to TRUE by the ordinary
/// rules of `.all()`, which is correct logic and useless as a trigger: a
/// half-built gate would fire immediately and keep firing. Detecting it here
/// (rather than changing `eval_condition`'s semantics, which hotbars and the
/// injury doll also depend on) keeps the fix local to alerts.
fn is_empty_gate(condition: &crate::config::Condition) -> bool {
    match condition {
        crate::config::Condition::All { conditions }
        | crate::config::Condition::Any { conditions } => {
            conditions.is_empty() || conditions.iter().all(is_empty_gate)
        }
        _ => false,
    }
}

impl AppCore {
    /// Snapshot where the player is, for pack scoping.
    ///
    /// `location` and `tags` come from the mapdb (absent when the room is
    /// unmapped), `realm` straight off the wire via `<roommeta>` — which is
    /// why zone scoping still works in places the mapdb has never seen.
    pub fn current_room_scope(&self) -> crate::config::RoomScope {
        let uid = self
            .nav_room_id
            .as_deref()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .filter(|&u| u != 0);
        let (location, tags) = match (self.map.current_room_id, self.map.mapdb()) {
            (Some(id), Some(db)) => match db.room(id) {
                Some(room) => (room.location.clone(), room.tags.clone()),
                None => (self.map.current_location.clone(), Vec::new()),
            },
            _ => (self.map.current_location.clone(), Vec::new()),
        };
        crate::config::RoomScope {
            location,
            realm: self.game_state.room_meta.realm,
            tags,
            uid,
        }
    }

    /// Re-arm alert packs for the current room, if the scope actually changed.
    ///
    /// The matcher has no per-pack partitioning — membership of the pattern
    /// Vec IS the arming mechanism — so re-arming means rebuilding the rule
    /// set from packs whose scope admits this room. That rebuild is an
    /// Aho-Corasick construction, cheap but not free, and the player moves
    /// constantly; gating on a scope EQUALITY check means walking twenty
    /// rooms inside one area rebuilds nothing.
    ///
    /// Deliberately reuses the already-loaded `config.highlights` source of
    /// truth rather than calling `reload_highlights`, which re-reads from
    /// disk — far too expensive to do per room.
    pub fn rearm_alert_packs(&mut self) {
        let scope = self.current_room_scope();
        if self.last_pack_scope.as_ref() == Some(&scope) {
            return;
        }
        // First call of the session loads the pack cache. Self-loading here
        // rather than at construction keeps the disk read off every AppCore
        // (tests build many) and out of the startup path.
        if !self.alert_packs_loaded {
            self.alert_packs_loaded = true;
            self.alert_packs = crate::config::Config::load_alert_packs();
            self.alertpack_approvals = crate::config::Config::load_alertpack_approvals();
        }

        let packs = self.alert_packs.clone();
        if packs.is_empty() {
            // Nothing installed: record the scope so we don't recompute it
            // every frame, and skip the rebuild entirely.
            self.last_pack_scope = Some(scope);
            return;
        }

        // Personal rules are everything not contributed by a pack; rebuild
        // the pack contribution on top of them for the new room.
        let mut highlights: std::collections::HashMap<String, crate::config::HighlightPattern> =
            self.config
                .highlights
                .iter()
                .filter(|(name, _)| !name.starts_with("pack:"))
                .map(|(name, rule)| (name.clone(), rule.clone()))
                .collect();

        crate::config::Config::merge_alert_packs(
            &mut highlights,
            &packs,
            &self.alertpack_approvals,
            &scope,
        );
        crate::config::Config::compile_highlight_patterns(&mut highlights);

        self.config.highlights = highlights;
        self.message_processor.apply_highlights_config(
            self.config.highlights.clone(),
            self.config.highlight_settings.clone(),
        );
        // A pack entering scope brings condition rules whose gates may already
        // be true. Reset edges so those adopt current state silently instead
        // of firing a burst the moment you walk through a door.
        self.alerts.reset_edges();
        self.last_pack_scope = Some(scope);
    }

    /// Reload pack files and approvals from disk into the in-memory cache the
    /// per-room re-arm reads. Called after any pack enable/approve change.
    pub fn refresh_alert_packs(&mut self) {
        self.alert_packs_loaded = true;
        self.alert_packs = crate::config::Config::load_alert_packs();
        self.alertpack_approvals = crate::config::Config::load_alertpack_approvals();
        // Force the next re-arm to rebuild even if the room didn't change.
        self.last_pack_scope = None;
    }

    /// Apply an alert's timer side effects: cancel what it cancels, then start
    /// what it starts. Cancel-before-start so a rule that both cancels and
    /// restarts the same id ends with a running bar, not a removed one.
    fn apply_alert_timers(&mut self, spec: &crate::config::AlertSpec, fallback_id: &str) {
        use crate::core::alert_timers::{self, TIMERS_CATEGORY};
        if spec.timer.is_none() && spec.cancels.is_empty() {
            return;
        }
        let now_server = self.now_server();
        let store = self
            .game_state
            .effects
            .entry(TIMERS_CATEGORY.to_string())
            .or_insert_with(|| crate::data::ActiveEffectsContent {
                category: TIMERS_CATEGORY.to_string(),
                effects: Vec::new(),
                generation: 0,
            });

        let mut changed = alert_timers::cancel(store, &spec.cancels);
        if let Some(timer) = spec.timer.as_ref() {
            let id = timer.id.as_deref().unwrap_or(fallback_id);
            alert_timers::start(
                store,
                id,
                &timer.label,
                timer.duration,
                timer.color.as_deref(),
                now_server,
            );
            changed = true;
        }
        if changed {
            self.sync_timer_windows();
        }
    }

    /// Retire expired timer bars. Called once per frame; without this they
    /// would hold at 00:00:00 forever, because the effects model expects a
    /// server to do the removing and client timers have no server.
    pub fn tick_alert_timers(&mut self) {
        use crate::core::alert_timers::{self, TIMERS_CATEGORY};
        let now_server = self.now_server();
        let Some(store) = self.game_state.effects.get_mut(TIMERS_CATEGORY) else {
            return;
        };
        if store.effects.is_empty() {
            return;
        }
        if alert_timers::reap(store, now_server) {
            self.sync_timer_windows();
        }
    }

    /// Push the timer store into every window displaying the Timers category.
    ///
    /// Server-fed effects resolve ONE hardcoded window name per category; a
    /// client category has no such mapping, so this syncs by category instead
    /// — which also means a user may have several Timers windows if they want.
    fn sync_timer_windows(&mut self) {
        use crate::core::alert_timers::TIMERS_CATEGORY;
        let Some(store) = self.game_state.effects.get(TIMERS_CATEGORY) else {
            return;
        };
        let effects = store.effects.clone();
        let generation = store.generation;
        for window in self.ui_state.windows.values_mut() {
            if let crate::data::WindowContent::ActiveEffects(ref mut content) = window.content {
                if content.category.eq_ignore_ascii_case(TIMERS_CATEGORY) {
                    content.effects = effects.clone();
                    content.generation = generation;
                }
            }
        }
    }

    /// Hand queued alert triggers to the core alert state, which applies the
    /// cooldown and cap. Mirrors `apply_pending_status_actions`: the message
    /// pump collects, AppCore admits, frontends only draw.
    pub fn apply_pending_alerts(&mut self) {
        // Config is the authority for the kill switch; sync it here rather
        // than mirroring it into a second place that can drift. Toggling it
        // off also clears what is already on screen (see `set_enabled`).
        let enabled = self.config.highlight_settings.alerts_enabled;
        if self.alerts.is_enabled() != enabled {
            self.alerts.set_enabled(enabled);
        }
        if self.message_processor.pending_alerts.is_empty() {
            return;
        }
        let triggers: Vec<_> = self.message_processor.pending_alerts.drain(..).collect();
        let now = std::time::Instant::now();
        for trigger in triggers {
            // Timers ride the same admission decision as the overlay: a
            // cooldown-suppressed alert must not restart its bar either.
            let key = trigger.key.clone();
            let spec = trigger.spec.clone();
            if self.alerts.fire(trigger, now) {
                self.apply_alert_timers(&spec, &key);
            }
        }
    }

    /// Evaluate condition-gated alerts and fire the ones that just became
    /// true. Runs once per frame in `poll_map`.
    ///
    /// Core owns this, not a render path. `eval_condition` is pure and takes
    /// only `&GameState`, so evaluating here costs nothing extra and buys
    /// three things a frontend evaluation could never provide: detached
    /// viewports can't double-fire, painting stays side-effect free, and the
    /// phone bridge sees the same alerts the desktop does.
    ///
    /// Time-based gates (an effect with under five seconds left) are exactly
    /// why this is a frame tick rather than a post-message hook — no message
    /// arrives when a timer simply runs down.
    pub fn tick_alert_conditions(&mut self) {
        if !self.config.highlight_settings.alerts_enabled {
            return;
        }

        // Collect first, fire second: evaluation borrows game_state
        // immutably while firing needs &mut self.
        let now = std::time::Instant::now();
        let now_server = self.now_server();
        let gameobj = self.gameobj_data_cached();

        // Pass 1: evaluate every gate while `game_state` and the config are
        // borrowed immutably. Nothing here touches alert state.
        let mut evaluated: Vec<(String, bool, f32, crate::config::AlertSpec)> = Vec::new();
        let mut live_keys: std::collections::HashSet<String> = std::collections::HashSet::new();

        for (name, pattern) in self.config.highlights.iter() {
            let Some(spec) = pattern.alert.as_ref() else {
                continue;
            };
            let Some(condition) = spec.when.as_ref() else {
                continue;
            };
            // A rule with BOTH a pattern and a `when` is a pattern alert that
            // happens to be gated; phase 1 fires it from the text match. Only
            // pattern-less rules are condition-driven, so skip those here to
            // avoid firing the same rule from two engines.
            if !pattern.pattern.is_empty() {
                continue;
            }
            // An empty group is vacuously TRUE (`[].all()` is true), so a gate
            // the user started building but left empty would fire the instant
            // it was saved and on every re-arm thereafter. A gate with no
            // tests states no requirement, so treat it as inert.
            if is_empty_gate(condition) {
                continue;
            }

            let key = spec.id.clone().unwrap_or_else(|| format!("cond:{name}"));
            live_keys.insert(key.clone());

            let gate = crate::core::conditions::eval_condition(
                condition,
                &self.game_state,
                now_server,
                gameobj,
            );
            let rearm = spec
                .rearm
                .unwrap_or(crate::core::alerts::DEFAULT_REARM_SECS);

            evaluated.push((key, gate, rearm, spec.clone()));
        }

        if evaluated.is_empty() {
            // No condition rules at all: don't even prune, so the common case
            // (nobody uses condition alerts) costs one config scan.
            return;
        }

        // Stop tracking rules the user deleted or renamed.
        self.alerts.retain_edges(&live_keys);

        // Pass 2: feed each gate to the edge detector and fire the risers.
        for (key, gate, rearm, spec) in evaluated {
            if self.alerts.observe_condition(&key, gate, rearm, now) {
                let trigger = crate::core::highlight_engine::AlertTrigger {
                    key: key.clone(),
                    banner: spec.banner.clone(),
                    spec: spec.clone(),
                };
                if self.alerts.fire(trigger, now) {
                    self.apply_alert_timers(&spec, &key);
                }
            }
        }
    }

    /// Retire alerts whose time is up. Called once per frame with the other
    /// pollers; expiry is time-based, so this must run even on idle frames.
    pub fn tick_alerts(&mut self) {
        // Also sync the kill switch here, not just on the drain path: toggling
        // alerts off must take effect immediately even when the game is quiet
        // and no lines are arriving to drive `apply_pending_alerts`.
        let enabled = self.config.highlight_settings.alerts_enabled;
        if self.alerts.is_enabled() != enabled {
            self.alerts.set_enabled(enabled);
        }
        self.alerts.tick(std::time::Instant::now());
    }
}

impl AppCore {
    /// `.alertpacks` — list installed packs, toggle them, and work the trust
    /// gate. Text-driven for now; a browser UI is a separate piece of work,
    /// but packs must be usable and INSPECTABLE the moment they can load,
    /// since an un-inspectable trust gate is not a trust gate.
    pub fn handle_alertpacks_command(&mut self, parts: &[&str]) {
        let packs = crate::config::Config::load_alert_packs();
        let mut approvals = crate::config::Config::load_alertpack_approvals();

        match parts.get(1).map(|s| s.to_ascii_lowercase()).as_deref() {
            None | Some("list") => {
                if packs.is_empty() {
                    self.add_system_message(
                        "No alert packs installed. Drop a .toml in global/alertpacks/.",
                    );
                    return;
                }
                self.add_system_message("Alert packs:");
                for pack in &packs {
                    let on = approvals.is_enabled(&pack.name);
                    let sensitive = pack.needs_approval();
                    let approved = approvals.is_approved(&pack.name, &pack.hash);
                    let state = match (on, sensitive, approved) {
                        (false, _, _) => "off".to_string(),
                        (true, false, _) => "on".to_string(),
                        (true, true, true) => "on, approved".to_string(),
                        (true, true, false) => {
                            "on, UNAPPROVED (replace/redirect withheld)".to_string()
                        }
                    };
                    self.add_system_message(&format!(
                        "  {} [{}] - {} rules",
                        pack.name,
                        state,
                        pack.rules.len()
                    ));
                }
                self.add_system_message("Use: .alertpacks <on|off|show|approve|revoke> <name>");
            }
            Some("on") | Some("off") => {
                let on = parts[1].eq_ignore_ascii_case("on");
                let Some(name) = parts.get(2) else {
                    self.add_system_message("Usage: .alertpacks on|off <name>");
                    return;
                };
                if !packs.iter().any(|p| p.name == *name) {
                    self.add_system_message(&format!("No alert pack named '{name}'."));
                    return;
                }
                approvals.set_enabled(name, on);
                self.persist_and_reload_packs(&approvals);
                self.add_system_message(&format!(
                    "Alert pack '{name}' {}.",
                    if on { "enabled" } else { "disabled" }
                ));
                // Point at the gate rather than letting the user wonder why a
                // pack they just enabled isn't fully working.
                if on {
                    if let Some(pack) = packs.iter().find(|p| p.name == *name) {
                        if pack.needs_approval() && !approvals.is_approved(&pack.name, &pack.hash) {
                            self.add_system_message(&format!(
                                "  '{name}' contains replace/redirect rules, withheld until \
                                 you review them: .alertpacks show {name}"
                            ));
                        }
                    }
                }
            }
            Some("show") => {
                let Some(name) = parts.get(2) else {
                    self.add_system_message("Usage: .alertpacks show <name>");
                    return;
                };
                let Some(pack) = packs.iter().find(|p| p.name == *name) else {
                    self.add_system_message(&format!("No alert pack named '{name}'."));
                    return;
                };
                self.add_system_message(&format!(
                    "Pack '{}' ({} rules, hash {})",
                    pack.name,
                    pack.rules.len(),
                    &pack.hash[..8.min(pack.hash.len())]
                ));
                if pack.scope.is_unscoped() {
                    self.add_system_message("  Active everywhere.");
                } else {
                    let scope = &pack.scope;
                    let mut parts: Vec<String> = Vec::new();
                    if !scope.area.is_empty() {
                        parts.push(scope.area.join(", "));
                    }
                    if !scope.zone.is_empty() {
                        parts.push(format!(
                            "zone {}",
                            scope
                                .zone
                                .iter()
                                .map(|z| z.to_string())
                                .collect::<Vec<_>>()
                                .join("/")
                        ));
                    }
                    if !scope.tags.is_empty() {
                        parts.push(format!("tagged {}", scope.tags.join("/")));
                    }
                    if !scope.rooms.is_empty() {
                        parts.push(format!("{} specific room(s)", scope.rooms.len()));
                    }
                    self.add_system_message(&format!("  Active in: {}", parts.join("; ")));
                }
                let sensitive = pack.sensitive_rules();
                if sensitive.is_empty() {
                    self.add_system_message(
                        "  No sensitive rules: this pack cannot alter game text.",
                    );
                    return;
                }
                self.add_system_message("  Sensitive rules needing approval:");
                for (rule, what) in sensitive {
                    self.add_system_message(&format!("    {rule}: {what}"));
                }
                if approvals.is_approved(&pack.name, &pack.hash) {
                    self.add_system_message("  Status: approved.");
                } else {
                    self.add_system_message(&format!(
                        "  Status: NOT approved. Approve with: .alertpacks approve {name}"
                    ));
                }
            }
            Some("approve") | Some("revoke") => {
                let approving = parts[1].eq_ignore_ascii_case("approve");
                let Some(name) = parts.get(2) else {
                    self.add_system_message("Usage: .alertpacks approve|revoke <name>");
                    return;
                };
                let Some(pack) = packs.iter().find(|p| p.name == *name) else {
                    self.add_system_message(&format!("No alert pack named '{name}'."));
                    return;
                };
                if approving {
                    approvals.approve(&pack.name, &pack.hash);
                } else {
                    approvals.revoke(&pack.name);
                }
                self.persist_and_reload_packs(&approvals);
                self.add_system_message(&format!(
                    "Alert pack '{name}' {}.",
                    if approving {
                        "approved for its current contents"
                    } else {
                        "approval revoked"
                    }
                ));
            }
            Some(other) => {
                self.add_system_message(&format!(
                    "Unknown .alertpacks option '{other}'. \
                     Use list, on, off, show, approve, or revoke."
                ));
            }
        }
    }

    /// Save the approval record and rebuild the highlight engine so the
    /// change takes effect immediately rather than at next launch.
    fn persist_and_reload_packs(&mut self, approvals: &crate::config::AlertPackApprovals) {
        if let Err(err) = crate::config::Config::save_alertpack_approvals(approvals) {
            self.add_system_message(&format!("Failed to save alert pack settings: {err}"));
            return;
        }
        // reload_highlights refreshes the pack cache itself (the one seam
        // every pack-affecting path goes through), so no extra refresh here.
        self.reload_highlights();
    }
}

#[cfg(test)]
mod alert_condition_tests {

    // ---- Alert-started timers ---------------------------------------
}

#[cfg(test)]
mod pack_cache_tests {}
