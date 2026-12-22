import assert from "node:assert/strict";
import test from "node:test";
import {
  classifyLine, inkOn, isTabStream, looksTabular, parseRoomTitle, readableColor, sortStreams, streamLabel,
} from "./streams.js";

const line = (...texts) => ({ segments: texts.map((text) => ({ text })) });

test("lines are classified the way the game sends them", () => {
  assert.equal(classifyLine(line(">")), "prompt");
  assert.equal(classifyLine(line("HR>")), "prompt");
  assert.equal(classifyLine(line(">", "look")), "echo");
  assert.equal(classifyLine(line("[Icemule Trace, Town Center - 2300] (u4042150)")), "room");
  assert.equal(classifyLine(line("[Help]-Someone: \"hi\"")), "text");
  assert.equal(classifyLine(line("  ")), "blank");
  assert.equal(classifyLine(line("You say, \"5 > 4\"")), "text");
  assert.equal(classifyLine(null), "blank");
});

test("bracketed lines are rooms only when the game says so", () => {
  const styled = (text) => ({ segments: [{ text, fg: "#d8d8d8", bg: "#395573" }] });
  const script = (text) => ({ segments: [{ text, mono: true }] });
  assert.equal(classifyLine(styled("[Old Mill]")), "room");
  assert.equal(classifyLine(line("[SMR result: 181 (Open d100: 97, Bonus: 20)]")), "text");
  assert.equal(classifyLine(styled("[SMR result: 181 (Open d100: 97)]")), "text");
  assert.equal(classifyLine(line("[Spell preparation time reduced]")), "text");
  assert.equal(classifyLine(script("[custom/go2: ETA: 0:00:01 (9 rooms to move through)]")), "text");
  assert.equal(classifyLine(script("[custom/go2: input: 2487 --disable-confirm]")), "text");
  assert.equal(classifyLine(script("[custom/go2]>out")), "script");
});

test("room titles split into name and ids", () => {
  assert.deepEqual(parseRoomTitle("[Icemule Trace, Town Center - 2300] (u4042150)"),
    { name: "Icemule Trace, Town Center", lich: "2300", uid: "u4042150" });
  assert.deepEqual(parseRoomTitle("[Old Mill]"), { name: "Old Mill", lich: null, uid: null });
  assert.equal(parseRoomTitle("plain"), null);
});

test("tables are recognised, prose is not", () => {
  assert.ok(looksTabular("     Experience: 4,433                  Field Exp: 0/920"));
  assert.ok(looksTabular("      PTPs/MTPs: 99/70"));
  assert.ok(!looksTabular("A square sprawls here.  You also see a bench."));
  assert.ok(!looksTabular("into a roiling froth.   Her song climbs"));
  assert.ok(!looksTabular("    AS: +692 vs DS: +418 with AvD: +33 + d100 roll: +31 = +338"));
  assert.ok(!looksTabular("--- Lich: custom/mblow has exited.", true));
  assert.ok(looksTabular("go2  running  12", true));
});

test("stream lists hide internal streams and lead with the common ones", () => {
  assert.deepEqual(sortStreams(["zeta", "speech", "inv", "main", "targetlist", "speech"]),
    ["main", "speech", "zeta"]);
  assert.ok(!isTabStream("room"));
  assert.equal(streamLabel("death"), "Deaths");
  assert.equal(streamLabel("myStream_x"), "My Stream x");
  assert.equal(streamLabel("odd", new Map([["odd", "Odd Things"]])), "Odd Things");
});

test("dim colours are lifted for the surface, good ones untouched", () => {
  assert.equal(readableColor("#ffffff", "#0b1218"), "#ffffff");
  assert.notEqual(readableColor("#223344", "#0b1218"), "#223344");
  assert.notEqual(readableColor("#ffff00", "#f4ecd8"), "#ffff00");
  assert.equal(readableColor("red", "#0b1218"), "red");
});

test("text on a chosen colour stays readable", () => {
  assert.equal(inkOn("#24506e"), "#ffffff");
  assert.equal(inkOn("#ffe08a"), "#101010");
});
