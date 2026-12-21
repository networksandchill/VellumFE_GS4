// Lich WebUI pages as floating popups over the browser terminal.
//
// The TUI host relays `/s/<session>/ws` to the Vellum web server running
// inside that terminal session; we subscribe in "webui" mode, so only the
// page list, page renders and notices arrive. A page that appears opens
// as a popup by itself (the GTK-window experience the beta Lich's WebUI
// replaces); a page its script closes goes away. Closing a popup by hand
// keeps it closed until the page disappears and comes back, or until it
// is reopened from the WebUI menu.
//
// Node rendering is shared with the phone client (webui-render.js, loaded
// as a classic script before this module).
//
// Lich 5.28+ serves its WebUI windows itself; the host announces each one
// on the terminal socket and we show it in an iframe popup ("frame") with
// the same chrome, menu entry and remembered geometry.

// ---- pure planning (tested under node) ---------------------------------

// Which popups to open and close when the page list changes. `shown` =
// page ids with a popup now; `dismissed` = ids the user closed while the
// page stayed registered.
export function planPopups(pages, shown, dismissed) {
  const ids = new Set(pages.map((p) => p.id));
  const open = pages
    .filter((p) => !shown.has(p.id) && !dismissed.has(p.id))
    .map((p) => p.id);
  const close = [...shown].filter((id) => !ids.has(id));
  const forget = [...dismissed].filter((id) => !ids.has(id));
  return { open, close, forget };
}

// Initial popup geometry: the author's size hint, clamped to the viewport,
// placed along the right edge and then leftwards beside the popups already
// up (`occupied`, their rects), so auto-opened pages don't hide each other.
// With no free slot it cascades from the top right.
export function initialRect(page, occupied, viewport) {
  const [hw, hh] = Array.isArray(page.size) ? page.size : [];
  const chromeH = 30;
  const gap = 8;
  const w = Math.round(Math.min(Math.max(hw || 360, 200), viewport.w - 2 * gap));
  const h = Math.round(Math.min(Math.max((hh || 260) + chromeH, 120), viewport.h - 2 * gap));
  // Rows from the top; within a row, right to left.
  for (let y = gap; y + h <= viewport.h - gap; y += Math.max(40, Math.round(h / 2))) {
    let x = viewport.w - w - gap;
    while (x >= gap) {
      const r = { x, y, w, h };
      const hit = occupied.find((o) =>
        r.x < o.x + o.w && o.x < r.x + r.w && r.y < o.y + o.h && o.y < r.y + r.h);
      if (!hit) return r;
      x = hit.x - w - gap;
    }
  }
  const step = 28 * (occupied.length % 6);
  const r = { x: Math.max(gap, viewport.w - w - gap - step), y: Math.min(gap + step, Math.max(gap, viewport.h - h - gap)), w, h };
  return r;
}

export function clampRect(r, viewport) {
  const w = Math.min(Math.max(r.w, 160), viewport.w);
  const h = Math.min(Math.max(r.h, 80), viewport.h);
  // Keep the title bar reachable.
  const x = Math.min(Math.max(r.x, -w + 80), viewport.w - 80);
  const y = Math.min(Math.max(r.y, 0), viewport.h - 30);
  return { x, y, w, h };
}

// ---- DOM layer -----------------------------------------------------------

const RETRY_MS = 4000;
const IDLE_RETRY_MS = 8000;
// While Lich's WebUI is down (`;ui` off), ask again this often.
const BRIDGE_POLL_MS = 15000;

export function startPopups({ root, session, token, layer, onPagesChanged, wsUrl }) {
  const drafts = globalThis.WebuiCore.createDraftStore();
  const geoKey = `vellum-tui-popups:${session}`;
  const state = {
    ws: null,
    connected: false,
    pages: [],
    trees: new Map(), // page -> { seq, tree }
    seqs: new Map(),
    popups: new Map(), // page -> { el, body, titleEl }
    frames: new Map(), // "lich:<id>" -> { entry, title, minimized }
    dismissed: new Set(),
    minimized: new Set(),
    z: 10,
    stopped: false,
    bridgeUp: false,
  };
  let geometry = {};
  try { geometry = JSON.parse(localStorage.getItem(geoKey) || "{}"); } catch { geometry = {}; }
  const saveGeometry = () => {
    try { localStorage.setItem(geoKey, JSON.stringify(geometry)); } catch { /* ignore */ }
  };

  const send = (t, d) => {
    if (state.ws && state.ws.readyState === WebSocket.OPEN) state.ws.send(JSON.stringify({ t, d }));
  };

  const ui = globalThis.WebuiRender.create({
    drafts,
    seqOf: (page) => state.seqs.get(page) || 0,
    sendEvent: (page, cid, value) => send("webui_event", { page, cid, value: value ?? null }),
    imageSrc: (src) => {
      if (src.startsWith("/files/")) {
        const u = new URL(`s/${encodeURIComponent(session)}/webui${src}`, root);
        u.searchParams.set("token", token());
        return u.href;
      }
      return src;
    },
    openPage: (page) => showPage(page, true),
    repaint: () => { for (const id of state.popups.keys()) paint(id); },
  });

  const viewport = () => ({ w: layer.clientWidth || innerWidth, h: layer.clientHeight || innerHeight });

  function describe(id) {
    return state.pages.find((p) => p.id === id) || { id, title: id };
  }

  function occupiedRects() {
    return [...state.popups.values()]
      .filter((e) => e.el.style.display !== "none")
      .map((e) => ({ x: e.el.offsetLeft, y: e.el.offsetTop, w: e.el.offsetWidth, h: e.el.offsetHeight }));
  }

  function raise(entry) {
    entry.el.style.zIndex = String(++state.z);
  }

  function applyRect(el, r) {
    el.style.left = `${r.x}px`;
    el.style.top = `${r.y}px`;
    el.style.width = `${r.w}px`;
    el.style.height = `${r.h}px`;
  }

  function createPopup(id, page = describe(id), handlers = {}) {
    const el = document.createElement("section");
    el.className = "webui-popup" + (page.bare ? " bare" : "");
    el.setAttribute("role", "dialog");
    el.setAttribute("aria-label", page.title || id);
    const bar = document.createElement("header");
    bar.className = "webui-popup-bar";
    const titleEl = document.createElement("span");
    titleEl.className = "webui-popup-title";
    titleEl.textContent = page.title || id;
    const min = document.createElement("button");
    min.type = "button";
    min.className = "webui-popup-btn";
    min.title = "Minimize (reopen from the WebUI menu)";
    min.textContent = "–";
    const close = document.createElement("button");
    close.type = "button";
    close.className = "webui-popup-btn";
    close.title = "Close";
    close.textContent = "×";
    bar.append(titleEl, min, close);
    const body = document.createElement("div");
    body.className = "webui-popup-body";
    el.append(bar, body);
    layer.appendChild(el);

    const rect = geometry[id]
      ? clampRect(geometry[id], viewport())
      : initialRect(page, occupiedRects(), viewport());
    applyRect(el, rect);
    const entry = { el, body, titleEl };
    raise(entry);

    el.addEventListener("pointerdown", () => raise(entry), true);
    close.addEventListener("click", handlers.onClose || (() => hidePage(id, true)));
    min.addEventListener("click", handlers.onMinimize || (() => minimize(id)));
    dragOnBar(el, bar, id);
    // Remember resizes (CSS resize handle).
    new ResizeObserver(() => {
      if (el.isConnected && el.offsetWidth && el.style.display !== "none") remember(id, el);
    }).observe(el);
    return entry;
  }

  function remember(id, el) {
    geometry[id] = { x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth, h: el.offsetHeight };
    saveGeometry();
  }

  function dragOnBar(el, bar, id) {
    let start = null;
    bar.addEventListener("pointerdown", (e) => {
      if (e.target.closest("button")) return;
      start = { px: e.clientX, py: e.clientY, x: el.offsetLeft, y: el.offsetTop };
      bar.setPointerCapture(e.pointerId);
      e.preventDefault();
    });
    bar.addEventListener("pointermove", (e) => {
      if (!start) return;
      const r = clampRect({
        x: start.x + e.clientX - start.px,
        y: start.y + e.clientY - start.py,
        w: el.offsetWidth,
        h: el.offsetHeight,
      }, viewport());
      el.style.left = `${r.x}px`;
      el.style.top = `${r.y}px`;
    });
    const end = () => { if (start) { start = null; remember(id, el); } };
    bar.addEventListener("pointerup", end);
    bar.addEventListener("pointercancel", end);
  }

  function paint(id) {
    const entry = state.popups.get(id);
    if (!entry) return;
    const page = describe(id);
    entry.titleEl.textContent = page.title || id;
    if (ui.composing(entry.body)) return;
    const tree = state.trees.get(id);
    ui.rebuild(entry.body, () => {
      if (!tree || !tree.tree) {
        entry.body.replaceChildren(Object.assign(document.createElement("p"), {
          className: "webui-popup-empty", textContent: "Loading…",
        }));
        return;
      }
      drafts.retainComponents(id, globalThis.WebuiCore.collectEditableCids(tree.tree));
      entry.body.replaceChildren(ui.node(id, tree.tree));
    });
  }

  // Open (or restore) a page's popup and subscribe to its renders.
  function showPage(id, fromUser) {
    state.dismissed.delete(id);
    state.minimized.delete(id);
    let entry = state.popups.get(id);
    if (!entry) {
      entry = createPopup(id);
      state.popups.set(id, entry);
      send("webui_subscribe", { page: id });
    }
    entry.el.style.display = "";
    raise(entry);
    paint(id);
    if (fromUser) entry.el.querySelector("input, select, textarea, button")?.focus?.({ preventScroll: true });
    changed();
  }

  function hidePage(id, byUser) {
    const entry = state.popups.get(id);
    if (!entry) return;
    entry.el.remove();
    state.popups.delete(id);
    state.trees.delete(id);
    state.seqs.delete(id);
    state.minimized.delete(id);
    drafts.dropPage(id);
    send("webui_unsubscribe", { page: id });
    if (byUser) state.dismissed.add(id);
    changed();
  }

  function minimize(id) {
    const entry = state.popups.get(id);
    if (!entry) return;
    entry.el.style.display = "none";
    state.minimized.add(id);
    changed();
  }

  function changed() {
    onPagesChanged?.({
      connected: state.connected,
      pages: [
        ...state.pages.map((p) => ({
          id: p.id,
          title: p.title || p.id,
          open: state.popups.has(p.id) && !state.minimized.has(p.id),
        })),
        ...[...state.frames].map(([id, f]) => ({ id, title: f.title, open: !f.minimized })),
      ],
    });
  }

  // ---- Lich 5.28+ windows (iframes) ----

  function openFrame({ id, key, src, w, h, onClose }) {
    const fid = `lich:${id}`;
    if (state.frames.has(fid)) return;
    // Geometry is remembered per page the window shows, not per window.
    const geoId = `lich:${key || "/"}`;
    const page = { id: geoId, title: "Lich", size: w && h ? [w, h] : [560, 440] };
    const frame = { entry: null, title: "Lich", minimized: false };
    frame.entry = createPopup(geoId, page, {
      onClose: () => { closeFrame(id); onClose?.(id); },
      onMinimize: () => { frame.minimized = true; frame.entry.el.style.display = "none"; changed(); },
    });
    frame.entry.el.classList.add("lich-window");
    const out = document.createElement("button");
    out.type = "button";
    out.className = "webui-popup-btn";
    out.title = "Pop out into its own window";
    out.textContent = "⧉";
    out.addEventListener("click", () => detachFrame(fid, onClose, id));
    frame.entry.titleEl.after(out);
    const iframe = document.createElement("iframe");
    iframe.className = "lich-frame";
    iframe.src = new URL(src, root).href;
    iframe.addEventListener("load", () => {
      // Same origin through the host: follow the page's own title.
      let doc = null;
      try { doc = iframe.contentDocument; } catch { /* cross-origin */ }
      const follow = () => {
        const t = doc?.title?.trim();
        if (t && t !== frame.title) {
          frame.title = t;
          frame.entry.titleEl.textContent = t;
          frame.entry.el.setAttribute("aria-label", t);
          changed();
        }
      };
      follow();
      if (doc?.head) new MutationObserver(follow).observe(doc.head, { subtree: true, childList: true, characterData: true });
    });
    frame.entry.body.replaceChildren(iframe);
    state.frames.set(fid, frame);
    changed();
  }

  // Move a Lich window into its own browser window. The page keeps its
  // Lich session (cookie), so it reopens without the spent auth token;
  // closing that window closes the Lich window, as closing a native one would.
  function detachFrame(fid, onClose, id) {
    const frame = state.frames.get(fid);
    if (!frame || frame.window) return;
    const iframe = frame.entry.body.querySelector("iframe");
    let href = iframe.src;
    try { href = iframe.contentWindow.location.href; } catch { /* keep src */ }
    const r = frame.entry.el.getBoundingClientRect();
    const features = [
      "popup",
      `width=${Math.round(r.width)}`,
      `height=${Math.round(Math.max(r.height - 30, 120))}`,
      `left=${Math.round(screenX + r.left)}`,
      `top=${Math.round(screenY + r.top + (outerHeight - innerHeight))}`,
    ].join(",");
    const win = window.open(href, `vellum-${fid}`, features);
    if (!win) {
      toast("The browser blocked the window: allow pop-ups for this site.", "warn");
      return;
    }
    frame.window = win;
    frame.minimized = false;
    iframe.src = "about:blank"; // one live copy: the detached one
    frame.entry.el.style.display = "none";
    frame.watch = setInterval(() => {
      if (!win.closed) return;
      clearInterval(frame.watch);
      if (state.frames.get(fid) === frame) { closeFrame(id); onClose?.(id); }
    }, 500);
    changed();
  }

  function closeFrame(id) {
    const fid = `lich:${id}`;
    const frame = state.frames.get(fid);
    if (!frame) return;
    clearInterval(frame.watch);
    if (frame.window && !frame.window.closed) frame.window.close();
    frame.entry.el.remove();
    state.frames.delete(fid);
    changed();
  }

  function toggleFrame(fid) {
    const frame = state.frames.get(fid);
    if (!frame) return;
    if (frame.window && !frame.window.closed) { frame.window.focus(); return; }
    frame.minimized = !frame.minimized;
    frame.entry.el.style.display = frame.minimized ? "none" : "";
    if (!frame.minimized) raise(frame.entry);
    changed();
  }

  function setPages(pages) {
    state.pages = pages || [];
    const shown = new Set(state.popups.keys());
    const plan = planPopups(state.pages, shown, state.dismissed);
    for (const id of plan.close) hidePage(id, false);
    for (const id of plan.forget) state.dismissed.delete(id);
    for (const id of plan.open) showPage(id, false);
    for (const id of state.popups.keys()) paint(id);
    changed();
  }

  function onMessage(msg) {
    const d = msg.d || {};
    switch (msg.t) {
      case "snapshot":
        // An empty page list is left out of the snapshot entirely.
        setPages(Array.isArray(d.webui_pages) ? d.webui_pages : []);
        break;
      case "webui_pages":
        state.bridgeUp = true;
        setPages(d.pages);
        break;
      case "webui_render": {
        if (!state.popups.has(d.page)) return;
        const last = state.seqs.get(d.page) || 0;
        if (d.seq < last) return;
        state.seqs.set(d.page, d.seq);
        state.trees.set(d.page, { seq: d.seq, tree: d.tree });
        paint(d.page);
        break;
      }
      case "webui_closed":
        hidePage(d.page, false);
        break;
      case "webui_connected":
        state.bridgeUp = !!d.connected;
        if (!d.connected) setPages([]);
        break;
      case "webui_notice":
        toast(d.text || "", d.level);
        break;
      case "auth_failed":
        state.stopped = true;
        break;
      case "relay_unavailable":
        // No Vellum web server in this session (yet): check back slower.
        state.idle = true;
        break;
      default:
        break;
    }
  }

  function toast(text, level) {
    if (!text) return;
    const el = document.createElement("div");
    el.className = "webui-toast" + (level ? ` ${level}` : "");
    el.textContent = text;
    layer.appendChild(el);
    setTimeout(() => el.remove(), 5000);
  }

  function connect() {
    if (state.stopped) return;
    let ws;
    try {
      ws = new WebSocket(wsUrl(`s/${encodeURIComponent(session)}/ws`, root));
    } catch {
      setTimeout(connect, RETRY_MS);
      return;
    }
    state.ws = ws;
    state.idle = false;
    ws.onopen = () => {
      ws.send(JSON.stringify({ t: "auth", d: { token: token() } }));
      ws.send(JSON.stringify({ t: "subscribe", d: { mode: "webui" } }));
      // The snapshot (current page list) comes in reply to resume.
      ws.send(JSON.stringify({ t: "resume", d: { seq: 0 } }));
      // Pages only flow once Vellum's bridge to Lich is up; ask for it.
      ws.send(JSON.stringify({ t: "webui_connect", d: {} }));
      state.connected = true;
      // Pages open before a reconnect need their renders again.
      for (const id of state.popups.keys()) send("webui_subscribe", { page: id });
      changed();
    };
    ws.onmessage = (e) => {
      if (typeof e.data !== "string") return;
      let msg;
      try { msg = JSON.parse(e.data); } catch { return; }
      onMessage(msg);
    };
    ws.onclose = () => {
      if (state.ws !== ws) return;
      state.ws = null;
      // Popups stay up across a dropped socket (drafts included); the
      // snapshot after reconnecting reconciles the page list.
      const wasIdle = state.idle;
      state.connected = false;
      changed();
      setTimeout(connect, wasIdle ? IDLE_RETRY_MS : RETRY_MS);
    };
  }

  // Keep popups on screen when the window shrinks.
  addEventListener("resize", () => {
    for (const entry of [...state.popups.values(), ...[...state.frames.values()].map((f) => f.entry)]) {
      const el = entry.el;
      if (el.style.display === "none") continue;
      applyRect(el, clampRect({ x: el.offsetLeft, y: el.offsetTop, w: el.offsetWidth, h: el.offsetHeight }, viewport()));
    }
  });

  connect();
  setInterval(() => {
    if (!state.bridgeUp && !state.idle) send("webui_connect", {});
  }, BRIDGE_POLL_MS);

  return {
    toggle(id) {
      if (state.frames.has(id)) return toggleFrame(id);
      if (state.popups.has(id) && !state.minimized.has(id)) minimize(id);
      else showPage(id, true);
    },
    openFrame,
    closeFrame,
    // The session ended: its pages are gone with it.
    clear() {
      setPages([]);
      for (const fid of [...state.frames.keys()]) closeFrame(fid.slice(5));
    },
  };
}
