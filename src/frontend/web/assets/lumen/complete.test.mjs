import assert from "node:assert/strict";
import test from "node:test";
import { Completer, completions } from "./complete.js";

const sources = { commands: [".reload", ".rename", ".quit"], history: ["look", "stance off", "look in bag", "stance def", "look in bag"] };

test("past commands complete newest first, once each", () => {
  assert.deepEqual(completions("lo", sources), ["look in bag", "look"]);
  assert.deepEqual(completions("STANCE", sources), ["stance def", "stance off"]);
  assert.deepEqual(completions("look in bag", sources), []);
  assert.deepEqual(completions("", sources), []);
});

test("a dot offers the client's own commands before history", () => {
  assert.deepEqual(completions(".re", { ...sources, history: [".reload all"] }), [".reload", ".rename", ".reload all"]);
});

test("Tab cycles forward and back and returns to the typed text", () => {
  const completer = new Completer();
  let line = "sta";
  const press = (step = 1) => (line = completer.next(line, step, sources));
  assert.deepEqual([press(), press(), press(), press(-1)], ["stance def", "stance off", "sta", "stance off"]);
  line = "lo";
  assert.equal(press(), "look in bag");
  line = "zzz";
  assert.equal(press(), "zzz");
});

test("commands learned since the last Tab count after a reset", () => {
  const completer = new Completer();
  assert.equal(completer.next("kn", 1, sources), "kn");
  completer.reset();
  assert.equal(completer.next("kn", 1, { history: ["kneel"] }), "kneel");
});

test("the hint is what the next Tab would add", () => {
  const completer = new Completer();
  assert.equal(completer.hint("lo", sources), "ok in bag");
  assert.equal(completer.hint("STANCE", sources), " def");
  assert.equal(completer.hint("", sources), "");
  assert.equal(completer.hint("zzz", sources), "");
  // Asking does not disturb the cycle, and other matches are not hinted at.
  const line = completer.next("lo", 1, sources);
  assert.equal(completer.hint(line, sources), "");
  assert.equal(completer.next(line, 1, sources), "look");
});
