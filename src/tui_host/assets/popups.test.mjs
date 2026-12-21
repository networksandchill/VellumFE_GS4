import { test } from "node:test";
import assert from "node:assert/strict";
import { planPopups, initialRect, clampRect } from "./popups.js";

const P = (id, extra = {}) => ({ id, title: id, ...extra });

test("new pages open, unregistered pages close", () => {
  const plan = planPopups([P("a"), P("b")], new Set(["b", "gone"]), new Set());
  assert.deepEqual(plan.open, ["a"]);
  assert.deepEqual(plan.close, ["gone"]);
  assert.deepEqual(plan.forget, []);
});

test("a page the user closed stays closed while registered", () => {
  const plan = planPopups([P("a")], new Set(), new Set(["a"]));
  assert.deepEqual(plan.open, []);
});

test("a dismissal is forgotten once the page goes away", () => {
  const plan = planPopups([], new Set(), new Set(["a"]));
  assert.deepEqual(plan.forget, ["a"]);
  // ...so its next registration opens again.
  assert.deepEqual(planPopups([P("a")], new Set(), new Set()).open, ["a"]);
});

const vp = { w: 1280, h: 800 };
const overlap = (a, b) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

test("first popup sits at the top right with the size hint", () => {
  const r = initialRect(P("a", { size: [320, 220] }), [], vp);
  assert.deepEqual(r, { x: 1280 - 320 - 8, y: 8, w: 320, h: 250 });
});

test("later popups go beside earlier ones without overlapping", () => {
  const placed = [];
  for (const id of ["a", "b", "c", "d", "e"]) {
    const r = initialRect(P(id), placed, vp);
    for (const o of placed) assert.ok(!overlap(r, o), `${id} overlaps`);
    assert.ok(r.x >= 0 && r.y >= 0 && r.x + r.w <= vp.w && r.y + r.h <= vp.h);
    placed.push(r);
  }
});

test("a full screen falls back to a cascade inside the viewport", () => {
  const full = [{ x: 0, y: 0, w: 1280, h: 800 }];
  const r = initialRect(P("a"), full, vp);
  assert.ok(r.x >= 8 && r.y >= 8 && r.x + r.w <= vp.w && r.y + r.h <= vp.h);
});

test("oversized hints are clamped to the viewport", () => {
  const r = initialRect(P("a", { size: [4000, 4000] }), [], { w: 390, h: 700 });
  assert.ok(r.w <= 390 - 16 && r.h <= 700 - 16);
});

test("clampRect keeps the title bar reachable", () => {
  const r = clampRect({ x: 5000, y: -50, w: 300, h: 200 }, vp);
  assert.ok(r.x <= vp.w - 80 && r.y === 0);
  const l = clampRect({ x: -5000, y: 5000, w: 300, h: 200 }, vp);
  assert.ok(l.x + l.w >= 80 && l.y <= vp.h - 30);
});
