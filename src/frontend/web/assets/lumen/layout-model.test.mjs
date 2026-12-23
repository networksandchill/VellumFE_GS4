import assert from "node:assert/strict";
import test from "node:test";
import * as m from "./layout-model.js";

const tabsOf = (layout) => m.allDocks(layout).flatMap(({ dock }) => dock.tabs);

function check(layout) {
  const tabs = tabsOf(layout);
  assert.equal(new Set(tabs).size, tabs.length, "a panel is open twice");
  const ids = m.allDocks(layout).map(({ dock }) => dock.id);
  assert.equal(new Set(ids).size, ids.length, "dock ids collide");
  for (const { dock } of m.allDocks(layout)) assert.ok(dock.tabs.includes(dock.active));
  assert.equal(m.findPanel(layout, m.STORY).zone, "center");
}

test("the default layout is valid and survives a JSON round trip", () => {
  const layout = m.defaultLayout();
  check(layout);
  assert.deepEqual(m.normalizeLayout(JSON.parse(JSON.stringify(layout))), layout);
});

test("damaged layouts are repaired, unusable ones replaced", () => {
  for (const junk of [null, 3, {}, { v: 99, zones: {} }]) {
    assert.deepEqual(m.normalizeLayout(junk), m.defaultLayout());
  }
  const repaired = m.normalizeLayout({
    v: 1,
    zones: {
      left: [{ id: "a", tabs: ["map", "map", "<b>", m.STORY], active: "nope", weight: NaN }, { id: "a", tabs: ["room"] }],
      right: [{ tabs: [] }],
    },
    sizes: { left: 99999 },
  });
  check(repaired);
  assert.deepEqual(repaired.zones.left.map((d) => d.tabs), [["map"], ["room"]]);
  assert.equal(repaired.zones.right.length, 0);
  assert.equal(repaired.sizes.left, 460);
});

test("closing the last tab removes the dock; the story stays", () => {
  let layout = m.closePanel(m.defaultLayout(), "map");
  check(layout);
  assert.equal(layout.zones.right.length, 2);
  assert.equal(m.closePanel(layout, m.STORY), layout);
  assert.equal(m.closePanel(layout, "map"), layout);
});

test("closing the active tab activates a neighbour", () => {
  let layout = m.activate(m.defaultLayout(), "stream:logons");
  layout = m.closePanel(layout, "stream:logons");
  assert.equal(m.findPanel(layout, "stream:death").dock.active, "stream:death");
});

test("moving a tab never duplicates it and lands where asked", () => {
  let layout = m.openInDock(m.defaultLayout(), "map", "d7", 1);
  check(layout);
  assert.deepEqual(m.findDock(layout, "d7").dock.tabs, ["stream:thoughts", "map", "stream:announcements"]);
  layout = m.openInDock(layout, "stream:thoughts", "d7", 3);
  assert.deepEqual(m.findDock(layout, "d7").dock.tabs, ["map", "stream:announcements", "stream:thoughts"]);
  assert.equal(m.openInDock(layout, m.STORY, "d7"), layout);
  assert.equal(m.openInDock(layout, "map", "missing"), layout);
});

test("a panel can split into its own dock and reorder within a zone", () => {
  let layout = m.openInZone(m.defaultLayout(), "tasks", "right", 0);
  check(layout);
  assert.deepEqual(layout.zones.right[0].tabs, ["tasks"]);
  layout = m.openInZone(layout, "tasks", "right", 2);
  assert.deepEqual(layout.zones.right.map((d) => d.tabs[0]), ["stream:thoughts", "tasks", "stream:speech", "map"]);
  check(layout);
});

test("reveal opens closed panels, activates open ones and uncollapses", () => {
  let layout = m.reveal(m.defaultLayout(), "stream:familiar");
  assert.equal(m.findPanel(layout, "stream:familiar").zone, "right");
  layout = m.toggleZone(layout, "left");
  layout = m.reveal(layout, "injuries");
  assert.deepEqual(layout.collapsed, []);
  assert.equal(m.findPanel(layout, "injuries").dock.active, "injuries");
  check(layout);
});

test("resizing preserves the pair's total and clamps zones", () => {
  const layout = m.defaultLayout();
  const next = m.resizeDocks(layout, "right", 0, 2);
  const sum = (l) => l.zones.right[0].weight + l.zones.right[1].weight;
  assert.ok(Math.abs(sum(next) - sum(layout)) < 1e-9);
  assert.ok(next.zones.right[1].weight > 0);
  assert.equal(m.resizeZone(layout, "right", 5).sizes.right, 240);
  assert.equal(m.resizeDocks(layout, "right", 9, 0.5), layout);
});

test("phone tabs open, close and always keep the story", () => {
  assert.deepEqual(m.normalizePhoneTabs(["map", "map", 7, "../x"]), [m.STORY, "map"]);
  assert.deepEqual(m.normalizePhoneTabs(null), [...m.PHONE_TABS]);
  let strip = { tabs: m.normalizePhoneTabs(null), active: m.STORY };
  strip = m.phoneOpen(strip, "inventory");
  assert.equal(strip.active, "inventory");
  strip = m.phoneClose(strip, "inventory");
  assert.ok(strip.tabs.includes(strip.active) && !strip.tabs.includes("inventory"));
  assert.equal(m.phoneClose(strip, m.STORY), strip);
});

test("another browser's layout arrives without switching tabs here", () => {
  const here = m.activate(m.defaultLayout(), "injuries");
  const there = m.closePanel(m.defaultLayout(), "tasks");
  const merged = m.keepActive(there, here);
  assert.equal(m.findPanel(merged, "injuries").dock.active, "injuries");
  assert.equal(m.findPanel(merged, "tasks"), null);
});

test("the console's size is kept within limits and starts at the usual one", () => {
  const { sizes, ...rest } = m.defaultLayout();
  const { console: size, ...older } = sizes;
  assert.equal(size, 100);
  assert.equal(m.normalizeLayout({ ...rest, sizes: older }).sizes.console, 100);
  assert.equal(m.resizeZone(m.defaultLayout(), "console", 999).sizes.console, 240);
  assert.equal(m.resizeZone(m.defaultLayout(), "console", 1).sizes.console, 75);
});
