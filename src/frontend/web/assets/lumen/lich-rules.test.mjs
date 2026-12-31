import assert from "node:assert/strict";
import test from "node:test";
import { fitBox, isSaveNote, keyOf, matches, nextTab, savesOnClose, stackOrder, swipeTurn, windowKey } from "./lich-rules.js";

test("a component's key is the end of its id", () => {
  assert.equal(keyOf("page/stack:0/button:save"), "save");
  assert.equal(keyOf("page/button:note-save"), "note-save");
  assert.equal(keyOf(undefined), "");
});

test("notes about saving", () => {
  assert.ok(isSaveNote("Cancel or closing the window discards your changes."));
  assert.ok(savesOnClose("Changes are saved when this window closes."));
  assert.ok(!savesOnClose("Cancel or closing the window discards your changes."));
  assert.ok(isSaveNote("Changes are saved when you click Close.") && !savesOnClose("Changes are saved when you click Close."));
  assert.ok(!isSaveNote("Healing script"));
});

test("a grid of named settings reads column by column, labels with their boxes", () => {
  const cells = [
    { row: 1, column: 1, kind: "named", id: "a" }, { row: 2, column: 1, kind: "named", id: "b" },
    { row: 1, column: 2, kind: "label", id: "c" }, { row: 1, column: 3, kind: "bare", id: "d" },
    { row: 2, column: 2, kind: "label", id: "e" }, { row: 2, column: 3, kind: "bare", id: "f" },
  ];
  const order = stackOrder(cells);
  assert.deepEqual(cells.map((cell, index) => [order[index], cell.id]).sort((a, b) => a[0] - b[0]).map((pair) => pair[1]).join(""), "abcdef");
});

test("a real table reads row by row", () => {
  const cells = [[1, 1, "label"], [1, 2, "bare"], [1, 3, "bare"], [2, 1, "label"], [2, 2, "bare"], [2, 3, "bare"]].map(([row, column, kind]) => ({ row, column, kind }));
  const order = stackOrder(cells);
  assert.deepEqual(order, [...order].sort((a, b) => a - b));
});

test("Add and Delete follow the box they act on", () => {
  assert.deepEqual(stackOrder([{ row: 1, column: 1, kind: "button" }, { row: 1, column: 2, kind: "bare" }, { row: 1, column: 3, kind: "button" }, { row: 2, column: 1, kind: "named" }]), [151, 102, 153, 201]);
});

test("search needs every word, in any order", () => {
  assert.ok(matches("script heal", "Healing Script: eherbs"));
  assert.ok(!matches("script bandit", "Healing Script: eherbs"));
});

test("the next tab skips closed ones and wraps only for the key", () => {
  assert.equal(nextTab([true, false, true], 0, 1, false), 2);
  assert.equal(nextTab([true, false, true], 2, 1, false), -1);
  assert.equal(nextTab([true, false, true], 2, 1, true), 0);
  assert.equal(nextTab([true], 0, 1, true), -1);
});

test("a swipe turns by distance or by a flick, never past the ends", () => {
  const swipe = { dx: -200, speed: 0, width: 390, before: true, after: true };
  assert.equal(swipeTurn(swipe), 1);
  assert.equal(swipeTurn({ ...swipe, dx: 200 }), -1);
  assert.equal(swipeTurn({ ...swipe, dx: -40 }), 0);
  assert.equal(swipeTurn({ ...swipe, dx: -40, speed: -0.8 }), 1);
  assert.equal(swipeTurn({ ...swipe, dx: -200, speed: 0.8 }), 0, "flicked back");
  assert.equal(swipeTurn({ ...swipe, after: false }), 0);
});

test("a window is known by its name without the version", () => {
  assert.equal(windowKey("EBounty Setup v2.0.0"), "ebounty setup");
  assert.equal(windowKey("Map 5.28.0-beta.3"), "map");
  assert.equal(windowKey("Go2 Setup"), "go2 setup");
});

test("a window stays on the screen", () => {
  assert.deepEqual(fitBox({ x: 2000, y: -50, w: 5000, h: 100 }, { width: 1280, height: 850 }), { x: 1160, y: 0, w: 1264, h: 130 });
});
