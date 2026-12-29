import assert from "node:assert/strict";
import test from "node:test";
import { flickSpeed, pushed, readMove, shouldClose } from "./swipe.js";

test("a small move is still a tap, and scrolling a drawer is not a swipe", () => {
  assert.equal(readMove(4, 5), null);
  assert.equal(readMove(-30, 6), "swipe");
  assert.equal(readMove(6, 30), "scroll");
  assert.equal(readMove(20, 20), "scroll");
});

test("each drawer only moves towards its own side", () => {
  assert.equal(pushed("left", -40), 40);
  assert.equal(pushed("left", 40), 0);
  assert.equal(pushed("right", 40), 40);
  assert.equal(pushed("right", -40), 0);
});

test("a slow swipe closes past a third of the way", () => {
  assert.equal(shouldClose({ distance: 150, width: 300, speed: 0.1 }), true);
  assert.equal(shouldClose({ distance: 60, width: 300, speed: 0.1 }), false);
});

test("a flick decides early, in either direction", () => {
  assert.equal(shouldClose({ distance: 40, width: 300, speed: 0.9 }), true);
  assert.equal(shouldClose({ distance: 200, width: 300, speed: -0.9 }), false);
  assert.equal(shouldClose({ distance: 0, width: 300, speed: 0.9 }), false);
});

test("a pause before letting go is not a flick", () => {
  const fast = [{ x: 300, t: 0 }, { x: 260, t: 30 }, { x: 220, t: 60 }];
  assert.ok(flickSpeed("left", fast) > 1);
  assert.ok(flickSpeed("right", fast) < -1);
  assert.equal(flickSpeed("left", [...fast, { x: 220, t: 400 }]), 0);
});
