import assert from "node:assert/strict";
import test from "node:test";
import {
  TableBlock, classifyLine, inkOn, isTabStream, looksTabular, parseRoomTitle, readableColor, sortStreams, streamLabel, typedCommand,
} from "./streams.js";

const line = (...texts) => ({ segments: texts.map((text) => ({ text })) });

test("lines are classified the way the game sends them", () => {
  assert.equal(classifyLine(line(">")), "prompt");
  assert.equal(classifyLine(line("HR>")), "prompt");
  assert.equal(classifyLine(line("s>")), "prompt");
  assert.equal(classifyLine(line("s", ">", "resource")), "echo");
  assert.equal(classifyLine(line("S", "P", ">", "look ", "troll")), "echo");
  assert.equal(typedCommand(line("S", "P", ">", "look ", "troll").segments), "look troll");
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

test("a table's short rows go with the rest of it", () => {
  const say = (text, mono = true) => ({ segments: text ? [{ text, mono }] : [] });
  const rows = (lines) => {
    const block = new TableBlock();
    return lines.flatMap((entry) => block.add(entry, lineTextOf(entry).trim().split(":")[0]));
  };
  const lineTextOf = (entry) => entry.segments.map(({ text }) => text).join("");
  assert.deepEqual(rows([
    say("You have a scar across your face."), say(""), say("                Base  Enhanced"),
    say("  Maximum Health Points:   235       345"), say("Remaining Health Points:   345".padStart(33)), say(""),
    say(" Physical Damage Reduction: 47.18%"), say("--- Lich: go2 has exited."), say(" Later: prose", false),
  ]), ["You have a scar across your face.", "Base  Enhanced", "Maximum Health Points", "Remaining Health Points", "Physical Damage Reduction", "--- Lich"]);
  // RESOURCE: some rows have columns and some don't.
  assert.deepEqual(rows([say("Health: 337/337     Mana: 59/59"), say("Voln Favor: 18,993,731"), say("Suffused Grit: 150")]),
    ["Health", "Voln Favor", "Suffused Grit"]);
  // A heading row that comes first is picked up when the table shows itself.
  assert.deepEqual(rows([say("  Skill: ranks"), say("  Climbing  12")]), ["Skill", "Climbing  12"]);
  assert.deepEqual(rows([say("  Skill: ranks"), say("done", false), say("  Climbing: 12")]), []);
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
