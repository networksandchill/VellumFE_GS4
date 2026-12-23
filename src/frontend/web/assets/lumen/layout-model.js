/**
 * Lumen's window layout as plain data. No DOM.
 *
 * A layout is four zones of docks. A dock is a group of tabs; a tab is a
 * panel id ("map", "character", "stream:thoughts"). Invariants, restored by
 * `normalizeLayout` and kept by every operation:
 * - a panel is open in at most one dock;
 * - a dock is never empty, and its active tab is one of its tabs;
 * - the story is always open, in the center zone.
 * Every operation returns a new layout, or the same object when nothing changed.
 *
 * Phones have one tab strip instead: `{ tabs, active }`, described below.
 */

export const STORY = "stream:main";
export const ZONES = Object.freeze(["left", "top", "center", "right"]);
export const LAYOUT_VERSION = 1;
/** In pixels; the console (compass, vitals, command line) in percent. */
const SIZE_LIMITS = Object.freeze({ left: [200, 460], right: [240, 640], top: [90, 460], console: [75, 240] });

export function defaultLayout() {
  return {
    v: LAYOUT_VERSION,
    zones: {
      left: [
        dock("d1", ["character"], 1.15),
        dock("d2", ["effects", "injuries"], 1),
        dock("d3", ["inventory", "tasks", "spells"], 0.8),
      ],
      top: [dock("d4", ["room", "foes"], 1.9), dock("d5", ["actions"], 1)],
      center: [dock("d6", [STORY], 1)],
      right: [
        dock("d7", ["stream:thoughts", "stream:announcements"], 1),
        dock("d8", ["stream:speech", "stream:death", "stream:logons"], 0.8),
        dock("d9", ["map"], 1.2),
      ],
    },
    sizes: { left: 268, right: 340, top: 212, console: 100 },
    collapsed: [],
    nextId: 10,
  };
}

function dock(id, tabs, weight = 1) {
  return { id, tabs, active: tabs[0], weight };
}

const clone = (layout) => structuredClone(layout);
const isPanelId = (value) => typeof value === "string" && /^[a-z]+(:[\w-]+)?$/i.test(value);

export function allDocks(layout) {
  return ZONES.flatMap((zone) => layout.zones[zone].map((entry) => ({ zone, dock: entry })));
}

export function findPanel(layout, panel) {
  return allDocks(layout).find((entry) => entry.dock.tabs.includes(panel)) || null;
}

export function findDock(layout, id) {
  return allDocks(layout).find((entry) => entry.dock.id === id) || null;
}

/** Repair a stored layout. Unusable input yields the default. */
export function normalizeLayout(raw) {
  const base = defaultLayout();
  if (!raw || typeof raw !== "object" || raw.v !== LAYOUT_VERSION || !raw.zones) return base;
  const seen = new Set();
  const ids = new Set();
  let nextId = Number.isSafeInteger(raw.nextId) && raw.nextId > 0 ? raw.nextId : 1;
  const zones = {};
  for (const zone of ZONES) {
    zones[zone] = [];
    for (const entry of Array.isArray(raw.zones[zone]) ? raw.zones[zone] : []) {
      const tabs = (Array.isArray(entry?.tabs) ? entry.tabs : []).filter((panel) => {
        if (!isPanelId(panel) || seen.has(panel)) return false;
        if (panel === STORY && zone !== "center") return false;
        seen.add(panel);
        return true;
      });
      if (!tabs.length) continue;
      let id = typeof entry.id === "string" && !ids.has(entry.id) ? entry.id : null;
      while (!id || ids.has(id)) id = `d${nextId++}`;
      ids.add(id);
      zones[zone].push({
        id,
        tabs,
        active: tabs.includes(entry.active) ? entry.active : tabs[0],
        weight: clampNumber(entry.weight, 0.15, 10, 1),
      });
    }
  }
  if (!seen.has(STORY)) {
    if (zones.center.length) zones.center[0].tabs.unshift(STORY);
    else {
      let id;
      do id = `d${nextId++}`; while (ids.has(id));
      zones.center.push(dock(id, [STORY]));
    }
  }
  const sizes = {};
  for (const [zone, [min, max]] of Object.entries(SIZE_LIMITS)) {
    sizes[zone] = clampNumber(raw.sizes?.[zone], min, max, base.sizes[zone]);
  }
  return {
    v: LAYOUT_VERSION,
    zones,
    sizes,
    collapsed: (Array.isArray(raw.collapsed) ? raw.collapsed : [])
      .filter((zone) => zone in SIZE_LIMITS),
    nextId,
  };
}

function clampNumber(value, min, max, fallback) {
  return typeof value === "number" && Number.isFinite(value)
    ? Math.min(max, Math.max(min, value))
    : fallback;
}

export function activate(layout, panel) {
  const found = findPanel(layout, panel);
  if (!found || found.dock.active === panel) return layout;
  const next = clone(layout);
  findPanel(next, panel).dock.active = panel;
  return next;
}

function detach(layout, panel) {
  for (const zone of ZONES) {
    const docks = layout.zones[zone];
    const at = docks.findIndex((entry) => entry.tabs.includes(panel));
    if (at < 0) continue;
    const entry = docks[at];
    const index = entry.tabs.indexOf(panel);
    entry.tabs.splice(index, 1);
    if (!entry.tabs.length) docks.splice(at, 1);
    else if (entry.active === panel) entry.active = entry.tabs[Math.min(index, entry.tabs.length - 1)];
    return;
  }
}

/** Close a tab. The story cannot be closed. */
export function closePanel(layout, panel) {
  if (panel === STORY || !findPanel(layout, panel)) return layout;
  const next = clone(layout);
  detach(next, panel);
  return next;
}

/** Open a panel in a dock (moving it if it is open elsewhere) and show it. */
export function openInDock(layout, panel, dockId, index = Infinity) {
  const target = findDock(layout, dockId);
  if (!target || !isPanelId(panel)) return layout;
  if (panel === STORY && target.zone !== "center") return layout;
  if (target.dock.tabs.length === 1 && target.dock.tabs[0] === panel) return layout;
  const next = clone(layout);
  const from = target.dock.tabs.indexOf(panel);
  const insertAt = from >= 0 && from < index ? index - 1 : index;
  detach(next, panel);
  const { dock: entry } = findDock(next, dockId);
  entry.tabs.splice(Math.max(0, Math.min(insertAt, entry.tabs.length)), 0, panel);
  entry.active = panel;
  return next;
}

/** Open a panel in a new dock of its own at a position in a zone. */
export function openInZone(layout, panel, zone, position = Infinity) {
  if (!ZONES.includes(zone) || !isPanelId(panel)) return layout;
  if (panel === STORY && zone !== "center") return layout;
  const found = findPanel(layout, panel);
  const alone = found && found.dock.tabs.length === 1;
  if (alone && found.zone === zone && layout.zones[zone].length === 1) return layout;
  const next = clone(layout);
  if (alone && found.zone === zone) {
    const from = next.zones[zone].findIndex((entry) => entry.id === found.dock.id);
    if (from < position) position -= 1;
  }
  detach(next, panel);
  const docks = next.zones[zone];
  const weight = docks.length
    ? docks.reduce((sum, entry) => sum + entry.weight, 0) / docks.length
    : 1;
  docks.splice(Math.max(0, Math.min(position, docks.length)), 0, dock(`d${next.nextId++}`, [panel], weight));
  next.collapsed = next.collapsed.filter((entry) => entry !== zone);
  return next;
}

/** Show a panel wherever it is; open it in a sensible zone if it is closed. */
export function reveal(layout, panel) {
  const found = findPanel(layout, panel);
  if (!found) {
    const right = layout.zones.right;
    const mate = panel.startsWith("stream:")
      ? right.find((entry) => entry.tabs.some((tab) => tab.startsWith("stream:")))
      : null;
    return mate ? openInDock(layout, panel, mate.id) : openInZone(layout, panel, "right");
  }
  let next = activate(layout, panel);
  if (next.collapsed.includes(found.zone)) next = toggleZone(next, found.zone);
  return next;
}

/** Set the relative sizes of two neighbouring docks; their sum is preserved. */
export function resizeDocks(layout, zone, index, fraction) {
  const docks = layout.zones[zone];
  if (!docks?.[index] || !docks[index + 1]) return layout;
  const next = clone(layout);
  const [a, b] = [next.zones[zone][index], next.zones[zone][index + 1]];
  const total = a.weight + b.weight;
  const share = Math.min(0.92, Math.max(0.08, fraction));
  a.weight = total * share;
  b.weight = total * (1 - share);
  return next;
}

export function resizeZone(layout, zone, size) {
  const limits = SIZE_LIMITS[zone];
  if (!limits || !Number.isFinite(size)) return layout;
  const clamped = Math.round(Math.min(limits[1], Math.max(limits[0], size)));
  if (clamped === layout.sizes[zone]) return layout;
  return { ...layout, sizes: { ...layout.sizes, [zone]: clamped } };
}

export function toggleZone(layout, zone) {
  if (!(zone in SIZE_LIMITS)) return layout;
  const collapsed = layout.collapsed.includes(zone)
    ? layout.collapsed.filter((entry) => entry !== zone)
    : [...layout.collapsed, zone];
  return { ...layout, collapsed };
}

/** Take another browser's layout, but keep the tabs this one is looking at. */
export function keepActive(next, current) {
  const result = clone(next);
  for (const { dock: entry } of allDocks(current)) {
    const found = findPanel(result, entry.active);
    if (found && found.dock.tabs.includes(entry.active)) found.dock.active = entry.active;
  }
  return result;
}

// ---- The phone's tab strip ---------------------------------------------------

export const PHONE_TABS = Object.freeze([STORY, "stream:thoughts", "stream:speech", "room", "map"]);

/** The configured tabs: valid, unique, story first unless placed elsewhere. */
export function normalizePhoneTabs(raw) {
  const tabs = [...new Set((Array.isArray(raw) ? raw : PHONE_TABS).filter(isPanelId))];
  if (!tabs.includes(STORY)) tabs.unshift(STORY);
  return tabs;
}

export function phoneOpen(strip, panel) {
  if (!isPanelId(panel) || strip.active === panel) return strip;
  return { tabs: strip.tabs.includes(panel) ? strip.tabs : [...strip.tabs, panel], active: panel };
}

export function phoneClose(strip, panel) {
  const at = strip.tabs.indexOf(panel);
  if (panel === STORY || at < 0) return strip;
  const tabs = strip.tabs.filter((tab) => tab !== panel);
  return { tabs, active: strip.active === panel ? tabs[Math.min(at, tabs.length - 1)] : strip.active };
}
