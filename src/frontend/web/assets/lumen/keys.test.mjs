import assert from "node:assert/strict";
import test from "node:test";
import { withoutMinorScars } from "./figure.js";
import { GLYPH_GROUPS } from "./glyphs.js";
import { buttonIcon, iconChoices, iconMarkup } from "./icons.js";
import { KEY_COMMANDS, boundTo, eventKey, showKey, whyNot } from "./keys.js";
import { percentOfCap } from "./panels.js";
import { normalizePrefs } from "./prefs.js";

const held = (key, code, mods = {}) => ({ key, code, ...mods });

test("the sides have keys of their own, on Mac and Linux alike", () => {
  const { keys, keyCommands } = normalizePrefs(null).appearance;
  const press = (event) => boundTo(eventKey(event), { keys, keyCommands })?.id;
  assert.equal(press(held("“", "BracketLeft", { altKey: true })), "left");
  assert.equal(press(held("[", "BracketLeft", { altKey: true })), "left");
  assert.equal(press(held("]", "BracketRight", { altKey: true })), "right");
  assert.equal(press(held("[", "BracketLeft")), undefined);
  for (const { key } of KEY_COMMANDS) if (key) assert.equal(whyNot(key), "", key);
});

test("Option and Shift don't hide which key was pressed", () => {
  assert.equal(eventKey(held("˙", "KeyH", { altKey: true })), "alt+h");
  assert.equal(eventKey(held("!", "Digit1", { ctrlKey: true, shiftKey: true })), "ctrl+shift+1");
  assert.equal(eventKey(held("h", "KeyD", { altKey: true })), "alt+h", "other layouts go by the letter");
});

test("keys the system owns are refused", () => {
  for (const key of ["meta+shift+4", "meta+space", "meta+h", "meta+l", "shift+meta+x", "ctrl+up", "ctrl+f2", "alt+f2", "ctrl+alt+t",
    "ctrl+alt+delete", "ctrl+alt+f3", "alt+e", "ctrl+q", "ctrl+shift+u", "ctrl+c", "ctrl+w", "f11", "f3", "ctrl+k", "h", "up"]) {
    assert.notEqual(whyNot(key), "", key);
  }
  for (const key of ["f2", "f4", "f8", "alt+q", "alt+[", "ctrl+shift+h", "ctrl+g", "num_plus", "alt+shift+s"]) assert.equal(whyNot(key), "", key);
});

test("saved keys: none, changed, broken and doubled", () => {
  const { keys, keyCommands } = normalizePrefs({ appearance: {
    keys: { left: "", right: "F2", top: "nonsense+", gone: "f4" },
    keyCommands: [{ key: "f8", command: " stance defensive " }, { key: "f8", command: "again" }, { key: "f9" }, null, { key: "ctrl+c", command: "no" }],
  } }).appearance;
  assert.deepEqual(keys, { left: "", right: "f2" });
  assert.deepEqual(keyCommands, [{ key: "f8", command: "stance defensive" }]);
  assert.equal(boundTo("alt+[", { keys, keyCommands }), null);
  assert.equal(boundTo("f2", { keys, keyCommands }).id, "right");
  assert.equal(boundTo("f8", { keys, keyCommands }).command, "stance defensive");
  assert.equal(boundTo("", { keys, keyCommands }), null);
});

test("keys are written the way the computer writes them", () => {
  assert.equal(showKey("alt+[", true), "⌥[");
  assert.equal(showKey("ctrl+shift+num_plus", false), "Ctrl+Shift+Num +");
});

test("an action's own icon wins, and a lost one falls back to a guess", () => {
  assert.equal(buttonIcon({ icon: "g:dragon", label: "Look" }), "g:dragon");
  assert.equal(buttonIcon({ icon: "g:gone", label: "Look" }), "eye");
  assert.equal(buttonIcon({ icon: "constructor", label: "Look" }), "eye");
  const ids = iconChoices().flatMap(({ icons }) => icons.map(({ id }) => id));
  assert.equal(new Set(ids).size, ids.length);
  for (const id of ids) assert.ok(iconMarkup(id), id);
  for (const group of Object.values(GLYPH_GROUPS)) for (const [id, path] of Object.entries(group)) assert.match(path, /^M[\d MLHVQCTSZ.-]+$/, id);
});

test("only rank 1 scars are hidden", () => {
  assert.deepEqual(withoutMinorScars({ head: 1, neck: 4, chest: 5, back: 3 }), { head: 1, chest: 5, back: 3 });
});

test("percent of the cap never rounds up to capped", () => {
  assert.deepEqual([7572499, 7572500, 3786250, 29381828, 0].map(percentOfCap), ["99.99%", "100.00%", "50.00%", "388.00%", "0.00%"]);
});
