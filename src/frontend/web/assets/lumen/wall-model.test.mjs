import assert from "node:assert/strict";
import test from "node:test";
import { applyFrame, groupPeers, newPeer, vital } from "./wall-model.js";

const peer = (character, group) => Object.assign(newPeer({ port: 1, character }), group ? { group } : {});
const follows = (name) => ({ leader: { kind: "other", who: { name } }, members: [] });

test("a snapshot sets everything, and absent parts are cleared", () => {
  const irim = newPeer({ port: 1, character: "irim" });
  applyFrame(irim, { t: "snapshot", d: {
    character: "Borin", minivitals: [{ id: "health", value: 10, max: 40 }], hands: { left: "Empty", right: "a sword" },
    group: follows("Tessa"), effects: [{ category: "Buffs", effects: [] }],
    rt: { roundtime_end: 105, casttime_end: null, server_time: 100 }, session: { state: "connected", session_control: true },
  } }, 90_000);
  assert.deepEqual([irim.character, irim.left, irim.right, irim.until, irim.clockOffset], ["Borin", null, "a sword", 105, 10]);
  assert.deepEqual(vital(irim, "health"), { percent: 25, text: "10/40" });
  applyFrame(irim, { t: "snapshot", d: { character: "Borin", vitals: { health: 80 } } });
  assert.equal(irim.group.leader.kind, "none");
  assert.deepEqual([irim.effects, vital(irim, "health").text], [[], "80%"]);
  assert.equal(irim.mind, null);
  applyFrame(irim, { t: "charinfo", d: { gauges: { mind: { value: 62, text: "muddled" } } } });
  applyFrame(irim, { t: "charinfo", d: { profession: "Bard" } });
  assert.deepEqual([irim.profession, irim.mind.value], ["Bard", 62]);
  assert.equal(applyFrame(irim, { t: "text", d: {} }), false);
  assert.equal(applyFrame(irim, { t: "constructor", d: {} }), false);
});

test("characters who travel together share a group", () => {
  const groups = groupPeers([peer("Borin", follows("tessa")), peer("Tessa"), peer("Corvane"), peer("Wendel", follows("Stranger"))]);
  assert.deepEqual(groups.map(({ leader, members }) => [leader, members.map(({ character }) => character)]), [
    ["tessa", ["Borin", "Tessa"]], [null, ["Corvane"]], ["Stranger", ["Wendel"]],
  ]);
});
