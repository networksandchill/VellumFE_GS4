/** Every character at a glance; picking one opens Lumen for it. */
import { thisDevice } from "./device.js";
import { chooseDoll, dollPath, groupStyles } from "./dolls.js";
import { h, icon } from "./dom.js";
import { bodyFigure, paintFigure, withoutMinorScars } from "./figure.js";
import { openMenu } from "./menus.js";
import { Prefs } from "./prefs.js";
import { mergePatch } from "./config.js";
import { CONDITIONS, SHORT_VITALS } from "./streams.js";
import { applyFrame, groupPeers, newPeer, vital } from "./wall-model.js";

const { PairingCore } = globalThis;
const TOKEN_KEY = "vellum-token";
const LIST_MS = 10_000;
const RETRY_MS = 3000;
const LOGIN_MS = 120_000;
const LOGIN_POLL_MS = 2000;
/** Between characters when launching several, so their logins don't collide. */
const LAUNCH_GAP_MS = 1000;
const OPTIONS = [["figure", "Injuries"], ["exp", "Experience"], ["room", "Room"], ["hands", "Held items"], ["effects", "Effects running out"]];
const DEFAULT_OPTIONS = { figure: true, exp: true, room: true, hands: true, effects: true };

const $ = (id) => document.getElementById(id);
const wall = $("wall");
const device = thisDevice();
const prefs = new Prefs(device);
prefs.apply();

const peers = new Map();
let offline = [];
let options = DEFAULT_OPTIONS;
let state = "loading";
let dolls = null;
/** Characters logging in: session name to { until, open }; `open` goes there when it's up. */
const launches = new Map();
/** Why a login failed, by session name. */
const refusals = new Map();

// ---- Pairing token -----------------------------------------------------------

function readToken() {
  const given = PairingCore.pairingToken(location.hash);
  if (given) {
    saveToken(given);
    history.replaceState(null, "", location.pathname + location.search);
    return given;
  }
  try {
    return localStorage.getItem(TOKEN_KEY) || "";
  } catch {
    return "";
  }
}

function saveToken(value) {
  try {
    localStorage.setItem(TOKEN_KEY, value);
  } catch {
    // Kept for this visit only.
  }
}

let token = readToken();

/**
 * A session `tui-host` runs is opened under this page's own address, which
 * keeps an installed phone app in the app.
 */
function playUrl({ port, session }) {
  const base = session ? new URL(`s/${encodeURIComponent(session)}`, location.href).href.split("#")[0] : PairingCore.sessionHttpBase(location, port);
  return `${base}/lumen/${token ? `#token=${encodeURIComponent(token)}` : ""}`;
}

// ---- Sessions ------------------------------------------------------------------

async function refresh() {
  const result = await PairingCore.loadSessions((path) => fetch(`../${path}`), token);
  state = result.state;
  if (state === "network" || state === "forbidden") {
    schedule();
    return;
  }
  const live = result.sessions.filter((row) => row.port && !row.offline);
  offline = result.sessions.filter((row) => row.offline);
  for (const [port, peer] of peers) {
    if (live.some((row) => row.port === port && (!row.character || row.character === peer.listed))) continue;
    peers.delete(port);
    peer.socket?.close();
  }
  for (const row of live) {
    if (peers.has(row.port)) continue;
    const peer = Object.assign(newPeer(row), { listed: row.character, session: row.session });
    peers.set(row.port, peer);
    watch(peer);
  }
  for (const row of live) {
    const launch = launches.get(row.session);
    if (!launch) continue;
    launches.delete(row.session);
    if (launch.open) location.href = playUrl(row);
  }
  schedule();
}

/** Follow one session's status. Reconnects for as long as it is listed. */
function watch(peer) {
  if (peers.get(peer.port) !== peer) return;
  const socket = new WebSocket(PairingCore.sessionWsUrl(location, peer.port));
  peer.socket = socket;
  const send = (t, d) => socket.readyState === 1 && socket.send(JSON.stringify({ t, d }));
  peer.send = send;
  socket.onopen = () => send("auth", { token });
  socket.onmessage = (event) => {
    let message;
    try {
      message = JSON.parse(event.data);
    } catch {
      return;
    }
    if (message.t === "hello") {
      send("subscribe", { mode: "watch" });
      send("resume", { seq: 0 });
      send("lumen_config_get", { request_id: 1 });
    } else if (message.t === "lumen_config") {
      prefs.adopt(message.d.global);
      options = { ...DEFAULT_OPTIONS, ...message.d.global.wall };
      peer.doll = message.d.character?.doll;
      loadDolls(peer);
      schedule();
    } else if (applyFrame(peer, message)) schedule();
  };
  socket.onclose = () => {
    peer.connected = false;
    schedule();
    setTimeout(() => watch(peer), RETRY_MS);
  };
}

/** Sessions share one picture folder, so the first to answer serves all. */
async function loadDolls(peer) {
  if (dolls) return;
  dolls = new Map();
  const url = (path) => `${PairingCore.sessionHttpBase(location, peer.port)}/${path}${path.includes("?") ? "&" : "?"}token=${encodeURIComponent(token)}`;
  try {
    const reply = await fetch(url("dolls.json"));
    if (!reply.ok) throw new Error(`HTTP ${reply.status}`);
    dolls = groupStyles((await reply.json()).map((doll) => ({ ...doll, src: url(dollPath(doll)) })));
    schedule();
  } catch {
    dolls = null;
  }
}

const host = (path, options = {}) => fetch(`../api/sessions${path}`, { ...options, headers: { "x-vellum-token": token } });

/** Log in a character the host knows but isn't running. */
async function launch(row, open) {
  const { session } = row;
  if (launches.has(session)) {
    // Tapped while it was coming up in the background: go there once it is.
    if (open) launches.get(session).open = true;
    schedule();
    return;
  }
  // Only the last one tapped opens.
  if (open) for (const other of launches.values()) other.open = false;
  refusals.delete(session);
  launches.set(session, { until: Date.now() + LOGIN_MS, open, started: false });
  schedule();
  const reply = await host(`/${encodeURIComponent(session)}/start`, { method: "POST" }).catch(() => null);
  if (!reply?.ok) refuse(session, "Couldn't start. Tap to try again");
  else if (launches.has(session)) launches.get(session).started = true;
  followLaunches();
}

function refuse(session, text) {
  launches.delete(session);
  refusals.set(session, text);
  schedule();
}

async function launchAll() {
  const waiting = offline.filter((row) => !launches.has(row.session));
  for (const [index, row] of waiting.entries()) {
    if (index) await new Promise((resolve) => setTimeout(resolve, LAUNCH_GAP_MS));
    launch(row, false);
  }
}

let following = false;
async function followLaunches() {
  if (following) return;
  following = true;
  while (launches.size) {
    await new Promise((resolve) => setTimeout(resolve, LOGIN_POLL_MS));
    await refresh();
    const reply = await host("").then((answer) => (answer.ok ? answer.json() : null)).catch(() => null);
    for (const [session, { until, started }] of launches) {
      // The host's login script ends at once when the login fails.
      const ended = started && reply?.sessions.some((row) => row.name === session && !row.running);
      if (ended) refuse(session, "The login failed. Tap to try again");
      else if (Date.now() > until) refuse(session, "Didn't come up. Tap to try again");
    }
  }
  following = false;
}

// ---- Drawing ---------------------------------------------------------------------

/** Cards are kept and updated in place, so a tap never lands on a removed one. */
function cardFor(peer) {
  if (peer.card) return peer.card;
  const timer = h("span.timer");
  const name = h("strong");
  const where = h("div.where");
  const figure = bodyFigure();
  const figureBox = h("div.wound-figure", null, figure);
  const bars = Object.fromEntries(Object.entries(SHORT_VITALS).map(([id]) => {
    const value = h("b");
    return [id, { value, el: h("div.vital", { dataset: { vital: id } }, h("span", null, id), value) }];
  }));
  const mind = h("b");
  const exp = h("div.vital", { dataset: { vital: "exp" } }, h("span", null, "Exp"), mind);
  const chips = h("div.chips");
  const hands = h("div.hands-line");
  const company = h("div.company");
  const el = h("a.person", { href: playUrl(peer) },
    h("header", null, name, company, timer), where,
    h("div.vital-sheet", null, figureBox, h("div.bars", null, Object.values(bars).map((bar) => bar.el), exp)),
    chips, hands);
  peer.card = {
    el,
    tick() {
      const left = Math.ceil(peer.until - Date.now() / 1000 - peer.clockOffset);
      timer.textContent = left > 0 ? `${left}s` : "";
      timer.classList.toggle("cast", peer.casting);
    },
    paint() {
      name.textContent = peer.character || `Port ${peer.port}`;
      company.textContent = peer.company || "";
      const lost = !peer.connected || !/^(connected|reconnecting)$/.test(peer.game);
      el.classList.toggle("lost", lost);
      el.classList.toggle("dead", Boolean(peer.indicators.dead));
      where.hidden = !options.room && !lost;
      where.textContent = !peer.connected ? "Reaching this session…" : lost ? "Not in the game" : peer.room || "Somewhere";
      figureBox.hidden = !options.figure;
      paintFigure(figure, prefs.get("hideMinorScars") ? withoutMinorScars(peer.injuries) : peer.injuries, chooseDoll(peer.doll, peer.profession, dolls || new Map()));
      for (const [id, bar] of Object.entries(bars)) {
        const { percent, text } = vital(peer, id);
        bar.el.style.setProperty("--fill", `${percent}%`);
        bar.el.classList.toggle("low", peer.connected && percent < 34);
        bar.value.textContent = text;
      }
      // How full of unabsorbed experience they are, as in the game's own bar.
      exp.hidden = !options.exp;
      exp.style.setProperty("--fill", `${Math.max(0, Math.min(100, peer.mind?.value || 0))}%`);
      mind.textContent = peer.mind ? peer.mind.text || `${peer.mind.value}%` : "—";
      const soon = Date.now() / 1000 + peer.clockOffset + 120;
      const ending = options.effects
        ? peer.effects.flatMap((category) => category.effects || []).filter((effect) => effect.expires_at && effect.expires_at < soon)
        : [];
      const names = [...new Set(ending.map((effect) => effect.text))].slice(0, 4);
      chips.replaceChildren(
        ...CONDITIONS.filter(([id]) => peer.indicators[id]).map(([, label, tone]) => h("span.chip", { class: tone }, label)),
        ...names.map((text) => h("span.chip", { title: "Runs out within two minutes" }, icon("hourglass"), text)));
      chips.classList.toggle("none", !chips.childElementCount);
      const items = [["R", peer.right], ["L", peer.left], ["S", peer.spell]].filter(([, item]) => item);
      hands.replaceChildren(...items.map(([slot, item]) => h("span", null, h("small", null, slot), item)));
      hands.hidden = !options.hands;
      hands.classList.toggle("none", !items.length);
      this.tick();
    },
  };
  return peer.card;
}

function awayCard(row) {
  const launching = launches.get(row.session);
  const failed = refusals.get(row.session);
  const says = !launching ? failed || "Not logged in. Tap to log in"
    : launching.open ? "Logging in. Opens when ready…" : "Logging in…";
  return h("button.person.away", { onclick: () => launch(row, true) },
    launching ? h("div.spinner") : icon("person"), h("strong", null, row.character),
    h("small", { class: failed && !launching ? "error" : null }, says));
}

function pairingCard() {
  const input = h("input", { type: "password", autocomplete: "off", placeholder: "Pairing token", "aria-label": "Pairing token" });
  return h("form.connect-card", {
    onsubmit: (event) => {
      event.preventDefault();
      token = input.value.trim();
      if (!token) return;
      saveToken(token);
      state = "loading";
      refresh();
    },
  }, h("h1", null, "Pair this browser"),
  h("p", null, token ? "That token wasn't accepted. Paste the one Vellum printed when it started." : "Open the link that Vellum printed when it started, or paste its token here."),
  input, h("button.button.primary", { type: "submit" }, "Pair"));
}

function partyNode({ leader, members }) {
  return h("section.party", { class: leader === null ? null : "together" },
    leader === null ? null : h("h2", null, leader ? `With ${leader}` : "In a group"),
    members.map((peer) => cardFor(peer).el));
}

let shape = "";
let queued = false;

function schedule() {
  if (queued) return;
  queued = true;
  setTimeout(() => { queued = false; draw(); }, 60);
}

function draw() {
  $("note").textContent = state === "network" ? "Can't reach Vellum. Trying again…" : "";
  const list = [...peers.values()].sort((a, b) => a.character.localeCompare(b.character) || a.port - b.port);
  const groups = groupPeers(list);
  for (const { leader, members } of groups) {
    for (const peer of members) {
      peer.company = leader === null ? "" : !leader ? "In a group" : leader === peer.character ? "Leading" : `With ${leader}`;
    }
  }
  // By name whether logged in or not, so a card keeps its place as it comes up.
  const places = [
    ...groups.map((group) => ({ name: group.members[0].character, node: () => partyNode(group) })),
    ...offline.map((row) => ({ name: row.character, node: () => awayCard(row) })),
  ].sort((a, b) => a.name.localeCompare(b.name));
  const idle = offline.filter((row) => !launches.has(row.session));
  $("launch-all").hidden = !idle.length || state === "forbidden";
  $("launch-all").textContent = idle.length > 1 || !list.length ? "Launch all" : `Launch ${idle[0]?.character}`;
  // Rebuild only when who is where changes; otherwise update in place.
  const next = JSON.stringify([state === "forbidden" ? "pair" : state === "loading",
    groups.map((group) => [group.leader, group.members.map((peer) => peer.port)]), offline, [...launches].map(([session, { open }]) => [session, open]), [...refusals], token]);
  if (next !== shape) {
    shape = next;
    if (state === "forbidden") wall.replaceChildren(pairingCard());
    else {
      wall.replaceChildren(
        ...places.map(({ node }) => node()),
        ...(list.length || offline.length || state === "loading" || state === "network" ? [] : [
          h("div.connect-card", null, h("h1", null, "Nobody is playing"), h("p", null, "Characters appear here once Vellum is running for them.")),
        ]));
    }
  }
  for (const peer of list) cardFor(peer).paint();
}

$("launch-all").addEventListener("click", launchAll);
$("options").append(icon("gear"));
$("options").addEventListener("click", () => {
  openMenu($("options"), [{ heading: "Show on cards" }, ...OPTIONS.map(([key, label]) => ({
    label, checked: options[key], keep: true,
    run: () => {
      const wallPatch = { wall: { [key]: !options[key] } };
      options = mergePatch({ wall: options }, wallPatch).wall;
      [...peers.values()].find((peer) => peer.connected)?.send("lumen_config_put", { request_id: 2, scope: "global", patch: wallPatch });
      schedule();
    },
  }))]);
});

setInterval(() => { if (!document.hidden) for (const peer of peers.values()) peer.card?.tick(); }, 250);
setInterval(() => { if (!document.hidden && state !== "forbidden") refresh(); }, LIST_MS);
document.addEventListener("visibilitychange", () => { if (!document.hidden) refresh(); });
refresh();
