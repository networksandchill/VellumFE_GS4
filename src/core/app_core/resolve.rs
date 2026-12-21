//! TUI display resolver (fork feature; design and rationale in RESIZE.md).
//!
//! `AppCore.layout` is the **store**: window cells at the layout's design
//! size (`terminal_width` x `terminal_height`). Only user edits write it.
//! This module computes where every window goes at the *current* terminal
//! size and writes that into `ui_state` positions, which are display-only
//! and never saved. Because the result is always derived from the store,
//! shrinking and growing back is exact and nothing drifts.
//!
//! The resolver infers a grid from the stored window edges: every distinct
//! edge is a grid line, the bands between lines are resized, and each window
//! follows the lines it was touching. Adjacency, gaps and overlaps therefore
//! survive a resize unchanged.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use crate::config::{Layout, WindowDef, WindowVisibility};
use crate::data::geometry::{Col, Height, Row, Width};
use crate::data::WindowPosition;

use super::AppCore;

/// `(x, y, width, height)` in terminal cells.
pub type Rect = (u16, u16, u16, u16);

/// The smallest story window worth keeping the full layout for. Below this
/// the resolver switches to essentials mode instead of squeezing further.
const MAIN_FLOOR: (u16, u16) = (40, 10);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DisplayMode {
    /// Every shown window is on screen.
    #[default]
    Normal,
    /// The terminal is narrower than `narrow_cols`: side panels are hidden
    /// and the story window, command line, room, hands and vitals bars
    /// spread across the full width.
    Narrow,
    /// The terminal is shorter than `story_only_rows`, or too small for the
    /// layout's minimum sizes: only the story window and the command line
    /// (plus anything riding on the command line) are shown.
    Essentials,
}

/// Terminal sizes below which the layout is reduced. `0` disables a step.
/// Set in config.toml: `[ui] resize_story_only_rows`, `resize_narrow_cols`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Thresholds {
    pub story_only_rows: u16,
    pub narrow_cols: u16,
}

/// Output of one resolve pass.
#[derive(Debug, Clone)]
pub struct Resolved {
    /// Display rect per window, in layout order. Windows absent from this
    /// list keep whatever position they had.
    pub rects: Vec<(String, Rect)>,
    pub mode: DisplayMode,
    /// Shown windows that are hidden for lack of room (essentials mode).
    pub hidden: Vec<String>,
}

/// Resolver bookkeeping kept on `AppCore`. Display-only; never persisted.
#[derive(Debug, Default)]
pub struct DisplayState {
    /// Terminal size of the last resolve. `None` until a frontend that uses
    /// the resolver (the TUI) has rendered once.
    size: Option<(u16, u16)>,
    /// Hash of everything the last resolve depended on.
    key: Option<u64>,
    rects: HashMap<String, Rect>,
    mode: DisplayMode,
    hidden: Vec<String>,
    warned_essentials_edit: bool,
}

// ---------------------------------------------------------------------------
// Window facts
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Win {
    name: String,
    wtype: String,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    min_w: i32,
    min_h: i32,
    max_w: Option<i32>,
    max_h: Option<i32>,
    fixed_w: bool,
    fixed_h: bool,
    pin: Option<Pin>,
    /// Explicit `attach_to` (already lowercased/trimmed). `Some("none")`
    /// opts out of automatic attachment.
    attach: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Pin {
    right: bool,
    bottom: bool,
}

fn parse_pin(spec: &str) -> Option<Pin> {
    let mut pin = Pin::default();
    let mut any = false;
    for part in spec
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|p| !p.is_empty())
    {
        match part.to_ascii_lowercase().as_str() {
            "top" | "left" => any = true,
            "right" => {
                pin.right = true;
                any = true;
            }
            "bottom" => {
                pin.bottom = true;
                any = true;
            }
            _ => {}
        }
    }
    any.then_some(pin)
}

/// Widget types whose height never scales (single-row bars and the command
/// line). The command line is a hard rule: its text row is unreadable below
/// its stored height, so `scale_rows` cannot override it.
fn type_fixed_height(wtype: &str) -> bool {
    matches!(
        wtype,
        "indicator"
            | "progress"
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
    )
}

fn type_fixed_width(wtype: &str) -> bool {
    wtype == "indicator"
}

fn scale_override(value: &Option<String>) -> Option<bool> {
    match value.as_deref().map(|v| v.trim().to_ascii_lowercase()) {
        Some(v) if v == "fixed" => Some(true),
        Some(v) if v == "proportional" || v == "prop" => Some(false),
        _ => None,
    }
}

fn win_of(def: &WindowDef) -> Win {
    let base = def.base();
    let p = &base.placement;
    let wtype = def.widget_type().to_string();
    let (w, h) = (p.cols.get() as i32, p.rows.get() as i32);
    let (type_min_w, type_min_h) = super::layout::widget_min_size_for(&wtype);

    let mut min_w = p.min_cols.unwrap_or(type_min_w) as i32;
    let mut min_h = p.min_rows.unwrap_or(type_min_h) as i32;
    if base.name == "main" {
        if p.min_cols.is_none() {
            min_w = min_w.max(MAIN_FLOOR.0 as i32);
        }
        if p.min_rows.is_none() {
            min_h = min_h.max(MAIN_FLOOR.1 as i32);
        }
    }
    // Never demand more than the design itself provides, so resolving at the
    // design size is always the identity.
    let min_w = min_w.min(w).max(1);
    let min_h = min_h.min(h).max(1);
    let max_w = p.max_cols.map(|m| (m as i32).max(w));
    let max_h = p.max_rows.map(|m| (m as i32).max(h));

    let locked_w = p.min_cols.is_some() && p.min_cols == p.max_cols && p.min_cols == Some(w as u16);
    let locked_h = p.min_rows.is_some() && p.min_rows == p.max_rows && p.min_rows == Some(h as u16);

    let fixed_w = scale_override(&p.resize.scale_cols)
        .unwrap_or_else(|| type_fixed_width(&wtype) || locked_w);
    let fixed_h = if wtype == "command_input" {
        true
    } else {
        scale_override(&p.resize.scale_rows)
            .unwrap_or_else(|| type_fixed_height(&wtype) || locked_h)
    };

    Win {
        name: base.name.clone(),
        wtype,
        x: p.col.get() as i32,
        y: p.row.get() as i32,
        w,
        h,
        min_w,
        min_h,
        max_w,
        max_h,
        fixed_w,
        fixed_h,
        pin: p.resize.pin.as_deref().and_then(parse_pin),
        attach: p
            .resize
            .attach_to
            .as_ref()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    }
}

fn contains(outer: &Win, inner: &Win) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.w <= outer.x + outer.w
        && inner.y + inner.h <= outer.y + outer.h
}

// ---------------------------------------------------------------------------
// One axis of the grid
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct Span {
    start: i32,
    len: i32,
    min: i32,
    max: Option<i32>,
    fixed: bool,
}

/// Resize one axis. Returns the new `(start, len)` for every span, or `None`
/// when the minimum sizes cannot fit in `term` cells.
///
/// With `collapse`, bands that no span covers are squeezed to nothing, so the
/// spans that remain spread across the whole terminal (narrow mode).
fn solve_axis(design: i32, term: i32, spans: &[Span], collapse: bool) -> Option<Vec<(i32, i32)>> {
    let extent = spans
        .iter()
        .map(|s| s.start + s.len)
        .max()
        .unwrap_or(0)
        .max(design);

    let mut lines: Vec<i32> = vec![0, extent];
    for s in spans {
        lines.push(s.start);
        lines.push(s.start + s.len);
    }
    lines.sort_unstable();
    lines.dedup();
    let n = lines.len() - 1; // number of bands
    let line_index = |v: i32| lines.binary_search(&v).unwrap_or(0);
    let ranges: Vec<(usize, usize)> = spans
        .iter()
        .map(|s| (line_index(s.start), line_index(s.start + s.len)))
        .collect();

    let mut base: Vec<i32> = (0..n).map(|k| lines[k + 1] - lines[k]).collect();
    let mut fixed = vec![false; n];
    let mut covered = vec![false; n];
    for (s, &(a, b)) in spans.iter().zip(&ranges) {
        for k in a..b {
            covered[k] = true;
            if s.fixed {
                fixed[k] = true;
            }
        }
    }
    if collapse {
        for k in 0..n {
            if !covered[k] {
                base[k] = 0;
                fixed[k] = true;
            }
        }
    }

    // Anything the store already had past its design size stays past it.
    let target = if collapse { term } else { term + (extent - design) };
    let fixed_total: i32 = (0..n).filter(|&k| fixed[k]).map(|k| base[k]).sum();
    let flex_base: i64 = (0..n).filter(|&k| !fixed[k]).map(|k| base[k] as i64).sum();
    let flex_target = target - fixed_total;
    if flex_target < 0 {
        return None;
    }

    // Proportional share per flexible band, largest-remainder rounding so the
    // total is exact and the result depends only on the store.
    let mut size = base.clone();
    if flex_base > 0 {
        let t = flex_target as i64;
        let mut given = 0i64;
        let mut rema: Vec<(i64, usize)> = Vec::new();
        for k in (0..n).filter(|&k| !fixed[k]) {
            let num = base[k] as i64 * t;
            size[k] = (num / flex_base) as i32;
            given += num / flex_base;
            rema.push((num % flex_base, k));
        }
        rema.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        for &(_, k) in rema.iter().take((t - given).max(0) as usize) {
            size[k] += 1;
        }
    }
    // With no flexible band a larger terminal simply leaves a margin; a
    // smaller one was already rejected above via `flex_target < 0`... unless
    // the fixed bands alone overflow, which is the same check.

    // Repair min/max per window by moving cells between flexible bands.
    let mut lo = vec![0i32; n];
    let mut hi = vec![i32::MAX; n];
    let span_size = |size: &[i32], r: (usize, usize)| -> i32 { size[r.0..r.1].iter().sum() };
    for _ in 0..(spans.len() * 2 + 4) {
        let mut changed = false;
        for (s, &r) in spans.iter().zip(&ranges) {
            if s.fixed {
                continue;
            }
            let own: Vec<usize> = (r.0..r.1).filter(|&k| !fixed[k]).collect();
            if own.is_empty() {
                continue;
            }
            let mut cur = span_size(&size, r);
            while cur < s.min {
                // Take from the largest flexible band outside this window.
                let donor = (0..n)
                    .filter(|&k| !fixed[k] && !(r.0..r.1).contains(&k) && size[k] > lo[k])
                    .max_by(|&a, &b| size[a].cmp(&size[b]).then(b.cmp(&a)));
                let Some(donor) = donor else { return None };
                let taker = own
                    .iter()
                    .copied()
                    .filter(|&k| size[k] < hi[k])
                    .max_by(|&a, &b| base[a].cmp(&base[b]).then(b.cmp(&a)));
                let Some(taker) = taker else { return None };
                size[donor] -= 1;
                size[taker] += 1;
                cur += 1;
                changed = true;
            }
            if cur <= s.min {
                for &k in &own {
                    lo[k] = lo[k].max(size[k]);
                }
            }
            if let Some(max) = s.max {
                while cur > max {
                    let giver = own
                        .iter()
                        .copied()
                        .filter(|&k| size[k] > lo[k])
                        .max_by(|&a, &b| size[a].cmp(&size[b]).then(b.cmp(&a)));
                    let Some(giver) = giver else { break };
                    size[giver] -= 1;
                    cur -= 1;
                    changed = true;
                    // Hand the cell to a band outside this window if one can
                    // take it; otherwise it becomes trailing margin.
                    if let Some(recv) = (0..n)
                        .filter(|&k| !fixed[k] && !(r.0..r.1).contains(&k) && size[k] < hi[k])
                        .max_by(|&a, &b| base[a].cmp(&base[b]).then(b.cmp(&a)))
                    {
                        size[recv] += 1;
                    }
                }
                if cur >= max {
                    for &k in &own {
                        hi[k] = hi[k].min(size[k]);
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
    for (s, &r) in spans.iter().zip(&ranges) {
        if span_size(&size, r) < s.min {
            return None;
        }
    }

    let mut pos = vec![0i32; n + 1];
    for k in 0..n {
        pos[k + 1] = pos[k] + size[k];
    }
    Some(
        ranges
            .iter()
            .map(|&(a, b)| (pos[a], pos[b] - pos[a]))
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// Whole-layout resolve
// ---------------------------------------------------------------------------

fn clamp_rect(x: i32, y: i32, w: i32, h: i32, term: (u16, u16)) -> Rect {
    let (tw, th) = (term.0 as i32, term.1 as i32);
    let w = w.clamp(1, tw.max(1));
    let h = h.clamp(1, th.max(1));
    let x = x.clamp(0, (tw - w).max(0));
    let y = y.clamp(0, (th - h).max(0));
    (x as u16, y as u16, w as u16, h as u16)
}

/// Place a window that rides on `host`, given the host's stored and
/// resolved rects.
fn attached_rect(win: &Win, host: &Win, host_now: Rect, term: (u16, u16)) -> Rect {
    let (hx, hy, hw, hh) = (
        host_now.0 as i32,
        host_now.1 as i32,
        host_now.2 as i32,
        host_now.3 as i32,
    );
    let w = if win.fixed_w {
        win.w
    } else {
        (hw - (host.w - win.w)).max(win.min_w)
    };
    let h = if win.fixed_h {
        win.h
    } else {
        (hh - (host.h - win.h)).max(win.min_h)
    };
    clamp_rect(hx + (win.x - host.x), hy + (win.y - host.y), w, h, term)
}

/// Resolve the store to display rects for a `term`-sized terminal, with no
/// size thresholds (the layout is only reduced when it cannot fit). Pure.
pub fn resolve_layout(store: &Layout, term: (u16, u16)) -> Resolved {
    resolve_layout_with(store, term, Thresholds::default())
}

/// Windows kept in narrow mode: story, command line, room, hands, vitals.
fn kept_when_narrow(win: &Win) -> bool {
    win.name == "main"
        || win.wtype == "command_input"
        || win.wtype == "room"
        || win.name == "room"
        || matches!(
            win.wtype.as_str(),
            "hand" | "hands" | "left" | "right" | "spell" | "lefthand" | "righthand" | "spellhand"
        )
        || (win.wtype == "progress"
            && matches!(
                win.name.to_ascii_lowercase().as_str(),
                "health" | "mana" | "stamina" | "spirit"
            ))
}

/// Resolve the store to display rects for a `term`-sized terminal. Pure.
pub fn resolve_layout_with(store: &Layout, term: (u16, u16), limits: Thresholds) -> Resolved {
    let design = (
        store.terminal_width.unwrap_or(term.0) as i32,
        store.terminal_height.unwrap_or(term.1) as i32,
    );
    let wins: Vec<Win> = store
        .windows
        .iter()
        .filter(|d| d.base().placement.visibility == WindowVisibility::Shown)
        .map(win_of)
        .collect();
    let by_name: HashMap<&str, &Win> = wins.iter().map(|w| (w.name.as_str(), w)).collect();

    // Who rides on whom. A host must itself be a plain grid or pinned window.
    let mut host_of: HashMap<String, String> = HashMap::new();
    for win in &wins {
        if win.pin.is_some() {
            continue;
        }
        match win.attach.as_deref() {
            Some(a) if a.eq_ignore_ascii_case("none") => {}
            Some(a) => {
                if a != win.name && by_name.contains_key(a) {
                    host_of.insert(win.name.clone(), a.to_string());
                }
            }
            None => {
                // Anything drawn inside the command line rides on it.
                if win.wtype != "command_input" {
                    if let Some(cmd) = wins
                        .iter()
                        .find(|c| c.wtype == "command_input" && contains(c, win))
                    {
                        host_of.insert(win.name.clone(), cmd.name.clone());
                    }
                }
            }
        }
    }
    // No chains: a window whose host is itself attached goes on the grid.
    let attached_names: HashSet<String> = host_of.keys().cloned().collect();
    host_of.retain(|_, host| !attached_names.contains(host));

    let finish = |now: HashMap<&str, Rect>, mode: DisplayMode| Resolved {
        hidden: wins
            .iter()
            .filter(|w| !now.contains_key(w.name.as_str()))
            .map(|w| w.name.clone())
            .collect(),
        rects: wins
            .iter()
            .filter_map(|w| now.get(w.name.as_str()).map(|r| (w.name.clone(), *r)))
            .collect(),
        mode,
    };

    let story_only = limits.story_only_rows > 0 && term.1 < limits.story_only_rows;
    let narrow = limits.narrow_cols > 0 && term.0 < limits.narrow_cols;

    if !story_only && !narrow {
        let all: Vec<&Win> = wins.iter().collect();
        if let Some(now) = solve_windows(&all, &by_name, &host_of, design, term, false) {
            return finish(now, DisplayMode::Normal);
        }
    }
    if !story_only {
        // Narrow: the keep-list plus whatever rides on a kept window.
        let kept: Vec<&Win> = wins
            .iter()
            .filter(|w| match host_of.get(&w.name) {
                Some(host) => by_name.get(host.as_str()).is_some_and(|h| kept_when_narrow(h)),
                None => kept_when_narrow(w),
            })
            .collect();
        if kept.iter().any(|w| w.name == "main") {
            if let Some(now) = solve_windows(&kept, &by_name, &host_of, design, term, true) {
                return finish(now, DisplayMode::Narrow);
            }
        }
    }
    resolve_essentials(&wins, &host_of, term)
}

/// Lay out `subset` on the inferred grid, then place pinned and attached
/// windows. `None` when the minimum sizes cannot fit.
fn solve_windows<'a>(
    subset: &[&'a Win],
    by_name: &HashMap<&str, &'a Win>,
    host_of: &HashMap<String, String>,
    design: (i32, i32),
    term: (u16, u16),
    collapse: bool,
) -> Option<HashMap<&'a str, Rect>> {
    let grid: Vec<&Win> = subset
        .iter()
        .copied()
        .filter(|w| w.pin.is_none() && !host_of.contains_key(&w.name))
        .collect();

    let xs = solve_axis(
        design.0,
        term.0 as i32,
        &grid
            .iter()
            .map(|w| Span {
                start: w.x,
                len: w.w,
                min: w.min_w,
                max: w.max_w,
                fixed: w.fixed_w,
            })
            .collect::<Vec<_>>(),
        collapse,
    )?;
    let ys = solve_axis(
        design.1,
        term.1 as i32,
        &grid
            .iter()
            .map(|w| Span {
                start: w.y,
                len: w.h,
                min: w.min_h,
                max: w.max_h,
                fixed: w.fixed_h,
            })
            .collect::<Vec<_>>(),
        collapse,
    )?;

    let mut now: HashMap<&'a str, Rect> = HashMap::new();
    for (i, win) in grid.iter().enumerate() {
        let rect = (
            xs[i].0.max(0) as u16,
            ys[i].0.max(0) as u16,
            xs[i].1.max(1) as u16,
            ys[i].1.max(1) as u16,
        );
        now.insert(win.name.as_str(), rect);
    }
    for win in subset.iter().copied().filter(|w| w.pin.is_some()) {
        let pin = win.pin.unwrap_or_default();
        let x = if pin.right {
            term.0 as i32 - (design.0 - win.x)
        } else {
            win.x
        };
        let y = if pin.bottom {
            term.1 as i32 - (design.1 - win.y)
        } else {
            win.y
        };
        now.insert(win.name.as_str(), clamp_rect(x, y, win.w, win.h, term));
    }
    for win in subset.iter().copied() {
        if let Some(host_name) = host_of.get(&win.name) {
            if let (Some(host), Some(&host_now)) =
                (by_name.get(host_name.as_str()), now.get(host_name.as_str()))
            {
                now.insert(win.name.as_str(), attached_rect(win, host, host_now, term));
            }
        }
    }
    Some(now)
}

/// Story window + command line only.
fn resolve_essentials(
    wins: &[Win],
    host_of: &HashMap<String, String>,
    term: (u16, u16),
) -> Resolved {
    let cmd = wins.iter().find(|w| w.wtype == "command_input");
    let main = wins.iter().find(|w| w.name == "main").or_else(|| {
        wins.iter()
            .filter(|w| matches!(w.wtype.as_str(), "text" | "tabbedtext"))
            .max_by_key(|w| w.w * w.h)
    });
    let Some(main) = main else {
        // Nothing to prioritise: keep every window, clamped on screen.
        return Resolved {
            rects: wins
                .iter()
                .map(|w| (w.name.clone(), clamp_rect(w.x, w.y, w.w, w.h, term)))
                .collect(),
            mode: DisplayMode::Normal,
            hidden: Vec::new(),
        };
    };

    let (tw, th) = (term.0 as i32, term.1 as i32);
    let cmd_h = cmd.map(|c| c.h.min((th - 1).max(1))).unwrap_or(0);
    let mut rects: Vec<(String, Rect)> = Vec::new();
    let mut kept: HashSet<&str> = HashSet::new();
    rects.push((main.name.clone(), clamp_rect(0, 0, tw, (th - cmd_h).max(1), term)));
    kept.insert(main.name.as_str());
    if let Some(cmd) = cmd {
        if cmd.name != main.name {
            let cmd_now = clamp_rect(0, th - cmd_h, tw, cmd_h, term);
            rects.push((cmd.name.clone(), cmd_now));
            kept.insert(cmd.name.as_str());
            for win in wins {
                if host_of.get(&win.name).map(String::as_str) == Some(cmd.name.as_str()) {
                    rects.push((win.name.clone(), attached_rect(win, cmd, cmd_now, term)));
                    kept.insert(win.name.as_str());
                }
            }
        }
    }
    Resolved {
        hidden: wins
            .iter()
            .filter(|w| !kept.contains(w.name.as_str()))
            .map(|w| w.name.clone())
            .collect(),
        rects,
        mode: DisplayMode::Essentials,
    }
}

fn display_key(store: &Layout, term: (u16, u16), limits: Thresholds) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    term.hash(&mut h);
    limits.hash(&mut h);
    store.terminal_width.hash(&mut h);
    store.terminal_height.hash(&mut h);
    for def in &store.windows {
        let base = def.base();
        let p = &base.placement;
        base.name.hash(&mut h);
        def.widget_type().hash(&mut h);
        (p.visibility == WindowVisibility::Shown).hash(&mut h);
        (p.col.get(), p.row.get(), p.cols.get(), p.rows.get()).hash(&mut h);
        (p.min_cols, p.max_cols, p.min_rows, p.max_rows).hash(&mut h);
        p.resize.scale_cols.hash(&mut h);
        p.resize.scale_rows.hash(&mut h);
        p.resize.pin.hash(&mut h);
        p.resize.attach_to.hash(&mut h);
    }
    h.finish()
}

fn rect_of(pos: &WindowPosition) -> Rect {
    (pos.x.get(), pos.y.get(), pos.width.get(), pos.height.get())
}

fn position_of(rect: Rect) -> WindowPosition {
    WindowPosition {
        x: Col::new(rect.0),
        y: Row::new(rect.1),
        width: Width::new(rect.2),
        height: Height::new(rect.3),
    }
}

// ---------------------------------------------------------------------------
// AppCore glue
// ---------------------------------------------------------------------------

impl AppCore {
    /// Make `ui_state` window positions match the store resolved to a
    /// `width` x `height` terminal. Cheap to call every frame: the resolve
    /// only reruns when the store or the size changed, and otherwise this
    /// just re-asserts the cached rects (other code paths copy raw store
    /// cells into `ui_state`).
    pub fn resolve_display(&mut self, width: u16, height: u16) {
        if width == 0 || height == 0 {
            return;
        }
        // A layout with no recorded design size was authored "here".
        if self.layout.terminal_width.is_none() || self.layout.terminal_height.is_none() {
            self.layout.terminal_width = Some(width);
            self.layout.terminal_height = Some(height);
        }

        let limits = Thresholds {
            story_only_rows: self.config.ui.resize_story_only_rows,
            narrow_cols: self.config.ui.resize_narrow_cols,
        };
        let key = display_key(&self.layout, (width, height), limits);
        if self.display.key != Some(key) {
            let resolved = resolve_layout_with(&self.layout, (width, height), limits);
            let was = self.display.mode;

            // Bring back anything that was hidden for space and no longer is.
            let still_hidden: HashSet<&String> = resolved.hidden.iter().collect();
            for name in std::mem::take(&mut self.display.hidden) {
                if !still_hidden.contains(&name) {
                    if let Some(window) = self.ui_state.windows.get_mut(&name) {
                        window.visible = true;
                    }
                }
            }

            self.display.rects = resolved.rects.into_iter().collect();
            self.display.hidden = resolved.hidden;
            self.display.mode = resolved.mode;
            self.display.size = Some((width, height));
            self.display.key = Some(key);
            self.needs_render = true;

            if was != resolved.mode {
                match resolved.mode {
                    DisplayMode::Essentials => self.add_system_message(
                        "Terminal too small for this layout - showing the story window and command line only",
                    ),
                    DisplayMode::Narrow => self.add_system_message(
                        "Narrow terminal - side panels hidden",
                    ),
                    DisplayMode::Normal => {
                        self.display.warned_essentials_edit = false;
                        self.add_system_message("Full layout restored");
                    }
                }
            }
        }

        // A mouse drag owns the dragged window's rect until it is released.
        if self.ui_state.mouse_drag.is_some() {
            return;
        }
        for (name, rect) in &self.display.rects {
            if let Some(window) = self.ui_state.windows.get_mut(name) {
                if rect_of(&window.position) != *rect {
                    window.position = position_of(*rect);
                    self.needs_render = true;
                }
            }
        }
        for name in &self.display.hidden {
            if let Some(window) = self.ui_state.windows.get_mut(name) {
                if window.visible {
                    window.visible = false;
                    self.needs_render = true;
                }
            }
        }
    }

    /// Force the next `resolve_display` to recompute.
    pub fn invalidate_display(&mut self) {
        self.display.key = None;
    }

    pub fn display_mode(&self) -> DisplayMode {
        self.display.mode
    }

    /// True when the screen shows a reduced arrangement (narrow or
    /// story-only) rather than the layout itself. Saves check this so a
    /// fallback arrangement is never written as the layout.
    pub fn display_is_reduced(&self) -> bool {
        self.display.size.is_some() && self.display.mode != DisplayMode::Normal
    }

    /// A copy of a window's definition for the window editor, with its
    /// geometry as currently shown on screen (which differs from the stored
    /// cells when the terminal is not at the layout's design size).
    pub fn def_for_editing(&self, name: &str) -> Option<WindowDef> {
        let mut def = self.layout.windows.iter().find(|w| w.name() == name)?.clone();
        if self.display.size.is_some() && self.display.mode == DisplayMode::Normal {
            if let Some(&(x, y, w, h)) = self.display.rects.get(name) {
                let p = &mut def.base_mut().placement;
                p.col = Col::new(x);
                p.row = Row::new(y);
                p.cols = Width::new(w);
                p.rows = Height::new(h);
            }
        }
        Some(def)
    }

    /// Call on a definition coming back from the window editor, before it
    /// is written to the layout. If its geometry is still what is on screen
    /// the stored cells are kept (no edit happened); if it changed, the
    /// store is first rebased to the screen so the new cells mean what the
    /// user saw ("save what you see").
    pub fn prepare_edited_def(&mut self, def: &mut WindowDef, is_new: bool) {
        let Some(term) = self.display.size else {
            return;
        };
        if self.display.mode != DisplayMode::Normal {
            return;
        }
        let design = (
            self.layout.terminal_width.unwrap_or(term.0),
            self.layout.terminal_height.unwrap_or(term.1),
        );
        if design == term {
            return;
        }
        let name = def.name().to_string();
        let edited = {
            let p = &def.base().placement;
            (p.col.get(), p.row.get(), p.cols.get(), p.rows.get())
        };
        let untouched = !is_new && self.display.rects.get(&name) == Some(&edited);
        if untouched {
            if let Some(stored) = self.layout.windows.iter().find(|w| w.name() == name) {
                let (col, row, cols, rows) = {
                    let p = &stored.base().placement;
                    (p.col, p.row, p.cols, p.rows)
                };
                let p = &mut def.base_mut().placement;
                p.col = col;
                p.row = row;
                p.cols = cols;
                p.rows = rows;
            }
        } else {
            self.rebase_store_to_display();
        }
    }

    /// "Save what you see": before a geometry edit is written to the store,
    /// make the store equal to what is on screen and adopt the current
    /// terminal size as the design size. After this, on-screen cells and
    /// stored cells are the same thing, so the edit can be written directly.
    ///
    /// Returns `false` when the edit must not be saved (narrow or story-only
    /// mode: the screen shows a fallback, not the layout).
    pub fn rebase_store_to_display(&mut self) -> bool {
        let Some((tw, th)) = self.display.size else {
            return true; // resolver not in use (GUI / web / headless)
        };
        if self.display.mode != DisplayMode::Normal {
            if !self.display.warned_essentials_edit {
                self.display.warned_essentials_edit = true;
                self.add_system_message(
                    "Window changes are not saved while the terminal is too small for the layout",
                );
            }
            self.display.key = None; // snap back on the next frame
            return false;
        }
        let dw = self.layout.terminal_width.unwrap_or(tw);
        let dh = self.layout.terminal_height.unwrap_or(th);
        if (dw, dh) == (tw, th) {
            return true;
        }

        for def in &mut self.layout.windows {
            let name = def.name().to_string();
            let shown = def.base().placement.visibility == WindowVisibility::Shown;
            let p = &mut def.base_mut().placement;
            let rect = if shown {
                self.ui_state
                    .windows
                    .get(&name)
                    .map(|w| rect_of(&w.position))
                    .or_else(|| self.display.rects.get(&name).copied())
            } else {
                None
            };
            let rect = rect.unwrap_or_else(|| {
                // Not on screen: carry its position over proportionally so it
                // lands somewhere sensible when it is shown again.
                let scale = |v: u16, from: u16, to: u16| -> i32 {
                    if from == 0 {
                        v as i32
                    } else {
                        ((v as f64) * (to as f64) / (from as f64)).round() as i32
                    }
                };
                clamp_rect(
                    scale(p.col.get(), dw, tw),
                    scale(p.row.get(), dh, th),
                    p.cols.get() as i32,
                    p.rows.get() as i32,
                    (tw, th),
                )
            });
            p.col = Col::new(rect.0);
            p.row = Row::new(rect.1);
            p.cols = Width::new(rect.2);
            p.rows = Height::new(rect.3);
        }
        self.layout.terminal_width = Some(tw);
        self.layout.terminal_height = Some(th);
        self.display.key = None;
        tracing::info!(
            "Layout design size rebased {}x{} -> {}x{} (edit at a non-design size)",
            dw,
            dh,
            tw,
            th
        );
        true
    }
}

#[cfg(test)]
mod tests;
