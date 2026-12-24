/** Lumen: wires the session to the workspace, footer, menus and keyboard. */
import DesktopInteractionCoordinator from "../despana/interactions.js";
import { DesktopMacros } from "../despana/macros.js";
import { Completer } from "./complete.js";
import { SharedConfig } from "./config.js";
import { thisDevice } from "./device.js";
import { chooseDoll, dollPath, groupStyles } from "./dolls.js";
import { ConnectScreen, LichWindows, expandPanel, openSettings, settingsPages } from "./dialogs.js";
import { h, icon } from "./dom.js";
import { GameSession } from "./game-session.js";
import { actionIcon, buttonIcon } from "./icons.js";
import { boundTo, eventKey, keyOf, showKey } from "./keys.js";
import { closeMenu, openMenu, openPalette } from "./menus.js";
import { PANELS, macroGroups, pickGroup, runMacro } from "./panels.js";
import { Prefs, readJson, writeJson } from "./prefs.js";
import { QuickLayer, resolveButtons, savedForm } from "./quick.js";
import { CONDITIONS, SHORT_VITALS, streamLabel } from "./streams.js";
import { Workspace } from "./workspace.js";

const $ = (id) => document.getElementById(id);
const HISTORY_LIMIT = 200;
const NUMPAD = {
  Numpad1: "southwest", Numpad2: "south", Numpad3: "southeast", Numpad4: "west", Numpad5: "out",
  Numpad6: "east", Numpad7: "northwest", Numpad8: "north", Numpad9: "northeast", Numpad0: "down", NumpadDecimal: "up",
};
const VITALS = Object.keys(SHORT_VITALS);

const device = thisDevice();
const onPhone = device === "mobile";
const prefs = new Prefs(device);
prefs.apply();

let view = null;
let clockOffset = 0;
let playable = false;
let interaction = null;

const session = new GameSession({ location: window.location, storage: window.localStorage });
if (/(?:^#|&)token=/i.test(location.hash)) history.replaceState(null, "", location.pathname + location.search);

function toast(text, tone = "") {
  const node = h("div.toast", { class: tone, role: tone === "error" ? "alert" : "status" }, text);
  const host = $("toasts");
  host.append(node);
  // Showing it again lifts it above any dialog opened since.
  if (host.matches(":popover-open")) host.hidePopover();
  host.showPopover();
  setTimeout(() => {
    node.remove();
    if (!host.childElementCount) host.hidePopover();
  }, tone === "error" ? 6000 : 3200);
}

const roomBar = h("button.room-bar", { title: "Show the room", onclick: () => ctx.workspace.reveal("room") });

/** What panels, menus and dialogs may use. */
const ctx = {
  device, prefs, session, roomBar, toast,
  config: null,
  streamCatalog: new Map(),
  view: () => view,
  serverNow: () => Date.now() / 1000 + clockOffset,
  streamLabel: (id) => streamLabel(id, ctx.streamCatalog),
  assetUrl: (path) => `../${path}${path.includes("?") ? "&" : "?"}token=${encodeURIComponent(session.token)}`,
  dispatch: (intent) => session.dispatch(intent),
  openDialog: (page) => openSettings(ctx, page),
  expandPanel: (id) => expandPanel(ctx, id),
  send(text) {
    try {
      interaction.submit(text);
      return true;
    } catch (error) {
      toast(playable ? error.message : "Not connected to the game", "error");
      return false;
    }
  },
  insert(text, submit) {
    if (submit) {
      ctx.send(text);
      return;
    }
    input.value = text;
    input.focus();
    paintHint();
  },
  clientAction(action) {
    const targets = { "open:room": "room", "open:players": "room", "open:spells": "spells", "open:inv": "inventory", "open:map": "map" };
    if (targets[action]) ctx.workspace.reveal(targets[action]);
    else if (action === "focus:input") input.focus();
    else if (action === "shell:characters") location.href = "characters";
  },
  onlayout: () => paintChrome(),
};

interaction = new DesktopInteractionCoordinator({
  dispatch: (intent) => session.dispatch(intent),
  submit: (command) => session.dispatch({ kind: "submit-text", text: command }),
  isOnline: () => playable,
  openUrl: (url) => window.open(url, "_blank", "noopener,noreferrer"),
  reserveUrl() {
    const target = window.open("about:blank", "_blank");
    if (!target) return null;
    target.opener = null;
    return { navigate: (url) => target.location.replace(url), close: () => { if (!target.closed) target.close(); } };
  },
});

ctx.macros = new DesktopMacros({
  dispatch: (intent) => session.dispatch(intent),
  isOnline: () => playable,
  confirm: (text) => window.confirm(text),
  status: (text) => { if (!text.startsWith("Sent")) toast(text, "error"); },
});

// ---- Settings shared through the host ------------------------------------------------

const config = new SharedConfig((type, data) => session.request(type, data));
ctx.config = config;
config.onrefused = (error) => toast(`Settings weren't saved: ${error.message}`, "error");
prefs.save = (patch) => config.patch("global", patch);

config.listeners.add(() => {
  const shared = config.get("global");
  // Settings from before the host kept them move there once.
  const missing = prefs.stored ? ["appearance", "desktop"].filter((section) => !shared[section]) : [];
  if (missing.length) config.patch("global", Object.fromEntries(missing.map((section) => [section, prefs.shared()[section]])));
  prefs.adopt(config.get("global"));
  if (config.isFor(character)) workspace.adopt(config.get("character"));
  paintQuick();
  workspace.redraw("injuries");
});

/** What "Reset layout" goes back to, and what a new character starts with. */
function keepLayout(scope) {
  if (!config.canSave(scope)) {
    toast("The settings haven't arrived yet. Try again in a moment.", "error");
    return;
  }
  config.patch(scope, { defaultLayout: workspace.layout });
  toast(scope === "global" ? "New characters will start with these windows" : `${character}'s layout resets to these windows from now on`);
}

let askedAt = -Infinity;
const loadConfig = () => {
  askedAt = performance.now();
  return config.load().catch(() => { /* asked again below */ });
};

/** At a login the page can be here before the host knows who is playing. */
function settleConfig() {
  const settled = config.characterName && (!character || config.isFor(character));
  if (view?.connection.status === "connected" && !settled && performance.now() - askedAt > 1000) loadConfig();
}

// ---- Injury dolls ------------------------------------------------------------------------

let dollsAsked = false;
ctx.dolls = {
  styles: new Map(),
  choice: () => config.get("character").doll,
  current: () => chooseDoll(ctx.dolls.choice(), view?.charInfo.profession, ctx.dolls.styles),
  choose(change) {
    config.patch("character", { doll: change });
    workspace.redraw("injuries");
  },
};

async function loadDolls() {
  if (dollsAsked) return;
  dollsAsked = true;
  try {
    const reply = await fetch(ctx.assetUrl("dolls.json"));
    if (!reply.ok) throw new Error(`HTTP ${reply.status}`);
    const dolls = (await reply.json()).map((doll) => ({ ...doll, src: ctx.assetUrl(dollPath(doll)) }));
    ctx.dolls.styles = groupStyles(dolls);
    workspace.redraw("injuries");
  } catch {
    // The drawn figure does the job; the next connection tries again.
    dollsAsked = false;
  }
}

// ---- The phone's floating buttons --------------------------------------------------------

const quickLayer = new QuickLayer({
  onrun: (button, node) => runMacro(button, ctx, node),
  onmove: (buttons) => ctx.phone.setButtons(buttons),
  onhold: () => ctx.phone.arrange(true),
});
const arrangeBar = h("div.arrange-bar", { hidden: true }, h("span", null, "Drag the buttons into place"),
  h("button.button.primary", { onclick: () => ctx.phone.arrange(false) }, "Done"));

ctx.phone = {
  layer: h("div.quick-host", null, quickLayer.el, arrangeBar),
  buttons: () => resolveButtons(config.get("character").phone?.buttons, view?.macros),
  setButtons(buttons) {
    config.patch("character", { phone: { buttons: savedForm(buttons) } });
    paintQuick();
  },
  arrange(on) {
    if (on) workspace.showStory();
    quickLayer.arrange(on);
    arrangeBar.hidden = !on;
  },
};

function paintQuick() {
  if (onPhone && config.characterName) quickLayer.update(ctx.phone.buttons());
}

const input = $("command");
ctx.workspace = new Workspace($("workspace"), ctx);
const { workspace } = ctx;
const connectScreen = new ConnectScreen($("connect"), ctx);
const lichWindows = new LichWindows(ctx);

// ---- Links in game text ------------------------------------------------------------

let linkMenu = null;

function activateLink(node) {
  try {
    const effect = interaction.activate(node._link);
    if (effect.type !== "pending-menu") return;
    const { noun, text } = node._link;
    // The previous menu's close event can arrive after this tap; it must not
    // cancel the request that replaced it.
    const waiting = openMenu(node, [{ heading: "Asking the game…" }], {
      title: text || noun,
      onclose: () => { if (linkMenu === waiting) interaction.close(); },
    });
    linkMenu = waiting;
    setTimeout(() => {
      if (waiting === linkMenu && waiting?.el.isConnected && !waiting.answered) waiting.setItems([{ heading: "No answer from the game" }]);
    }, 5000);
  } catch (error) {
    toast(playable ? error.message : "Not connected to the game", "error");
  }
}

function receiveLinkMenu(reply) {
  let effect;
  try {
    effect = interaction.receiveMenu(reply);
  } catch (error) {
    toast(error.message, "error");
    return;
  }
  if (effect.type !== "menu" || !linkMenu?.el.isConnected) return;
  const { requestId, items } = effect.menu;
  linkMenu.answered = true;
  const rows = items.map((item, index) => {
    if (item.disabled) return { heading: item.text };
    if (!item.command || /^(?:__|action:|menu:)/.test(item.command)) return null;
    const { command } = item;
    return {
      label: item.text,
      icon: actionIcon(item.text, item.text),
      run: () => {
        // Closing the menu released the coordinator's claim; the command is
        // the server's own, so it goes out as an ordinary one.
        try { interaction.pick({ requestId, index }); } catch { ctx.send(command); }
      },
    };
  }).filter(Boolean);
  linkMenu.setItems(rows.some((row) => row.run) ? rows : [{ heading: "Nothing to do with that" }]);
}

document.addEventListener("click", (event) => {
  const link = event.target.closest?.(".link");
  if (link?._link && !String(getSelection())) {
    event.preventDefault();
    activateLink(link);
  }
});

// ---- Footer and top bar --------------------------------------------------------------

const vitals = Object.fromEntries(VITALS.map((id) => {
  const value = h("b");
  const el = h("div.vital", { dataset: { vital: id } }, h("span", { dataset: { short: SHORT_VITALS[id] } }, id), value);
  $("vitals").append(el);
  return [id, { el, value }];
}));

const DIRECTIONS = ["nw", "n", "ne", "w", "out", "e", "sw", "s", "se"];
const compass = $("compass");
for (const exit of DIRECTIONS) {
  compass.append(h("button", { dataset: { exit }, title: exit, "aria-label": `Go ${exit}`, onclick: () => ctx.send(exit) },
    exit === "out" ? "out" : icon("arrow")));
}
compass.append(h("div.vertical", null, ["up", "down"].map((exit) => h("button", {
  dataset: { exit }, title: exit, "aria-label": `Go ${exit}`, onclick: () => ctx.send(exit),
}, icon("arrow")))));

function paintVitals() {
  const order = prefs.get("vitalsOrder");
  const bars = $("vitals");
  if (order.some((id, at) => bars.children[at] !== vitals[id].el)) bars.append(...order.map((id) => vitals[id].el));
  for (const id of VITALS) {
    const absolute = view.minivitals.find((entry) => entry.id === id);
    const percent = absolute?.max ? (absolute.value / absolute.max) * 100 : view.vitals[id];
    const { el, value } = vitals[id];
    el.style.setProperty("--fill", `${Math.max(0, Math.min(100, percent))}%`);
    el.classList.toggle("low", percent < 34);
    value.textContent = absolute ? `${absolute.value}/${absolute.max}` : `${view.vitals[id]}%`;
    el.title = `${id}: ${Math.round(percent)}%`;
  }
}

function paintConditions() {
  const active = CONDITIONS.filter(([id]) => view.indicators[id]);
  $("conditions").replaceChildren(...active.map(([, label, tone]) => h("span.chip", { class: tone }, label)));
}

/** A phone's title: who this is, then where they are. */
function paintPlace() {
  const name = view.character || view.session?.character || "Lumen";
  $("place").replaceChildren(name, view.room.name ? h("small", null, view.room.name) : "");
}

function paintRoom() {
  const exits = new Set(view.room.exits.map((exit) => exit.toLowerCase()));
  for (const button of compass.querySelectorAll("[data-exit]")) button.disabled = !playable || !exits.has(button.dataset.exit);
  const uid = /u\d+/.exec(view.room.id || "")?.[0];
  const lich = view.mapState.room ?? /^\d+/.exec(view.room.id || "")?.[0];
  roomBar.replaceChildren(h("strong", null, view.room.name || ""),
    lich ? h("span", null, `Lich ${lich}`) : "", uid ? h("span", null, uid) : "");
  paintPlace();
}

function paintHeldItems() {
  if (onPhone) {
    // Only what is held, in a word each: it shares a line with the conditions.
    const { left, right, leftNoun, rightNoun } = view.hands;
    const hand = (slot, item, noun) => (item && item !== "Empty"
      ? h("span", { title: item }, h("small", null, slot), noun || item.split(" ").at(-1)) : null);
    $("held").replaceChildren(...[hand("R", right, rightNoun), hand("L", left, leftNoun)].filter(Boolean));
    return;
  }
  const held = (item) => (item && item !== "Empty" ? item : "—");
  $("held").replaceChildren(
    h("span", null, h("small", null, "R"), held(view.hands.right)),
    h("span", null, h("small", null, "L"), held(view.hands.left)),
    view.preparedSpell && view.preparedSpell !== "None" ? h("span.spell", null, h("small", null, "S"), view.preparedSpell) : "",
  );
}

let railKey = "";
function paintRail() {
  const groups = macroGroups(view);
  const group = groups.find(({ name }) => name === prefs.get("macroGroup")) || groups[0];
  const key = JSON.stringify([group, groups.length]);
  if (key === railKey) return;
  railKey = key;
  const set = h("button.rail-set", { "aria-label": "Choose action set", onclick: () => pickGroup(set, ctx) }, icon("bolt"), icon("chevron"));
  $("rail").replaceChildren(set, ...(group?.buttons || []).map((button) => {
    const node = h("button", { style: { "--tone": button.color }, onclick: () => runMacro(button, ctx, node) }, button.label);
    return node;
  }));
}

const roundtime = { until: 0, span: 1 };
function readTimers() {
  const { roundtimeEnd, casttimeEnd, serverTime } = view.timers;
  if (serverTime) clockOffset = serverTime - Date.now() / 1000;
  const until = Math.max(roundtimeEnd || 0, casttimeEnd || 0);
  if (until !== roundtime.until) {
    roundtime.until = until;
    roundtime.span = Math.max(1, until - ctx.serverNow());
  }
  roundtime.label = (casttimeEnd || 0) > (roundtimeEnd || 0) ? "Cast" : "Round";
}

function paintTimer() {
  const left = Math.max(0, roundtime.until - ctx.serverNow());
  const bar = $("roundtime");
  bar.classList.toggle("running", left > 0);
  if (left > 0) {
    bar.dataset.kind = roundtime.label;
    bar.style.setProperty("--fill", `${Math.min(100, (left / roundtime.span) * 100)}%`);
    $("roundtime-text").textContent = `${roundtime.label} ${Math.ceil(left)}s`;
  }
}

function paintChrome() {
  if (!view) return;
  const { status, attempt } = view.connection;
  const game = view.session?.session_control ? view.session.state : "connected";
  const state = status !== "connected" ? status : game;
  playable = status === "connected" && game === "connected";
  const name = view.character || view.session?.character;
  $("who").textContent = name || "Lumen";
  document.title = name ? `${name} · Lumen` : "Lumen";
  paintPlace();
  const link = $("link");
  link.dataset.state = playable ? "up" : /connecting|authenticating|synchronizing|launching/.test(state) ? "wait" : "down";
  link.title = playable ? "Connected" : `${state}${attempt ? ` (try ${attempt})` : ""}`;
  link.querySelector("span").textContent = playable ? "" : state === "reconnecting" ? "Reconnecting" : state;
  input.placeholder = playable ? "Enter a command" : "Waiting for the game…";
  $("send").disabled = !playable;
}

const FOOTER = [
  [["vitals", "minivitals"], paintVitals],
  [["indicators"], paintConditions],
  [["room", "mapState", "session"], paintRoom],
  [["hands", "preparedSpell"], paintHeldItems],
  [["macros"], paintRail],
  [["macros"], paintQuick],
  [["timers"], () => { readTimers(); paintTimer(); }],
];

// ---- Applying session events, at most once a frame -------------------------------------

let pending = new Set();
let everything = false;
let scheduled = false;

function schedule() {
  if (scheduled) return;
  scheduled = true;
  // A hidden page gets no animation frames, but its title and badges count.
  if (document.hidden) setTimeout(flush, 200);
  else requestAnimationFrame(flush);
}

function flush() {
  scheduled = false;
  const slices = everything ? null : pending;
  pending = new Set();
  everything = false;
  paintChrome();
  for (const [keys, paint] of FOOTER) if (!slices || keys.some((key) => slices.has(key))) paint();
  workspace.invalidate(slices);
  workspace.flush();
}

async function loadStreamCatalog() {
  try {
    const { streams, commands: known } = await session.request("streams_get");
    dotCommands = known || [];
    ctx.streamCatalog = new Map(streams.map((stream) => [stream.id, stream.label]));
  } catch {
    // Built-in names and the streams seen so far still fill the pull-downs.
  }
}

function receive(event) {
  view = event.state;
  const name = view.character || view.session?.character;
  if (name) adoptCharacter(name);
  switch (event.type) {
    case "text":
      pending.add(`stream:${event.stream}`);
      workspace.noteText(event.stream, event.line);
      connectScreen.noteText(event.line);
      break;
    case "state":
      for (const slice of event.changed) pending.add(slice);
      if (event.changed.includes("macros")) ctx.macros.update(view.macros);
      if (event.changed.includes("timers")) readTimers();
      break;
    case "snapshot":
      everything = true;
      loadStreamCatalog();
      loadConfig();
      loadDolls();
      lichWindows.resubscribe();
      paintLichMenu();
      break;
    case "gap":
      for (const stream of workspace.streamViews()) stream.gap = stream.stream === "main";
      break;
    case "reset":
      everything = true;
      closeMenu();
      break;
    case "connection":
      pending.add("session");
      break;
    case "menu": receiveLinkMenu(event.menu); break;
    case "open-url": interaction.receiveOpenUrl(event.url); break;
    case "lumen_config": config.receive(event.payload); break;
    case "map-locations":
    case "map-browse": workspace.panel("map").instance.receive(event); break;
    case "profiles": connectScreen.receiveProfiles(event.payload.list || []); break;
    case "error": if (event.error.code !== "transport") console.warn("Session:", event.error.message); break;
    default: if (event.type.startsWith("webui_")) {
      lichWindows.receive(event);
      paintLichMenu();
    }
  }
  paintChrome();
  if (!playable) interaction?.cancelPendingUrls();
  document.body.classList.toggle("offline", connectScreen.update(view));
  schedule();
}

// ---- The command line --------------------------------------------------------------------

let character = null;
let commands = [];
let cursor = 0;
let draft = "";
/** The client's own commands, such as ".reload", for Tab to complete. */
let dotCommands = [];
const completer = new Completer();
const completionSources = () => ({ commands: dotCommands, history: commands });

/** Show, faintly, what Tab would add to the command line. */
function paintHint() {
  const text = input.value;
  const atEnd = input.selectionStart === text.length && input.selectionEnd === text.length;
  const rest = atEnd ? completer.hint(text, completionSources()) : "";
  $("tab-key").classList.toggle("idle", !rest);
  const hint = $("command-hint");
  // A line too long for the box scrolls, and the hint could not line up.
  hint.hidden = !rest || input.scrollWidth > input.clientWidth;
  if (hint.hidden) return;
  // One by one: the `font` shorthand reads as "" once ligatures are turned off.
  const { fontFamily, fontSize, fontWeight, fontStyle, letterSpacing } = getComputedStyle(input);
  Object.assign(hint.style, { fontFamily, fontSize, fontWeight, fontStyle, letterSpacing, left: `${input.offsetLeft}px`, width: `${input.offsetWidth}px` });
  hint.children[0].textContent = text;
  hint.children[1].textContent = rest;
}

function adoptCharacter(name) {
  if (name === character) return;
  character = name;
  const stored = readJson(`lumen-history:${name}`);
  commands = Array.isArray(stored) ? stored.filter((entry) => typeof entry === "string") : [];
  cursor = commands.length;
  workspace.setCharacter(name);
  if (config.isFor(name)) workspace.adopt(config.get("character"));
}

function clearLine() {
  input.value = "";
  draft = "";
  cursor = commands.length;
  completer.reset();
  paintHint();
}

function recall(step) {
  if (!commands.length) return;
  if (cursor === commands.length) draft = input.value;
  cursor = Math.max(0, Math.min(commands.length, cursor + step));
  input.value = cursor === commands.length ? draft : commands[cursor];
  input.setSelectionRange(input.value.length, input.value.length);
  paintHint();
}

function complete(step) {
  input.value = completer.next(input.value, step, completionSources());
  input.setSelectionRange(input.value.length, input.value.length);
  cursor = commands.length;
  paintHint();
}

$("command-form").addEventListener("submit", (event) => {
  event.preventDefault();
  // An empty Enter repeats the last command, as MUD clients do.
  const text = input.value.trim() || commands.at(-1);
  if (!text || !ctx.send(text)) return;
  if (commands.at(-1) !== text) commands = [...commands, text].slice(-HISTORY_LIMIT);
  clearLine();
  if (character) writeJson(`lumen-history:${character}`, commands);
  workspace.panels.get("stream:main")?.instance.follow();
});

input.addEventListener("keydown", (event) => {
  if (event.key === "Escape") clearLine();
});
input.addEventListener("input", () => {
  // An edited line is a new one: Up starts from the newest command again.
  cursor = commands.length;
  paintHint();
});
for (const type of ["keyup", "click", "select", "focus"]) input.addEventListener(type, paintHint);

// The phone's Tab key must not take the focus, or the keyboard would close.
for (const type of ["pointerdown", "mousedown", "touchstart"]) {
  $("tab-key").addEventListener(type, (event) => event.preventDefault(), { passive: false });
}
$("tab-key").addEventListener("touchend", (event) => {
  // Cancelling touchstart also cancels the click on iOS.
  event.preventDefault();
  complete(1);
});
$("tab-key").addEventListener("click", () => complete(1));

const toggleSide = (side) => (workspace.mode === "compact" ? workspace.openDrawer(side) : workspace.toggleZone(side));

const KEY_ACTIONS = {
  left: () => toggleSide("left"),
  right: () => toggleSide("right"),
  top: () => { if (workspace.mode !== "compact") workspace.toggleZone("top"); },
  map: () => ctx.expandPanel("map"),
  search: () => palette(),
  settings: () => ctx.openDialog(),
  command: () => input.focus(),
};

/** Run what the player bound to this key in Settings > Keybinds, if anything. */
function pressKey(event) {
  if (event.target !== input && event.target.closest?.("input, textarea, select, [contenteditable]")) return false;
  const bound = boundTo(eventKey(event), { keys: prefs.get("keys"), keyCommands: prefs.get("keyCommands") });
  if (!bound) return false;
  event.preventDefault();
  if (event.repeat) return true;
  if (bound.id) KEY_ACTIONS[bound.id]();
  else ctx.send(bound.command);
  return true;
}

document.addEventListener("keydown", (event) => {
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    if (!document.querySelector("dialog[open]")) palette();
    return;
  }
  const blocked = Boolean(document.querySelector("dialog[open], .menu:popover-open")) || !$("connect").hidden;
  if (!blocked && pressKey(event)) return;
  if (ctx.macros.handleKey(event, { commandInput: input, blocked }) || blocked) return;
  const elsewhere = event.target !== input && event.target.closest?.("input, textarea, select, [contenteditable]");
  if (elsewhere || event.isComposing) return;
  if (event.key === "Escape" && workspace.drawer) {
    workspace.closeDrawer();
    return;
  }
  const plain = !event.metaKey && !event.ctrlKey && !event.altKey;
  if (plain && NUMPAD[event.code] && prefs.get("numpad")) {
    event.preventDefault();
    if (!event.repeat) ctx.send(NUMPAD[event.code]);
  } else if (plain && (event.key === "Tab" || (!event.shiftKey && ["ArrowUp", "ArrowDown"].includes(event.key)))) {
    // These work the command line wherever the last click left the focus.
    event.preventDefault();
    event.stopPropagation();
    const wasFocused = document.activeElement === input;
    input.focus();
    if (event.key === "Tab") complete(event.shiftKey ? -1 : 1);
    else if (event.key === "ArrowDown" && wasFocused && cursor === commands.length) clearLine();
    else recall(event.key === "ArrowUp" ? -1 : 1);
  } else if (event.key === "PageUp" || event.key === "PageDown") {
    event.preventDefault();
    workspace.panels.get("stream:main")?.instance.page(event.key === "PageUp" ? -1 : 1);
  } else if (event.key === "Enter" && event.target._link) {
    event.preventDefault();
    activateLink(event.target);
  } else if (plain && event.key.length === 1 && event.target !== input && !event.target.closest?.("button, summary, [role=separator]")) {
    // Typing anywhere goes to the command line; the key itself follows focus.
    input.focus();
  }
}, true);

// ---- Menus ----------------------------------------------------------------------------------

function windowItems() {
  const toggle = (id, title, name) => ({
    label: title, icon: name, checked: workspace.isOpen(id),
    run: () => (workspace.isOpen(id) ? workspace.close(id) : workspace.reveal(id)),
  });
  const streams = workspace.streamIds().filter((id) => id !== "main");
  return [
    { heading: "Panels" },
    ...PANELS.map((panel) => toggle(panel.id, panel.title, panel.icon)),
    { separator: true },
    { label: "Game streams", icon: "layers", filter: "Find a stream", items: streams.map((id) => toggle(`stream:${id}`, ctx.streamLabel(id), "speech")) },
    ...(workspace.mode === "compact" ? [] : [
      { heading: "Areas" },
      ...[["left", "Left column"], ["top", "Top row"], ["right", "Right column"]].map(([zone, label]) => ({
        label, checked: !workspace.layout.collapsed.includes(zone), hint: showKey(keyOf(zone, prefs.get("keys"))), run: () => workspace.toggleZone(zone),
      })),
      { label: "Reset layout", icon: "refresh", run: () => workspace.reset() },
      {
        label: "Make this layout the default", icon: "window", items: [
          { label: `For ${character || "this character"}`, icon: "person", run: () => keepLayout("character") },
          { label: "For new characters", icon: "plus", run: () => keepLayout("global") },
        ],
      },
    ]),
  ];
}

function gameItems() {
  const say = (label, command, name) => ({ label, icon: name || actionIcon(label, command), hint: command, run: () => ctx.send(command) });
  return [
    say("Look around", "look"), say("Health", "health"), say("Experience", "experience"), say("Skills", "skills"),
    say("Inventory", "inventory"), say("Spells known", "spell", "book"), say("Who's here", "who", "people"),
    { separator: true },
    { label: "Skill goals", icon: "star", hint: "opens play.net", run: () => ctx.send("goals") },
    say("Reload settings files", ".reload", "refresh"),
  ];
}

function sessionItems() {
  return [
    { label: "All characters", icon: "people", run: () => { location.href = "characters"; } },
    { label: "Reconnect", icon: "refresh", run: () => ctx.send(".reconnect") },
    { separator: true },
    { label: "Exit and log out", icon: "logout", danger: true, disabled: !playable, run: () => {
      if (confirm(`Log ${character || "this character"} out of the game?`)) session.dispatch({ kind: "exit-and-logout" });
    } },
  ];
}

const settingsItems = () => settingsPages(device).map((page) => ({ label: page.title, icon: page.icon, run: () => ctx.openDialog(page.id) }));

/** Windows that Lich scripts drew for the browser. The menu hides when there are none. */
const lichItems = () => lichWindows.menuItems();

const MENUS = [
  ["Game", "scroll", gameItems],
  ["Windows", "window", windowItems],
  ["Lich", "bolt", lichItems],
  ["Settings", "gear", settingsItems],
  ["Session", "person", sessionItems],
];

for (const [title, , items] of MENUS) {
  const button = h("button", { "aria-haspopup": "menu", onclick: () => openMenu(button, items(), { title: "" }) }, title);
  // With one menu open, sliding along the bar opens the next, like a desktop app.
  button.addEventListener("pointerenter", (event) => {
    if (event.pointerType === "mouse" && $("menubar").querySelector('[aria-expanded="true"]') && button.getAttribute("aria-expanded") !== "true") button.click();
  });
  if (title === "Lich") button.id = "lich-menu";
  $("menubar").append(button);
}

function paintLichMenu() {
  $("lich-menu").hidden = !lichItems().length;
}
ctx.onwindows = paintLichMenu;
paintLichMenu();

function palette() {
  const nested = MENUS.flatMap(([group, , items]) => items().flatMap((item) => (item.items ? item.items : [item]))
    .filter((item) => item.run && !item.disabled).map((item) => ({ ...item, group })));
  const macros = ctx.macros.entries.map(({ button }) => ({
    label: button.label, icon: buttonIcon(button), group: "Action", run: () => runMacro(button, ctx, input),
  }));
  openPalette([...macros, ...nested], (text) => ctx.send(text));
}

$("menu-button").addEventListener("click", () => openMenu($("menu-button"),
  [{ label: "Search everything", icon: "search", run: palette }, { separator: true },
    // A phone has few settings and session entries; list them outright.
    ...MENUS.filter(([label]) => label !== "Lich" || lichItems().length).flatMap(([label, name, items]) => (onPhone && ["Settings", "Session"].includes(label)
      ? [{ separator: true }, ...items()] : [{ label, icon: name, items: items() }]))], { title: "Menu" }));
$("palette-button").addEventListener("click", palette);
if (!/Mac|iP/.test(navigator.platform)) $("palette-button").querySelector("kbd").textContent = "Ctrl K";
$("place").addEventListener("click", () => workspace.reveal("room"));
$("left-button").addEventListener("click", () => toggleSide("left"));
$("right-button").addEventListener("click", () => toggleSide("right"));
$("compass-button").addEventListener("click", () => {
  const open = compass.classList.toggle("shown");
  $("compass-button").setAttribute("aria-pressed", String(open));
});

// ---- Housekeeping ------------------------------------------------------------------------------

let repaintTimer = 0;
prefs.listeners.add((changed) => {
  if (changed.some((key) => ["theme", "customBase", "colorWindow", "storyColor"].includes(key))) {
    // A colour picker reports every step of a drag; repaint once it rests.
    clearTimeout(repaintTimer);
    repaintTimer = setTimeout(() => { for (const stream of workspace.streamViews()) stream.repaint(view); }, 120);
  }
  if (changed.some((key) => ["windows", "theme", "customBase"].includes(key))) workspace.styleText();
  if (changed.some((key) => ["size", "font", "terminalFont", "theme", "windows"].includes(key))) for (const stream of workspace.streamViews()) stream.settle();
  if (changed.includes("buttonSize")) quickLayer.place();
  everything = true;
  schedule();
});

document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    config.flush();
    return;
  }
  // Another character's page may have changed what everyone shares.
  if (config.loaded) loadConfig();
  for (const entry of workspace.visible()) workspace.unread.delete(entry.id);
  workspace.paintBadges();
  schedule();
});

// On iOS the keyboard covers the page; size to what is visible while it is
// up. Otherwise the stylesheet's height stands: a measured one can be stale
// or, in an installed app, leave out the strip behind the status bar.
visualViewport?.addEventListener("resize", () => {
  const root = document.documentElement;
  const covered = innerHeight - visualViewport.height * visualViewport.scale;
  root.classList.toggle("keyboard", covered > 120);
  if (covered > 120) root.style.setProperty("--viewport", `${visualViewport.height}px`);
  else root.style.removeProperty("--viewport");
  scrollTo(0, 0);
});

setInterval(() => {
  if (!view || document.hidden) return;
  paintTimer();
}, 100);
setInterval(() => {
  settleConfig();
  if (!document.hidden) workspace.tick();
}, 1000);

session.subscribe((event) => {
  // The session swallows listener errors; say so here instead of nowhere.
  try {
    receive(event);
  } catch (error) {
    console.error(`Handling ${event.type} failed`, error);
  }
});
if (onPhone) {
  $("left-button").replaceChildren(icon("bolt"));
  $("right-button").replaceChildren(icon("person"));
  $("left-button").title = $("left-button").ariaLabel = "Quick buttons";
  $("right-button").title = $("right-button").ariaLabel = "Character and injuries";
}
session.connect();
if (matchMedia("(pointer: fine)").matches) input.focus();
