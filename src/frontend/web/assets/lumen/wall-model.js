/** What the characters page knows about each session. No DOM. */

const NO_GROUP = Object.freeze({ leader: { kind: "none" }, members: [], confirmed: true });

export function newPeer(row) {
  return {
    port: row.port, character: row.character || "", connected: false,
    vitals: {}, minivitals: {}, indicators: {}, injuries: {}, group: NO_GROUP,
    until: 0, casting: false, clockOffset: 0,
    right: null, left: null, spell: null, mind: null, effects: [], room: "", profession: "",
    game: "connected",
  };
}

const held = (item) => (item && item !== "Empty" ? item : null);

const APPLY = {
  vitals: (peer, d) => { peer.vitals = d; },
  minivitals: (peer, d) => { peer.minivitals = Object.fromEntries((Array.isArray(d) ? d : []).map((entry) => [entry.id, entry])); },
  indicators: (peer, d) => { peer.indicators = d; },
  injuries: (peer, d) => { peer.injuries = d; },
  group: (peer, d) => { peer.group = d; },
  room: (peer, d) => { peer.room = d.name || ""; },
  hands: (peer, d) => { peer.right = held(d.right); peer.left = held(d.left); },
  prepared_spell: (peer, d) => { peer.spell = d.spell && d.spell !== "None" ? d.spell : null; },
  effects: (peer, d) => { peer.effects = Array.isArray(d) ? d : []; },
  charinfo: (peer, d) => {
    if (d.profession) peer.profession = d.profession;
    if (d.gauges?.mind) peer.mind = d.gauges.mind;
  },
  session: (peer, d) => { peer.game = d.session_control === false ? "connected" : d.state || "connected"; },
  rt: (peer, d, now) => {
    const [round, cast] = [d.roundtime_end || 0, d.casttime_end || 0];
    peer.until = Math.max(round, cast);
    peer.casting = cast > round;
    if (typeof d.server_time === "number") peer.clockOffset = d.server_time - now / 1000;
  },
};

/** Apply one frame from a session's socket. Returns whether it was used. */
export function applyFrame(peer, { t, d }, now = Date.now()) {
  if (t === "snapshot") {
    // A snapshot leaves out what is empty, so absent means none.
    if (d.character) peer.character = d.character;
    for (const key of ["vitals", "minivitals", "indicators", "injuries", "room", "hands", "effects", "rt", "session"]) {
      if (d[key]) APPLY[key](peer, d[key], now);
    }
    peer.group = d.group || NO_GROUP;
    if (!d.minivitals) peer.minivitals = {};
    if (!d.effects) peer.effects = [];
    APPLY.prepared_spell(peer, { spell: d.prepared_spell });
    APPLY.charinfo(peer, d.char_info || {});
    peer.connected = true;
    return true;
  }
  if (!Object.hasOwn(APPLY, t) || !d) return false;
  APPLY[t](peer, d, now);
  return true;
}

/** Percent and label for one vital; exact numbers when the game sent them. */
export function vital(peer, id) {
  const exact = peer.minivitals[id];
  if (exact?.max) return { percent: Math.max(0, Math.min(100, (exact.value / exact.max) * 100)), text: `${exact.value}/${exact.max}` };
  const percent = Math.max(0, Math.min(100, Number(peer.vitals[id]) || 0));
  return { percent, text: `${percent}%` };
}

const lower = (name) => (name || "").toLowerCase();

/**
 * Put characters who travel together side by side: they name each other,
 * follow the same leader, or the game says "joined" without saying to whom.
 * Returns [{ leader, members }]; `leader` is null for people on their own.
 */
export function groupPeers(peers) {
  const root = new Map(peers.map((peer) => [peer, peer]));
  const find = (peer) => {
    let at = peer;
    while (root.get(at) !== at) at = root.get(at);
    return at;
  };
  const meetings = new Map();
  const meet = (key, peer) => {
    if (meetings.has(key)) root.set(find(peer), find(meetings.get(key)));
    else meetings.set(key, peer);
  };
  for (const peer of peers) meet(`name:${lower(peer.character)}`, peer);
  for (const peer of peers) {
    const { leader = {}, members = [] } = peer.group;
    for (const other of [...members, leader.kind === "other" ? leader.who : null]) if (other?.name) meet(`name:${lower(other.name)}`, peer);
    if (leader.kind === "unknown" && !members.length) meet("unknown", peer);
  }
  const groups = new Map();
  for (const peer of peers) groups.set(find(peer), [...(groups.get(find(peer)) || []), peer]);
  return [...groups.values()].map((members) => {
    const followed = members.map(({ group }) => group.leader).find((leader) => leader?.kind === "other")?.who?.name;
    const self = members.find(({ group }) => group.leader?.kind === "self_led")?.character;
    const together = members.length > 1 || Boolean(followed) || members[0].group.leader?.kind === "unknown";
    return { leader: together ? followed || self || "" : null, members };
  });
}
