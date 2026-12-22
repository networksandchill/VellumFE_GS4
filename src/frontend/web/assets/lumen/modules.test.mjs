import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import test from "node:test";

/** Most modules need a DOM, so no other test would notice one that can't load. */
test("every module parses", () => {
  const here = new URL("./", import.meta.url);
  for (const name of readdirSync(here).filter((file) => file.endsWith(".js"))) {
    const { status, stderr } = spawnSync(process.execPath, ["--check", "--input-type=module", "-"], { input: readFileSync(new URL(name, here)), encoding: "utf8" });
    assert.equal(status, 0, `${name}: ${stderr}`);
  }
});
