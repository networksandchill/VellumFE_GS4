import assert from "node:assert/strict";
import test from "node:test";
import { chooseDoll, dollPath, groupStyles, parseFile, sortStyles } from "./dolls.js";

const files = ["stealth_male.png", "stealth_female.png", "stealth_male_rogues_black_leather.png",
  "stealth_female_rogues_black_leather.png", "stealth_male_amber.png", "dwarf_ranger.png"];
const styles = groupStyles(files.map((file) => ({ file })));
const pick = (choice, profession) => chooseDoll(choice, profession, styles)?.file;

test("file names give style and figure", () => {
  assert.deepEqual(parseFile("stealth_male_rangers_oak.png"), { style: "rangers_oak", figure: "male" });
  assert.deepEqual(parseFile("stealthblue_female.png"), { style: "stealthblue", figure: "female" });
  assert.deepEqual(parseFile("dwarf_ranger.png"), { style: "dwarf_ranger", figure: null });
});

test("a doll follows the class unless one was chosen", () => {
  assert.equal(pick(undefined, "Rogue"), "stealth_male_rogues_black_leather.png");
  assert.equal(pick({ figure: "female" }, "Rogue"), "stealth_female_rogues_black_leather.png");
  assert.equal(pick({ figure: "female" }, "Savant"), "stealth_female.png");
  assert.equal(pick({ style: "dwarf_ranger", figure: "female" }, "Rogue"), "dwarf_ranger.png");
  assert.equal(pick({ style: "amber", figure: "female" }), "stealth_male_amber.png");
  assert.equal(pick({ style: "drawn" }, "Rogue"), undefined);
  assert.equal(chooseDoll(undefined, "Rogue", new Map()), null);
  assert.equal(sortStyles(styles)[0].name, "Rogue's black leather");
});

test("a picture's address changes when the picture does", () => {
  assert.equal(dollPath({ file: "a b.png", version: "1f-2" }), "dolls/a%20b.png?v=1f-2");
  assert.equal(dollPath({ file: "a.png" }), "dolls/a.png");
});
