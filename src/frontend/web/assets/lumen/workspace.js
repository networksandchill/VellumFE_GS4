/**
 * Turns the layout model into docks, tabs, pull-downs and drawers, and
 * decides which panels need to redraw. Panels are created once and moved
 * between docks, so their scroll position and state survive any layout change.
 *
 * Modes: "wide" (three columns), "medium" (left column becomes a drawer) and
 * "compact" (phones: one tab strip, with a drawer on each side).
 */
import { h, icon, iconButton, keepScroll } from "./dom.js";
import * as model from "./layout-model.js";
import { openContextMenu, openMenu } from "./menus.js";
import { PANELS, describePanel, orderControl } from "./panels.js";
import { FONTS, SIZES, readJson, writeJson } from "./prefs.js";
import { classifyLine, sortStreams } from "./streams.js";
import { bindSwipeClose } from "./swipe.js";

const { STORY } = model;
const COMPACT = matchMedia("(max-width: 759px), (max-height: 459px)");
const MEDIUM = matchMedia("(max-width: 1179px)");
const DRAWERS = { left: ["actions", "foes"], right: ["character", "effects", "injuries"] };
const PHONE_DRAWERS = { left: ["quick", "foes"], right: ["injuries", "character", "effects"] };
const ZONE_NAMES = { left: "Left column", top: "Top row", center: "Below the story", right: "Right column" };
const VITAL_NAMES = { health: "Health", mana: "Mana", stamina: "Stamina", spirit: "Spirit" };
const DRAG_THRESHOLD = 6;
/** Windows that are pictures. */
const NO_TEXT = new Set(["map", "injuries"]);

/** Font and size for one window, over the ones in Settings > Appearance. */
function windowTextControls(prefs, id) {
  const host = h("div.window-text");
  const paint = () => {
    const { font, size } = prefs.windowText(id);
    const pick = (value, name) => h("button.choice", {
      "aria-pressed": String((font || "") === value), dataset: { font: value || null },
      onclick: () => { prefs.setWindowText(id, { font: value || null }); paint(); },
    }, name);
    const now = size || prefs.usualSize(id);
    const value = h("output", null, `${now} px`);
    const reset = h("button.button", {
      hidden: !font && !size,
      onclick: () => { prefs.setWindowText(id, { font: null, size: null }); paint(); },
    }, "Back to the usual text");
    host.replaceChildren(
      h("div.choices", null, pick("", "Usual font"), FONTS.map((option) => pick(option.id, option.name))),
      h("div.range", null, h("input", {
        type: "range", min: String(SIZES.min), max: String(SIZES.max), value: String(now), "aria-label": "Text size in this window",
        oninput: (event) => {
          prefs.setWindowText(id, { size: Number(event.target.value) });
          value.textContent = `${event.target.value} px`;
          reset.hidden = false;
        },
      }), value),
      reset);
  };
  paint();
  return host;
}

export class Workspace {
  constructor(root, ctx) {
    this.root = root;
    this.ctx = ctx;
    this.zones = Object.fromEntries(model.ZONES.map((zone) => [zone, root.querySelector(`[data-zone="${zone}"]`)]));
    this.panels = new Map();
    this.dirty = new Set();
    this.unread = new Map();
    this.drawer = null;
    this.character = null;
    this.layout = model.normalizeLayout(null);
    this.onPhone = ctx.device === "mobile";
    this.drawers = this.onPhone ? PHONE_DRAWERS : DRAWERS;
    /** The tab strip used on phones and in narrow windows. */
    this.strip = { tabs: model.normalizePhoneTabs(null), active: STORY };
    this.scrim = root.querySelector(".scrim");
    this.scrim.addEventListener("click", () => this.closeDrawer());
    bindSwipeClose(root, {
      scrim: this.scrim,
      opened: () => (this.mode === "compact" && this.drawer ? { side: this.drawer, el: this.zones[this.drawer] } : null),
      close: () => this.closeDrawer(),
    });
    for (const query of [COMPACT, MEDIUM]) {
      query.addEventListener("change", () => { this.drawer = null; this.render(); });
    }
    /** The console's parts that can have a font and size of their own. */
    this.console = root.querySelector("#console");
    this.consoleText = [["command", "#command-form"], ["vitals", "#vitals"]].map(([id, at]) => ({ id, host: this.console.querySelector(at) }));
    for (const { host } of this.consoleText) host.classList.add("own-text");
    this.console.addEventListener("contextmenu", (event) => {
      // Typing keeps the browser's own menu, for paste.
      if (event.target.closest("input")) return;
      openContextMenu(event, this.consoleMenu(), { title: "Command line" });
    });
    this.bindSplitters();
    this.styleText();
    this.render();
  }

  get mode() {
    return this.onPhone || COMPACT.matches ? "compact" : MEDIUM.matches ? "medium" : "wide";
  }

  setCharacter(name) {
    if (!name || name === this.character) return;
    this.character = name;
    this.layout = model.normalizeLayout(readJson(`lumen-layout:${name}`));
    this.render();
  }

  commit(next) {
    if (next === this.layout) return;
    this.layout = next;
    if (this.ctx.config.isFor(this.character)) {
      writeJson(`lumen-layout:${this.character}`, next);
      this.ctx.config.patch("character", { layout: next });
    }
    this.render();
  }

  commitStrip(next) {
    if (next === this.strip) return;
    const changed = next.tabs !== this.strip.tabs;
    this.strip = next;
    if (changed && this.ctx.config.isFor(this.character)) this.ctx.config.patch("character", { phone: { tabs: next.tabs } });
    this.render();
  }

  /** Take the host's saved windows. Which tab is in front stays as it is here. */
  adopt(saved) {
    const name = this.character;
    let drawn = true;
    if (saved.layout) {
      const theirs = model.normalizeLayout(saved.layout);
      // A browser's first visit has no tabs of its own in front yet.
      const next = readJson(`lumen-layout:${name}`) ? model.keepActive(theirs, this.layout) : theirs;
      drawn = JSON.stringify(next) === JSON.stringify(this.layout);
      this.layout = next;
      writeJson(`lumen-layout:${name}`, next);
    } else if (readJson(`lumen-layout:${name}`)) {
      // From before the host kept layouts: move this browser's there.
      this.ctx.config.patch("character", { layout: this.layout });
    } else {
      const next = this.usualLayout();
      drawn = JSON.stringify(next) === JSON.stringify(this.layout);
      this.layout = next;
    }
    const tabs = model.normalizePhoneTabs(saved.phone?.tabs);
    if (tabs.join() !== this.strip.tabs.join()) {
      this.strip = { tabs, active: tabs.includes(this.strip.active) ? this.strip.active : STORY };
      drawn = false;
    }
    if (!drawn && !document.body.classList.contains("dragging") && !this.pendingLayout) this.render();
  }

  showStory() {
    this.drawer = null;
    if (this.strip.active === STORY) this.render();
    else this.commitStrip(model.phoneOpen(this.strip, STORY));
  }

  reset() {
    this.commit(this.usualLayout());
  }

  /** The character's own default, the one for everybody, or Lumen's. */
  usualLayout() {
    const { config } = this.ctx;
    return model.normalizeLayout(config.get("character").defaultLayout || config.get("global").defaultLayout);
  }

  // ---- Panels ----------------------------------------------------------------

  panel(id) {
    let entry = this.panels.get(id);
    if (!entry) {
      const spec = describePanel(id, this.ctx);
      if (!spec) return null;
      const instance = spec.create(this.ctx);
      const host = h("div.panel", { role: "tabpanel", "aria-label": spec.title, dataset: { panel: id } }, instance.el);
      entry = { id, spec, instance, host, rescroll: spec.stream ? null : keepScroll(instance.el) };
      this.panels.set(id, entry);
      this.styleText(entry);
      this.dirty.add(id);
    }
    return entry;
  }

  /**
   * Put a window's own font and size on it. Game text takes the size as it
   * is; the other windows mix sizes, so they are scaled as a whole.
   */
  styleText(only = null) {
    const { prefs } = this.ctx;
    if (!only) this.styleDocks();
    for (const { id, host } of only ? [only] : [...this.panels.values(), ...this.consoleText]) {
      const { font, size } = prefs.windowText(id);
      if (font) host.dataset.font = font;
      else delete host.dataset.font;
      host.classList.toggle("sized", Boolean(size));
      host.style.setProperty("--own-size", size ? `${size}px` : "");
      host.style.setProperty("--own-zoom", size && !id.startsWith("stream:") ? size / prefs.usualSize(id) : "");
    }
  }

  /** Take the border and title off the windows set that way. */
  styleDocks() {
    this.console.classList.toggle("plain", this.isPlain("command"));
    for (const node of this.root.querySelectorAll("[data-front]")) node.classList.toggle("plain", this.isPlain(node.dataset.front));
  }

  /** Narrow screens always have the tab strip: it is the only way around. */
  isPlain(id) {
    return this.mode !== "compact" && Boolean(this.ctx.prefs.windowText(id).plain);
  }

  visible() {
    return [...this.panels.values()].filter((entry) => entry.host.isConnected && !entry.host.closest("[inert]"));
  }

  isShown(id) {
    const entry = this.panels.get(id);
    return Boolean(entry?.host.isConnected && !entry.host.closest("[inert]"));
  }

  /** Mark panels that draw any of these slices; null marks everything. */
  invalidate(slices) {
    for (const entry of this.panels.values()) {
      if (!slices || entry.spec.slices.some((slice) => slices.has(slice))) this.dirty.add(entry.id);
    }
    if (!slices || slices.has("targets")) this.paintBadges();
  }

  flush() {
    const view = this.ctx.view();
    if (!view) return;
    for (const entry of this.visible()) {
      if (!this.dirty.delete(entry.id)) continue;
      try {
        entry.instance.update(view);
        entry.rescroll?.();
      } catch (error) {
        console.error(`Panel ${entry.id} failed to draw`, error);
      }
    }
  }

  /** Draw one panel again for a reason other than new game state. */
  redraw(id) {
    if (this.panels.has(id)) this.dirty.add(id);
    this.flush();
  }

  tick() {
    for (const entry of this.visible()) entry.instance.tick?.();
  }

  streamViews() {
    return [...this.panels.values()].filter((entry) => entry.spec.stream).map((entry) => entry.instance);
  }

  // ---- Unread counts -----------------------------------------------------------

  noteText(stream, line) {
    const id = `stream:${stream}`;
    if (this.isShown(id) && !document.hidden) return;
    if (["prompt", "blank", "echo"].includes(classifyLine(line))) return;
    this.unread.set(id, (this.unread.get(id) || 0) + 1);
    this.paintBadges();
  }

  badge(id) {
    const spec = PANELS.find((panel) => panel.id === id);
    const view = this.ctx.view();
    if (spec?.badge && view) return spec.badge(view);
    return id === STORY ? 0 : this.unread.get(id) || 0;
  }

  paintBadges() {
    for (const node of this.root.querySelectorAll("[data-badge]")) {
      const count = this.badge(node.dataset.badge);
      node.textContent = count > 99 ? "99+" : count || "";
      node.hidden = !count;
    }
  }

  // ---- Commands used by menus --------------------------------------------------

  reveal(id) {
    if (this.mode === "compact") {
      for (const [side, ids] of Object.entries(this.drawers)) {
        if (ids.includes(id) && !this.strip.tabs.includes(id)) {
          this.openDrawer(side);
          return;
        }
      }
      this.drawer = null;
      const next = model.phoneOpen(this.strip, id);
      if (next === this.strip) this.render();
      else this.commitStrip(next);
      return;
    }
    const next = model.reveal(this.layout, id);
    const inDrawer = this.mode === "medium" && model.findPanel(next, id).zone === "left";
    this.drawer = inDrawer ? "left" : null;
    if (next === this.layout) this.render();
    else this.commit(next);
  }

  close(id) {
    if (this.mode === "compact") this.commitStrip(model.phoneClose(this.strip, id));
    else this.commit(model.closePanel(this.layout, id));
  }

  isOpen(id) {
    return this.mode === "compact"
      ? this.strip.tabs.includes(id)
      : Boolean(model.findPanel(this.layout, id));
  }

  streamIds() {
    const view = this.ctx.view();
    return sortStreams([
      ...this.ctx.streamCatalog.keys(),
      ...Object.keys(view?.streams || {}),
      ...(view?.availableStreams || []),
    ]);
  }

  openDrawer(side) {
    this.drawer = this.drawer === side ? null : side;
    this.render();
  }

  closeDrawer() {
    if (!this.drawer) return;
    this.drawer = null;
    this.render();
  }

  toggleZone(zone) {
    if (zone === "left" && this.mode === "medium") this.openDrawer("left");
    else this.commit(model.toggleZone(this.layout, zone));
  }

  // ---- Rendering -----------------------------------------------------------------

  render() {
    const { mode, layout } = this;
    document.documentElement.dataset.mode = mode;
    this.root.dataset.drawer = this.drawer || "";
    for (const zone of ["left", "right", "top"]) this.root.style.setProperty(`--${zone}`, `${layout.sizes[zone]}px`);
    this.styleConsole(layout);

    if (mode === "compact") {
      const { tabs, active } = this.strip;
      this.zones.top.replaceChildren();
      this.zones.center.replaceChildren(this.dockNode({ id: "compact", tabs, active }, "center"),
        ...(this.onPhone ? [this.ctx.phone.layer] : []));
      if (this.onPhone) this.ctx.phone.layer.hidden = !active.startsWith("stream:");
      for (const side of ["left", "right"]) {
        const ids = this.drawer === side ? this.drawers[side].filter((id) => id !== active) : [];
        this.zones[side].replaceChildren(
          h("header.drawer-bar", null, h("strong", null, side === "right" ? "Character" : "Actions"),
            iconButton("close", "Close", () => this.closeDrawer())),
          ...ids.map((id) => h("section.dock", null,
            h("header.dock-bar", null, h("span.tab.solo", { "aria-selected": "true" }, this.panel(id).spec.title)),
            h("div.dock-body", null, this.panel(id).host))),
        );
      }
    } else {
      for (const zone of model.ZONES) {
        const docks = layout.zones[zone];
        const nodes = [];
        docks.forEach((dock, index) => {
          if (index) nodes.push(this.dividerNode(zone, index - 1));
          nodes.push(this.dockNode(dock, zone));
        });
        this.zones[zone].replaceChildren(...nodes);
      }
    }

    for (const zone of model.ZONES) {
      const drawer = (mode === "compact" && (zone === "left" || zone === "right")) || (mode === "medium" && zone === "left");
      const collapsed = !drawer && mode !== "compact" && layout.collapsed.includes(zone);
      const empty = !drawer && !this.zones[zone].childElementCount;
      this.zones[zone].classList.toggle("drawer", drawer);
      this.zones[zone].classList.toggle("open", drawer && this.drawer === zone);
      this.zones[zone].hidden = collapsed || empty;
      this.zones[zone].inert = drawer && this.drawer !== zone;
      this.root.classList.toggle(`no-${zone}`, collapsed || empty || drawer);
    }
    this.scrim.hidden = !this.drawer;

    for (const entry of this.visible()) {
      this.unread.delete(entry.id);
      entry.instance.shown?.();
      entry.rescroll?.();
    }
    this.paintBadges();
    this.flush();
    this.ctx.onlayout?.();
  }

  dockNode(dock, zone) {
    const compact = this.mode === "compact";
    const story = dock.tabs.includes(STORY);
    const strip = h("div.tabs", { role: "tablist" }, dock.tabs.map((id) => {
      const spec = describePanel(id, this.ctx);
      if (!spec) return null;
      const active = id === dock.active;
      const tab = h("button.tab", {
        role: "tab", "aria-selected": String(active), title: spec.title, dataset: { tab: id },
        onclick: () => {
          if (compact) this.commitStrip(model.phoneOpen(this.strip, id));
          else this.commit(model.activate(this.layout, id));
          if (active && spec.stream) this.panels.get(id).instance.follow();
        },
        onauxclick: (event) => { if (event.button === 1) this.close(id); },
        onpointerdown: (event) => this.beginDrag(event, id),
        oncontextmenu: (event) => openContextMenu(event, this.tabMenu(id)),
      }, h("span", null, spec.title), h("span.badge", { dataset: { badge: id }, hidden: true }));
      return tab;
    }));
    const pull = iconButton("chevron", "Choose windows and game streams", () => openMenu(pull, this.dockMenu(dock), { title: "Windows" }), {
      class: "pull", "aria-haspopup": "menu",
    });
    const active = this.panel(dock.active);
    const menu = () => this.windowMenu(dock);
    const menuTitle = { title: describePanel(dock.active, this.ctx)?.title };
    const cog = compact ? null : iconButton("gear", `${menuTitle.title} window menu`, () => openMenu(cog, menu(), menuTitle), {
      class: "cog", "aria-haspopup": "menu",
    });
    let selected = false;
    const node = h("section.dock", { class: [story && "story", this.isPlain(dock.active) && "plain"].filter(Boolean).join(" ") || null, dataset: { dock: dock.id, zone, front: dock.active }, style: { "--weight": dock.weight ?? 1 } },
      h("header.dock-bar", null, strip, dock.active === STORY && !compact ? this.ctx.roomBar : null, pull),
      h("div.dock-body", {
        onpointerdown: () => { selected = !getSelection().isCollapsed; },
        oncontextmenu: (event) => {
          // Leave the browser's own menu to typing, copying and touch. Safari
          // selects the word under a right-click; that isn't copying.
          if (compact || event.target.closest("input, textarea, select") || selected) return;
          getSelection().removeAllRanges();
          openContextMenu(event, menu(), menuTitle);
        },
      }, active?.host), cog);
    requestAnimationFrame(() => {
      const tab = strip.querySelector('[aria-selected="true"]');
      if (tab && strip.scrollWidth > strip.clientWidth) {
        strip.scrollLeft = tab.offsetLeft - (strip.clientWidth - tab.offsetWidth) / 2;
      }
    });
    return node;
  }

  /** The pull-down at the end of a tab strip: switch, add, move, close. */
  dockMenu(dock) {
    const compact = dock.id === "compact";
    const put = (id) => (compact
      ? this.commitStrip(model.phoneOpen(this.strip, id))
      : this.commit(model.openInDock(this.layout, id, dock.id)));
    const row = (id) => {
      const spec = describePanel(id, this.ctx);
      const here = dock.tabs.includes(id);
      return {
        label: spec.title, icon: spec.icon, badge: this.badge(id) || null,
        checked: here ? id === dock.active : undefined,
        hint: !here && !compact && this.isOpen(id) ? "open elsewhere" : "",
        run: () => put(id),
      };
    };
    const others = this.streamIds().map((id) => `stream:${id}`).filter((id) => !dock.tabs.includes(id) && id !== STORY);
    const filled = (id) => Boolean(this.ctx.view()?.streams?.[id.slice(7)]?.length);
    const quiet = others.filter((id) => !filled(id));
    const panels = PANELS.map((panel) => panel.id).filter((id) => !dock.tabs.includes(id));
    return [
      { heading: "In this window" },
      ...dock.tabs.map(row),
      others.some(filled) ? { heading: "Game streams" } : null,
      ...others.filter(filled).map(row),
      quiet.length ? { label: "Quiet streams", icon: "layers", items: quiet.map(row) } : null,
      panels.length ? { label: "Add a panel", icon: "plus", items: panels.map(row) } : null,
      { separator: true },
      ...this.tabMenu(dock.active),
    ];
  }

  /** Without its title, a window's menu is also where its tabs are. */
  windowMenu(dock) {
    const tabs = this.isPlain(dock.active) && dock.tabs.length > 1 ? dock.tabs.map((id) => ({
      label: describePanel(id, this.ctx).title, icon: describePanel(id, this.ctx).icon, badge: this.badge(id) || null,
      checked: id === dock.active, run: () => this.commit(model.activate(this.layout, id)),
    })) : [];
    return [...tabs, tabs.length ? { separator: true } : null, ...this.tabMenu(dock.active)];
  }

  borderItem(id) {
    return this.mode === "compact" ? null : {
      label: "Remove border", icon: "window", checked: Boolean(this.ctx.prefs.windowText(id).plain), keep: true,
      run: () => this.ctx.prefs.setWindowText(id, { plain: this.isPlain(id) ? null : true }),
    };
  }

  textItem(id, label = "Font and size") {
    const own = this.ctx.prefs.windowText(id);
    return {
      label, icon: "type", hint: own.font || own.size ? "its own" : "",
      items: [{ node: () => windowTextControls(this.ctx.prefs, id) }],
    };
  }

  /** For the compass, the health bars and the command line. */
  consoleMenu() {
    return [
      this.textItem("command", "Command font and size"),
      this.textItem("vitals", "Health bar font and size"),
      { label: "Health bar order", icon: "layers", items: [{ node: () => orderControl(this.ctx.prefs, "vitalsOrder", VITAL_NAMES) }] },
      this.borderItem("command"),
      this.mode === "compact" || this.layout.sizes.console === 100 ? null : {
        label: "Back to the usual height", icon: "refresh", run: () => this.commit(model.resizeZone(this.layout, "console", 100)),
      },
    ];
  }

  styleConsole(layout) {
    this.console.style.setProperty("--console-zoom", layout.sizes.console / 100);
  }

  tabMenu(id) {
    const { title } = describePanel(id, this.ctx);
    const border = this.borderItem(id);
    const text = NO_TEXT.has(id) ? null : this.textItem(id);
    if (id === STORY) {
      return [text, border, this.onPhone
        ? { label: "Theme, text and buttons…", icon: "phone", run: () => this.ctx.openDialog("phone") }
        : { label: "Appearance for every window…", icon: "palette", run: () => this.ctx.openDialog("appearance") }];
    }
    return [
      text,
      border,
      ...(describePanel(id, this.ctx).menu?.(this.ctx) || []),
      this.mode === "compact" ? null : {
        label: `Move ${title} to`, icon: "window",
        items: model.ZONES.map((zone) => ({
          label: ZONE_NAMES[zone], run: () => this.commit(model.openInZone(this.layout, id, zone)),
        })),
      },
      { label: `Close ${title}`, icon: "close", run: () => this.close(id) },
    ];
  }

  // ---- Dragging tabs ---------------------------------------------------------------

  beginDrag(event, id) {
    if (event.button !== 0 || event.pointerType === "touch" || this.mode === "compact" || id === STORY) return;
    const origin = { x: event.clientX, y: event.clientY };
    let ghost = null;
    let drop = null;
    const marker = h("div.drop-marker", { hidden: true });
    const move = (moved) => {
      if (!ghost) {
        if (Math.hypot(moved.clientX - origin.x, moved.clientY - origin.y) < DRAG_THRESHOLD) return;
        ghost = h("div.tab-ghost", null, describePanel(id, this.ctx).title);
        document.body.append(ghost, marker);
        document.body.classList.add("dragging");
      }
      ghost.style.translate = `${moved.clientX + 10}px ${moved.clientY + 10}px`;
      drop = this.dropTarget(moved.clientX, moved.clientY);
      marker.hidden = !drop;
      if (drop) {
        const { left, top, width, height } = drop.rect;
        Object.assign(marker.style, { left: `${left}px`, top: `${top}px`, width: `${width}px`, height: `${height}px` });
      }
    };
    const end = (ended) => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", end);
      removeEventListener("pointercancel", end);
      removeEventListener("keydown", abort);
      ghost?.remove();
      marker.remove();
      document.body.classList.remove("dragging");
      if (!ghost) return;
      // The click that follows a drag must not re-activate the old tab.
      addEventListener("click", (click) => { click.stopPropagation(); click.preventDefault(); }, { capture: true, once: true });
      setTimeout(() => {
        if (ended.type === "pointerup" && drop) this.commit(drop.apply(id));
      });
    };
    const abort = (key) => { if (key.key === "Escape") end({ type: "pointercancel" }); };
    addEventListener("pointermove", move);
    addEventListener("pointerup", end);
    addEventListener("pointercancel", end);
    addEventListener("keydown", abort);
  }

  dropTarget(x, y) {
    const dock = document.elementFromPoint(x, y)?.closest(".dock[data-dock]");
    if (!dock) return null;
    const { dock: dockId, zone } = dock.dataset;
    const bar = dock.querySelector(".dock-bar").getBoundingClientRect();
    if (y <= bar.bottom) {
      const tabs = [...dock.querySelectorAll(".tab")];
      let index = tabs.findIndex((tab) => {
        const rect = tab.getBoundingClientRect();
        return x < rect.left + rect.width / 2;
      });
      if (index < 0) index = tabs.length;
      const edge = tabs[index]?.getBoundingClientRect().left ?? tabs.at(-1).getBoundingClientRect().right;
      return {
        rect: { left: edge - 1, top: bar.top + 4, width: 3, height: bar.height - 8 },
        apply: (id) => model.openInDock(this.layout, id, dockId, index),
      };
    }
    const rect = dock.getBoundingClientRect();
    const sideways = zone === "top";
    const at = sideways ? (x - rect.left) / rect.width : (y - rect.top) / rect.height;
    const position = this.layout.zones[zone].findIndex((entry) => entry.id === dockId);
    if (at > 0.3 && at < 0.7) {
      return { rect, apply: (id) => model.openInDock(this.layout, id, dockId) };
    }
    const after = at >= 0.7;
    const half = sideways
      ? { left: rect.left + (after ? rect.width / 2 : 0), top: rect.top, width: rect.width / 2, height: rect.height }
      : { left: rect.left, top: rect.top + (after ? rect.height / 2 : 0), width: rect.width, height: rect.height / 2 };
    return { rect: half, apply: (id) => model.openInZone(this.layout, id, zone, position + (after ? 1 : 0)) };
  }

  // ---- Resizing ----------------------------------------------------------------------

  /** A drag handle; `onmove` gets the pointer position, arrow keys nudge it. */
  splitter(node, onmove, nudge) {
    node.setAttribute("role", "separator");
    node.tabIndex = 0;
    node.addEventListener("pointerdown", (event) => {
      event.preventDefault();
      node.setPointerCapture(event.pointerId);
      node.classList.add("active");
      const move = (moved) => onmove(moved);
      node.addEventListener("pointermove", move);
      node.addEventListener("lostpointercapture", () => {
        node.removeEventListener("pointermove", move);
        node.classList.remove("active");
        this.commit(this.pendingLayout || this.layout);
        this.pendingLayout = null;
      }, { once: true });
    });
    node.addEventListener("keydown", (event) => {
      const step = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[event.key];
      if (!step) return;
      event.preventDefault();
      const label = node.getAttribute("aria-label");
      this.commit(nudge(step));
      this.root.querySelector(`[role="separator"][aria-label="${label}"]`)?.focus();
    });
  }

  dividerNode(zone, index) {
    const node = h("div.divider", { "aria-label": `Resize ${zone} ${index + 1}` });
    const sideways = zone === "top";
    this.splitter(node, (event) => {
      const [a, b] = [node.previousElementSibling, node.nextElementSibling];
      const [ra, rb] = [a.getBoundingClientRect(), b.getBoundingClientRect()];
      const fraction = sideways
        ? (event.clientX - ra.left) / (rb.right - ra.left)
        : (event.clientY - ra.top) / (rb.bottom - ra.top);
      this.pendingLayout = model.resizeDocks(this.layout, zone, index, fraction);
      a.style.setProperty("--weight", this.pendingLayout.zones[zone][index].weight);
      b.style.setProperty("--weight", this.pendingLayout.zones[zone][index + 1].weight);
    }, (step) => {
      const [a, b] = this.layout.zones[zone].slice(index, index + 2);
      return model.resizeDocks(this.layout, zone, index, a.weight / (a.weight + b.weight) + step * 0.05);
    });
    return node;
  }

  /** Dragging the console's top edge scales what is in it. */
  bindConsoleSplitter(node) {
    node.setAttribute("aria-label", "Resize the command line, compass and health bars");
    this.splitter(node, (event) => {
      const now = (this.pendingLayout || this.layout).sizes.console;
      const box = getComputedStyle(this.console);
      const padding = parseFloat(box.paddingTop) + parseFloat(box.paddingBottom);
      const { height, bottom } = this.console.getBoundingClientRect();
      const wanted = bottom - event.clientY - padding;
      this.pendingLayout = model.resizeZone(this.pendingLayout || this.layout, "console", (now * wanted) / (height - padding));
      this.styleConsole(this.pendingLayout);
    }, (step) => model.resizeZone(this.layout, "console", this.layout.sizes.console - step * 10));
  }

  bindSplitters() {
    const bounds = () => this.root.getBoundingClientRect();
    const size = {
      left: (event) => event.clientX - bounds().left,
      right: (event) => bounds().right - event.clientX,
      top: (event) => event.clientY - bounds().top,
    };
    for (const node of this.root.querySelectorAll(".splitter")) {
      const zone = node.dataset.splits;
      if (zone === "console") {
        this.bindConsoleSplitter(node);
        continue;
      }
      node.setAttribute("aria-label", `Resize ${ZONE_NAMES[zone].toLowerCase()}`);
      this.splitter(node, (event) => {
        this.pendingLayout = model.resizeZone(this.layout, zone, size[zone](event));
        this.root.style.setProperty(`--${zone}`, `${this.pendingLayout.sizes[zone]}px`);
      }, (step) => model.resizeZone(this.layout, zone, this.layout.sizes[zone] + (zone === "right" ? -step : step) * 16));
    }
  }
}
