import { test } from "node:test";
import assert from "node:assert/strict";
import { fkey, arrow, applyModifiers, modifyNav, NAV } from "./keys.js";

test("function keys use xterm numbering", () => {
  assert.equal(fkey(1), "\x1bOP");
  assert.equal(fkey(4), "\x1bOS");
  assert.equal(fkey(5), "\x1b[15~");
  assert.equal(fkey(6), "\x1b[17~");
  assert.equal(fkey(11), "\x1b[23~");
  assert.equal(fkey(12), "\x1b[24~");
  assert.equal(fkey(13), "");
});

test("arrows follow application cursor mode", () => {
  assert.equal(arrow("up", false), "\x1b[A");
  assert.equal(arrow("left", true), "\x1bOD");
  assert.equal(arrow("sideways", false), "");
});

test("sticky ctrl folds letters and punctuation", () => {
  assert.equal(applyModifiers("c", { ctrl: true }), "\x03");
  assert.equal(applyModifiers("C", { ctrl: true }), "\x03");
  assert.equal(applyModifiers("[", { ctrl: true }), "\x1b");
  assert.equal(applyModifiers(" ", { ctrl: true }), "\x00");
  assert.equal(applyModifiers("x", { alt: true }), "\x1bx");
  assert.equal(applyModifiers("x", { ctrl: true, alt: true }), "\x1b\x18");
  assert.equal(applyModifiers("paste", { ctrl: true }), "paste");
  assert.equal(applyModifiers("q", {}), "q");
});

test("modified nav keys use xterm parameters", () => {
  assert.equal(modifyNav(arrow("left", false), { ctrl: true }), "\x1b[1;5D");
  assert.equal(modifyNav(arrow("up", true), { alt: true }), "\x1b[1;3A");
  assert.equal(modifyNav(NAV.pgup, { ctrl: true }), "\x1b[5;5~");
  assert.equal(modifyNav(NAV.home, { ctrl: true, alt: true }), "\x1b[1;7H");
  assert.equal(modifyNav(NAV.tab, { alt: true }), "\x1b\t");
  assert.equal(modifyNav(NAV.esc, {}), "\x1b");
});
