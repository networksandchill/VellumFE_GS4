// Browser terminal for one TUI host session.
//
// Binary websocket frames carry raw terminal bytes both ways; text frames
// carry JSON control messages (auth/resize/start/stop, hello/attached/exit).
// The host keeps the session alive across disconnects and repaints the
// whole screen on every (re)attach, so reconnecting is just connecting.

import { token, adoptHashToken, rootUrl, wsUrl } from "./common.js";
import { arrow, fkey, NAV, applyModifiers, modifyNav } from "./keys.js";
import { startPopups } from "./popups.js";

adoptHashToken();
const root = rootUrl();
const session = decodeURIComponent(location.pathname.split("/t/")[1] || "").replace(/\/+$/, "");
const params = new URLSearchParams(location.search);
const engine = params.get("engine") === "ghostty" ? "ghostty" : "xterm";

const $ = (id) => document.getElementById(id);
const statusEl = $("status");
const overlay = $("overlay");
document.title = `${session} · VellumFE`;
$("name").textContent = session;

const prefs = {
  get fontSize() { return Number(localStorage.getItem("vellum-tui-font") || (matchMedia("(pointer: coarse)").matches ? 12 : 15)); },
  set fontSize(v) { localStorage.setItem("vellum-tui-font", String(v)); },
  get keys() { const v = localStorage.getItem("vellum-tui-keys"); return v === null ? matchMedia("(pointer: coarse)").matches : v === "1"; },
  set keys(v) { localStorage.setItem("vellum-tui-keys", v ? "1" : "0"); },
  get bar() { return localStorage.getItem("vellum-tui-bar") !== "0"; },
  set bar(v) { localStorage.setItem("vellum-tui-bar", v ? "1" : "0"); },
};

// Nerd Font first: bars, the injury doll and other widgets use its glyphs.
// `?font=Name` tries another installed font ahead of it.
const FONT_PARAM = params.get("font");
const FONT = [FONT_PARAM && JSON.stringify(FONT_PARAM), '"VellumFE Nerd Mono"', '"Symbols Nerd Font Mono"', "Menlo", "Consolas", "monospace"]
  .filter(Boolean).join(", ");
// Ghostty's "0x96f" theme with palette 4/12 overridden, as in the
// Ghostty config this replaces, so colors match the native terminal.
const THEME = {
  background: "#262427", foreground: "#fcfcfa",
  cursor: "#fcfcfa", cursorAccent: "#000000",
  selectionBackground: "#fcfcfa", selectionForeground: "#262427",
  black: "#262427", red: "#ff666d", green: "#b3e03a", yellow: "#ffc739",
  blue: "#61afef", magenta: "#a392e8", cyan: "#9deaf6", white: "#fcfcfa",
  brightBlack: "#545452", brightRed: "#ff7e83", brightGreen: "#bee55e", brightYellow: "#ffd05e",
  brightBlue: "#82cfff", brightMagenta: "#b0a3eb", brightCyan: "#acedf8", brightWhite: "#fcfcfa",
};

// xterm measures a cell once, at open: the font has to be loaded first or
// the grid is sized for the fallback font.
async function fontsReady() {
  try {
    await Promise.race([
      document.fonts.load(`${prefs.fontSize}px "VellumFE Nerd Mono"`, "\ue0b6\uf06e\u2502A"),
      new Promise((r) => setTimeout(r, 3000)),
    ]);
  } catch { /* fall through with whatever is available */ }
}

// WebGL draws box-drawing, block and Powerline glyphs itself, so borders
// join up and pill caps are round whatever the font; the DOM renderer
// leaves gaps between rows. Falls back to DOM when WebGL is unavailable
// or its context is lost.
async function useWebgl(term) {
  if (params.get("renderer") === "dom") return "dom";
  try {
    const { WebglAddon } = await import("./addon-webgl.mjs");
    const gl = new WebglAddon();
    gl.onContextLoss(() => { gl.dispose(); });
    term.loadAddon(gl);
    return "webgl";
  } catch (e) {
    console.warn("WebGL renderer unavailable, using DOM:", e);
    return "dom";
  }
}

async function makeTerminal() {
  const base = { fontFamily: FONT, fontSize: prefs.fontSize, theme: THEME, scrollback: 2000, cursorBlink: false };
  if (engine === "ghostty") {
    const g = await import("./ghostty-web.js");
    await g.init();
    const term = new g.Terminal(base);
    const fit = new g.FitAddon();
    term.loadAddon(fit);
    return { term, fit };
  }
  const [{ Terminal }, { FitAddon }, { WebLinksAddon }, { ClipboardAddon }, { Unicode11Addon }] = await Promise.all([
    import("./xterm.mjs"), import("./addon-fit.mjs"), import("./addon-web-links.mjs"),
    import("./addon-clipboard.mjs"), import("./addon-unicode11.mjs"),
  ]);
  const term = new Terminal({
    ...base,
    allowProposedApi: true,
    // Option+drag selects text even while the TUI has the mouse.
    macOptionClickForcesSelection: true,
    rightClickSelectsWord: false,
    customGlyphs: true,
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.loadAddon(new WebLinksAddon());
  term.loadAddon(new ClipboardAddon()); // OSC 52 copy from the TUI
  const uni = new Unicode11Addon();
  term.loadAddon(uni);
  term.unicode.activeVersion = "11";
  return { term, fit };
}

await fontsReady();
const { term, fit } = await makeTerminal();
term.open($("terminal"));
const renderer = engine === "ghostty" ? "ghostty" : await useWebgl(term);
document.body.dataset.renderer = renderer;

// ---- connection -----------------------------------------------------------

const encoder = new TextEncoder();
let ws = null;
let backoff = 500;
let exited = false;
let refused = false;
let retryTimer = 0;
const mods = { ctrl: false, alt: false };

function setStatus(text, cls) {
  statusEl.textContent = text;
  statusEl.className = "status" + (cls ? ` ${cls}` : "");
}

function showOverlay(text, actions) {
  $("overlay-text").textContent = text;
  const box = $("overlay-actions");
  box.replaceChildren(...actions.map(([label, fn]) => {
    const b = document.createElement("button");
    b.type = "button";
    b.textContent = label;
    b.addEventListener("click", fn);
    return b;
  }));
  overlay.hidden = false;
  box.querySelector("button")?.focus();
}

function hideOverlay() { overlay.hidden = true; }

// A page the session asked to open (the game's GOALS web manager, links):
// a window of its own, since play.net pages refuse to be framed. Browsers
// allow that for a few seconds after a keypress, which covers typing the
// command; otherwise (blocked, or another viewer's command) offer a button.
function openPage(url) {
  const open = () => {
    const w = window.open(url, "_blank", "popup,width=1100,height=850");
    if (w) w.opener = null;
    return !!w;
  };
  if (open()) return;
  let host = url;
  try { host = new URL(url).host; } catch { /* show it whole */ }
  showOverlay(`${session} wants to open a page on ${host}.`, [
    ["Open", () => { hideOverlay(); open(); term.focus(); }],
    ["Dismiss", () => { hideOverlay(); term.focus(); }],
  ]);
}

function control(msg) {
  switch (msg.t) {
    case "attached":
      backoff = 500;
      exited = false;
      hideOverlay();
      setStatus("", "ok");
      term.focus();
      break;
    case "sizing":
      // Another browser on this session sets the terminal size; typing
      // here takes it over.
      if (!msg.owner) setStatus("sized for another viewer · type to take over", "warn");
      else if (statusEl.textContent.startsWith("sized for")) setStatus("", "ok");
      break;
    case "lich_window":
      // Lich 5.28+ WebUI window, served through the host. Its iframe sends
      // the host token as a cookie (iframes carry no headers).
      document.cookie = `vellum_tui=${encodeURIComponent(token() || "")}; path=/l/; SameSite=Strict`
        + (location.protocol === "https:" ? "; Secure" : "");
      popups.openFrame({
        id: msg.id, key: msg.key, src: msg.src, w: msg.w, h: msg.h,
        onClose: (id) => sendControl({ t: "lich_close", id }),
      });
      break;
    case "lich_window_closed":
      popups.closeFrame(msg.id);
      break;
    case "open_url":
      openPage(msg.url);
      break;
    case "exit": {
      exited = true;
      popups.clear();
      const how = msg.signal ? `signal ${msg.signal}` : `code ${msg.code}`;
      setStatus("ended", "warn");
      showOverlay(`${session} ended (${how}).`, [
        ["Restart", restart],
        ["All sessions", () => { location.href = new URL("./", root).href; }],
      ]);
      break;
    }
    case "error":
      if (msg.error === "unauthorized") {
        refused = true;
        setStatus("not paired", "bad");
        showOverlay("This browser isn't paired with the host.", [
          ["Pair…", () => { location.href = new URL("./", root).href; }],
        ]);
      } else {
        setStatus("error", "bad");
        showOverlay(msg.error || "The host refused the session.", [["Retry", restart]]);
      }
      break;
    default:
      break;
  }
}

function connect() {
  if (refused || ws) return;
  clearTimeout(retryTimer);
  retryTimer = 0;
  setStatus("connecting…", "warn");
  ws = new WebSocket(wsUrl(`ws/${encodeURIComponent(session)}`, root));
  ws.binaryType = "arraybuffer";
  ws.onopen = () => {
    ws.send(JSON.stringify({ t: "auth", token: token(), cols: term.cols, rows: term.rows }));
  };
  ws.onmessage = (e) => {
    if (typeof e.data === "string") {
      try { control(JSON.parse(e.data)); } catch { /* ignore */ }
    } else {
      term.write(new Uint8Array(e.data));
    }
  };
  ws.onclose = () => {
    ws = null;
    if (refused) return;
    setStatus("reconnecting…", "warn");
    retryTimer = setTimeout(connect, backoff);
    backoff = Math.min(backoff * 2, 8000);
  };
}

function sendControl(obj) {
  if (ws && ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify(obj));
}

function sendBytes(bytes) {
  if (exited || !ws || ws.readyState !== WebSocket.OPEN) return;
  ws.send(bytes);
}

function sendText(s) {
  sendBytes(encoder.encode(s));
}

function restart() {
  hideOverlay();
  if (ws && ws.readyState === WebSocket.OPEN) sendControl({ t: "start", cols: term.cols, rows: term.rows });
  else { refused = false; backoff = 500; connect(); }
}

function clearMods() {
  mods.ctrl = mods.alt = false;
  for (const b of document.querySelectorAll("#keys [data-mod]")) b.classList.remove("on");
}

term.onData((d) => {
  if (exited) { if (d === "\r") restart(); return; }
  const out = applyModifiers(d, mods);
  if (out !== d || mods.ctrl || mods.alt) clearMods();
  sendText(out);
});
term.onBinary?.((d) => {
  const bytes = new Uint8Array(d.length);
  for (let i = 0; i < d.length; i++) bytes[i] = d.charCodeAt(i) & 0xff;
  sendBytes(bytes);
});
term.onResize?.(({ cols, rows }) => sendControl({ t: "resize", cols, rows }));
term.onTitleChange?.((t) => { document.title = t ? `${t} · ${session}` : `${session} · VellumFE`; });

// ---- layout ---------------------------------------------------------------

let fitQueued = false;
function refit() {
  if (fitQueued) return;
  fitQueued = true;
  requestAnimationFrame(() => {
    fitQueued = false;
    try { fit.fit(); } catch { /* not attached yet */ }
  });
}
new ResizeObserver(refit).observe($("terminal"));
// Mobile keyboards shrink the visual viewport, not the layout viewport.
if (window.visualViewport) {
  const vv = window.visualViewport;
  const apply = () => {
    document.documentElement.style.setProperty("--vvh", `${vv.height}px`);
    refit();
  };
  vv.addEventListener("resize", apply);
  apply();
}

function setFont(size) {
  size = Math.max(8, Math.min(28, size));
  prefs.fontSize = size;
  term.options.fontSize = size;
  refit();
}
$("font-down").addEventListener("click", () => { setFont(prefs.fontSize - 1); term.focus(); });
$("font-up").addEventListener("click", () => { setFont(prefs.fontSize + 1); term.focus(); });

$("fs-btn").addEventListener("click", () => {
  if (document.fullscreenElement) document.exitFullscreen();
  else document.documentElement.requestFullscreen?.().catch(() => {});
  term.focus();
});

function applyBar(show) {
  prefs.bar = show;
  $("bar").hidden = !show;
  $("show-bar").hidden = show;
  refit();
}
$("hide-bar").addEventListener("click", () => { applyBar(false); term.focus(); });
$("show-bar").addEventListener("click", () => { applyBar(true); term.focus(); });
applyBar(prefs.bar);

// ---- key row ----------------------------------------------------------------

function applyKeys(show) {
  prefs.keys = show;
  $("keys").hidden = !show;
  $("keys-btn").classList.toggle("on", show);
  refit();
}
$("keys-btn").addEventListener("click", () => { applyKeys(!prefs.keys); term.focus(); });
applyKeys(prefs.keys);

const appCursor = () => !!term.modes?.applicationCursorKeysMode;
const keys = $("keys");
// Keep focus (and the soft keyboard) on the terminal while tapping keys.
keys.addEventListener("pointerdown", (e) => { if (e.target.closest("button")) e.preventDefault(); });
keys.addEventListener("click", (e) => {
  const b = e.target.closest("button");
  if (!b) return;
  const ds = b.dataset;
  if (ds.mod) {
    mods[ds.mod] = !mods[ds.mod];
    b.classList.toggle("on", mods[ds.mod]);
    return;
  }
  if (ds.toggle === "fkeys") {
    $("keys-fn").hidden = !$("keys-fn").hidden;
    b.classList.toggle("on", !$("keys-fn").hidden);
    refit();
    return;
  }
  if (ds.focus !== undefined) { term.focus(); return; }
  let seq = "";
  if (ds.k) seq = NAV[ds.k] || "";
  else if (ds.a) seq = arrow(ds.a, appCursor());
  else if (ds.f) seq = fkey(Number(ds.f));
  if (!seq) return;
  sendText(modifyNav(seq, mods));
  clearMods();
  term.focus();
});

// ---- Lich WebUI popups ------------------------------------------------------

const menuWrap = $("webui-menu-wrap");
const menu = $("webui-menu");
const popups = startPopups({
  root, session, token, wsUrl, layer: $("popups"),
  onPagesChanged: ({ pages }) => {
    menuWrap.hidden = pages.length === 0;
    $("webui-menu-btn").textContent = `WebUI ${pages.length}`;
    menu.replaceChildren(...pages.map((p) => {
      const b = document.createElement("button");
      b.type = "button";
      b.textContent = p.title;
      b.classList.toggle("on", p.open);
      b.addEventListener("click", () => { popups.toggle(p.id); menu.hidden = true; });
      return b;
    }));
  },
});
$("webui-menu-btn").addEventListener("click", (e) => { e.stopPropagation(); menu.hidden = !menu.hidden; });
document.addEventListener("click", (e) => { if (!menu.hidden && !e.target.closest("#webui-menu-wrap")) menu.hidden = true; });

// Right-click belongs to the TUI while it has mouse reporting on (its
// context menus): don't also open the browser's. A plain shell keeps the
// browser menu.
$("terminal").addEventListener("contextmenu", (e) => {
  const mode = term.modes?.mouseTrackingMode;
  if (mode === undefined || mode !== "none") e.preventDefault();
});

// Clicking empty terminal space after using a popup returns the keyboard.
$("terminal").addEventListener("pointerdown", () => term.focus());

document.addEventListener("visibilitychange", () => {
  // Phones suspend background tabs; come back at once instead of waiting
  // out the backoff.
  if (!document.hidden && !ws && !refused) { backoff = 500; connect(); }
});

fit.fit();
connect();
if ("serviceWorker" in navigator) navigator.serviceWorker.register(new URL("sw.js", root)).catch(() => {});
