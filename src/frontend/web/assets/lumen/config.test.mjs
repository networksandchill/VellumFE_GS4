import assert from "node:assert/strict";
import test from "node:test";
import { actionsToRestore, makeBackup, readBackup } from "./backup.js";
import { SharedConfig, joinPatches, mergePatch, patchBetween } from "./config.js";
import { detectDevice } from "./device.js";
import { normalizePrefs } from "./prefs.js";
import { defaultPlace, resolveButtons, savedForm, spread, toggleButton } from "./quick.js";

test("patches merge, delete and combine", () => {
  const start = { mobile: { size: 18, fade: 1 }, tabs: [1, 2] };
  assert.deepEqual(mergePatch(start, { mobile: { size: 20, fade: null }, tabs: [3] }), { mobile: { size: 20 }, tabs: [3] });
  assert.equal(start.mobile.size, 18);
  const [a, b] = [{ mobile: { size: 20 } }, { mobile: { fade: null }, wall: { room: false } }];
  assert.deepEqual(mergePatch(start, joinPatches(a, b)), mergePatch(mergePatch(start, a), b));
});

test("a change survives an announcement and a failed save", async () => {
  let fail = true;
  const sent = [];
  const config = new SharedConfig(async (type, data) => {
    if (type === "lumen_config_get") return { global: { desktop: { size: 17 } }, character: {} };
    if (fail) throw new Error("offline");
    sent.push(data);
    return { global: { desktop: { size: 17 }, mobile: { size: 22 } }, character: {} };
  });
  await config.load();
  config.patch("global", { mobile: { size: 21 } });
  await config.flush();
  config.patch("global", { mobile: { size: 22 } });
  config.receive({ global: { desktop: { size: 15 } }, character: {} });
  assert.deepEqual(config.get("global"), { desktop: { size: 15 }, mobile: { size: 22 } });
  fail = false;
  await config.flush();
  clearTimeout(config.timer);
  assert.deepEqual(sent, [{ scope: "global", patch: { mobile: { size: 22 } } }]);
  assert.equal(config.waiting.global, null);
});

test("phones are detected; tablets and desktops are not", () => {
  const iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 20_0 like Mac OS X)";
  assert.equal(detectDevice({ userAgent: iphone }), "mobile");
  assert.equal(detectDevice({ userAgent: "Mozilla/5.0 (Linux; Android 16; Pixel) Mobile Safari" }), "mobile");
  assert.equal(detectDevice({ userAgent: "Mozilla/5.0 (Linux; Android 16; Tablet) Safari", coarse: true, shortSide: 800 }), "desktop");
  assert.equal(detectDevice({ userAgent: "Macintosh", shortSide: 500 }), "desktop");
  assert.equal(detectDevice({ userAgent: iphone, search: "?device=desktop" }), "desktop");
});

test("phone and desktop text sizes are separate", () => {
  const prefs = normalizePrefs({ desktop: { size: 15 }, mobile: { size: 99, buttonSize: "huge" } });
  assert.deepEqual([prefs.desktop.size, prefs.mobile.size, prefs.mobile.buttonSize], [15, 28, "medium"]);
});

test("wound markers are circles unless a known style is chosen", () => {
  const markers = (woundMarkers) => normalizePrefs({ appearance: { woundMarkers } }).appearance.woundMarkers;
  assert.deepEqual([undefined, "visceral", "gone"].map(markers), ["classic", "visceral", "classic"]);
});

test("quick buttons follow the actions that exist", () => {
  const button = (label) => ({ id: label, label, command: label });
  const macros = { groups: [{ name: "Basics", buttons: [button("Look"), button("Health")] }], floating: [button("Flee")] };
  assert.deepEqual(resolveButtons(undefined, macros).map((entry) => entry.label), ["Flee"]);
  assert.deepEqual(resolveButtons(undefined, { ...macros, floating: [] }).map((entry) => entry.label), ["Look", "Health"]);
  assert.deepEqual(resolveButtons([{ group: "Basics", label: "Gone" }], macros), []);
  let list = toggleButton([], { group: "Basics", label: "Look" });
  list = toggleButton(list, { group: "Basics", label: "Health" });
  assert.deepEqual([list[1].x, list[1].y], [defaultPlace(1).x, defaultPlace(1).y]);
  assert.deepEqual(resolveButtons(savedForm(list), macros).map((entry) => entry.label), ["Look", "Health"]);
  assert.deepEqual(toggleButton(list, { group: "Basics", label: "Look" }).map((entry) => entry.label), ["Health"]);
});

test("buttons step aside on a short screen and stay on it", () => {
  const column = [0, 1, 2, 3].map(defaultPlace);
  const tall = spread(column, 360, 600, 58);
  assert.ok(tall.every(({ left }) => left === 302), "untouched when there is room");
  const flat = spread(column, 820, 180, 58);
  for (const [i, a] of flat.entries()) {
    assert.ok(a.left >= 0 && a.left <= 762 && a.top >= 0 && a.top <= 122);
    for (const b of flat.slice(i + 1)) assert.ok(Math.abs(a.left - b.left) >= 58 || Math.abs(a.top - b.top) >= 58);
  }
});

test("colours are the theme's until chosen, and only Custom recolours it", () => {
  const { desktop } = normalizePrefs({ desktop: {
    theme: "custom", customBase: "nope", colorLink: "#12ab34", colorText: "red", storyColor: "#101010", storyOpacity: 140,
  } });
  assert.equal(desktop.theme, "custom");
  assert.equal(desktop.customBase, "sapphire");
  assert.deepEqual([desktop.colorLink, desktop.colorText, desktop.storyColor], ["#12ab34", "", "#101010"]);
  assert.equal(desktop.storyOpacity, 100);
  assert.equal(normalizePrefs({ desktop: { theme: "gone" } }).desktop.theme, "sapphire");
});

test("phones and desktops part from the look they shared", () => {
  const shared = { appearance: { theme: "ember", storyColor: "#101010" } };
  const before = normalizePrefs(shared);
  assert.deepEqual([before.desktop.theme, before.mobile.theme, before.mobile.storyColor], ["ember", "ember", "#101010"]);
  const after = normalizePrefs({ ...shared, desktop: { theme: "terminal", storyColor: "" } });
  assert.deepEqual([after.desktop.theme, after.desktop.storyColor, after.mobile.theme, after.mobile.storyColor], ["terminal", "", "ember", "#101010"]);
});

test("nothing is saved before the host has said whose settings they are", async () => {
  const sent = [];
  let name = null;
  const config = new SharedConfig(async (type, data) => {
    if (type === "lumen_config_put") sent.push(data);
    return { global: {}, character: name ? { layout: "mine" } : {}, character_name: name };
  });
  config.patch("global", { a: 1 });
  await config.load();
  assert.equal(config.isFor("Irim"), false);
  config.patch("character", { layout: "default" });
  await config.flush();
  assert.deepEqual(sent, []);
  name = "Irim";
  await config.load();
  assert.equal(config.isFor("irim"), true);
  assert.equal(config.get("character").layout, "mine");
  config.patch("character", { layout: "new" });
  await config.flush();
  clearTimeout(config.timer);
  assert.deepEqual(sent.map(({ patch }) => patch), [{ layout: "new" }]);
});

test("a backup comes back whole", () => {
  const button = (label, extra = {}) => ({ id: label, label, command: label, editable: true, ...extra });
  const macros = { groups: [{ name: "A", buttons: [button("one", { icon: "g:dragon" }), button("two")] }], floating: [] };
  const docs = { global: { desktop: { theme: "terminal", size: 15 } }, character: { doll: { style: "x" }, layout: { v: 1, zones: { left: [1] } } } };
  const text = JSON.stringify(makeBackup({ config: { characterName: "Irim", get: (scope) => docs[scope] }, macros, layout: docs.character.layout }));
  const file = readBackup(text);
  const lost = { desktop: { theme: "ember", numpad: 1 }, junk: true };
  assert.deepEqual(mergePatch(lost, patchBetween(lost, file.everyone)), docs.global);
  assert.deepEqual(mergePatch({}, patchBetween({}, file.own)), docs.character);
  assert.deepEqual(patchBetween(docs.global, file.everyone), {});
  assert.deepEqual(actionsToRestore(file.actions, macros), []);
  const [changed, missing] = actionsToRestore(file.actions, { groups: [{ name: "A", buttons: [button("one")] }] });
  assert.deepEqual([changed.icon, changed.original, missing.label, missing.original], ["g:dragon", { group: "A", label: "one" }, "two", null]);
  for (const bad of ["{", "[]", "{}", '{"app":"vellum-lumen","version":9}', '{"app":"vellum-lumen","version":1,"own":[]}']) assert.throws(() => readBackup(bad), bad);
});

test("a window's own font and size are kept per device and can be dropped", () => {
  const prefs = normalizePrefs({ desktop: { windows: { foes: { font: "mono", size: 99 }, room: { font: "gone" }, "stream:speech": { size: 12 } } } });
  assert.deepEqual(prefs.desktop.windows, { foes: { font: "mono", size: 28 }, "stream:speech": { size: 12 } });
  assert.deepEqual(prefs.mobile.windows, {});
  assert.equal(prefs.appearance.terminalFont, "proto");
  // Dropping one is a patch of nulls, which must survive the trip to the host.
  const saved = mergePatch({ desktop: prefs.desktop }, { desktop: { windows: { foes: { font: null, size: null } } } });
  assert.deepEqual(normalizePrefs(saved).desktop.windows, { "stream:speech": { size: 12 } });
});

test("the effects order holds every kind once", () => {
  const order = (effectsOrder) => normalizePrefs({ appearance: { effectsOrder } }).appearance.effectsOrder;
  assert.deepEqual(order(["Cooldowns", "nope", "Buffs", "Buffs"]), ["Cooldowns", "Buffs", "ActiveSpells", "Debuffs"]);
  assert.deepEqual(order({}), ["ActiveSpells", "Buffs", "Debuffs", "Cooldowns"]);
});
