import assert from "node:assert/strict";
import test from "node:test";
import { matchScore } from "./menus.js";

test("palette ranking prefers prefixes, then words, then loose matches", () => {
  const rank = ["Open Map", "Map", "Remap keys", "My alpha plan"]
    .sort((a, b) => matchScore("map", b) - matchScore("map", a));
  assert.deepEqual(rank, ["Map", "Open Map", "Remap keys", "My alpha plan"]);
  assert.equal(matchScore("zq", "Map"), 0);
  assert.ok(matchScore("", "anything") > 0);
});
