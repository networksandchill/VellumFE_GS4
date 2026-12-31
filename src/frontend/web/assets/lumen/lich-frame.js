/**
 * The frame around one Lich script window: its title, search, Save and Close
 * stay in sight whatever the page inside scrolls to. The page itself is
 * Lich's, dressed by lich-overlay.js, which answers this frame.
 *
 * On a desktop it floats: drag, resize, fill the screen, or pop out into a
 * browser window of its own. On a phone it covers the game except for a strip
 * at the top, and a tap on that strip tucks it away for a moment.
 */

import { h, icon, iconButton } from "./dom.js";
import { fitBox, windowKey } from "./lich-rules.js";

const PLACES = "lumen-lich-places";
/** The title and Save rows, which Lich's own sizes leave out. */
const CHROME_PX = 118;
/** A window full of settings opens at least this big, where it fits. */
const SETTINGS_PX = { w: 860, h: 760 };
/** What the page inside needs to know of this page's look. */
const THEME_VARS = ["surface", "panel-solid", "raised", "well", "ink", "ink-dim", "gold", "gold-bright", "accent", "link", "good", "warn", "bad", "rule", "ui", "caps", "mono"];

const readPlaces = () => { try { return JSON.parse(localStorage.getItem(PLACES)) || {}; } catch { return {}; } };

/** This page's colours and fonts, as the page inside takes them. */
export function themeVars(root = document.documentElement) {
  const styles = getComputedStyle(root);
  const vars = Object.fromEntries(THEME_VARS.map((name) => [`--lu-${name}`, styles.getPropertyValue(`--${name}`).trim()]));
  vars["--lu-scheme"] = styles.colorScheme === "light" ? "light" : "dark";
  return vars;
}

export class LichFrame {
  /**
   * `onclose()` closes the window in Lich. `onpop(edits)` moves it to a
   * window of its own; `onback(edits)` brings it back from one. Either leaves
   * its button out when missing.
   */
  constructor({ url, phone, size, offset = 0, alone = false, edits = null, onclose, onpop, onback, ontitle }) {
    Object.assign(this, { url, phone, alone, onclose, onpop, onback, ontitle, edits });
    this.name = "";
    this.state = {};
    this.title = h("strong", null, "Lich window");
    this.query = h("input", {
      type: "search", placeholder: "Search all settings", "aria-label": "Search all settings", autocomplete: "off", spellcheck: false,
      oninput: () => this.api?.search(this.query.value),
      onkeydown: (event) => { if (event.key === "Escape") { event.stopPropagation(); this.clearSearch(); } },
    });
    this.search = h("label.lich-search", { hidden: true }, icon("search"), this.query);
    this.find = iconButton("search", "Search settings", () => this.toggleSearch(), { hidden: true });
    this.max = iconButton("expand", "Fill the screen", () => this.toggleMax());
    this.pop = iconButton("window", onback ? "Bring back into Lumen" : "Pop out to its own window", () => (onback ? onback(this.api?.edits()) : onpop(this.api?.edits())));
    const shut = iconButton("close", "Close", () => this.close(), { class: "lich-x" });
    this.grab = h("button.lich-grab", { "aria-label": "Tuck the window away", onclick: () => this.tuck(!this.tucked) });
    this.bar = h("header", null,
      h("span.lich-side", null, phone ? this.find : this.search),
      this.title,
      h("span.lich-side", null, phone || !(onpop || onback) ? null : this.pop, phone || alone ? null : this.max, shut),
      phone ? this.grab : null);
    this.page = h("iframe.lich-page", { title: "Lich window" });
    this.page.lumenFrame = this;
    this.saveButton = h("button.lich-save", { onclick: () => this.save() }, "Save and close");
    this.note = h("span.lich-note", { role: "status" });
    this.cancel = h("button.lich-cancel", { onclick: () => this.close() }, "Cancel");
    this.foot = h("footer", { hidden: true }, this.cancel, this.saveButton, this.note);
    this.el = h("section.lich-window.hosted", { role: "dialog", "aria-label": "Lich window", class: phone ? "sheet" : alone ? "alone" : "floating" },
      this.bar, phone ? this.search : null, this.page, this.foot, phone || alone ? null : this.handle());
    this.el.addEventListener("keydown", (event) => this.key(event));
    this.page.addEventListener("load", () => this.followTitle());
    this.page.src = url;
    if (!phone && !alone) this.float(size, offset);
    this.repaint = new MutationObserver(() => this.paint());
    this.repaint.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "style"] });
  }

  // ---- The page inside ----

  ready(api) {
    this.api = api;
    this.paint();
    if (this.edits) api.carry(this.edits);
    this.edits = null;
  }

  paint() {
    this.api?.theme(themeVars(), { touch: this.phone });
  }

  changed(state) {
    const first = state.ready && !this.state.ready;
    this.state = state;
    this.settle();
    this.foot.hidden = !state.save;
    this.saveButton.disabled = state.saveDisabled;
    this.saveButton.textContent = !state.saveLabel || /^(save\b.*|close)$/i.test(state.saveLabel) ? "Save and close" : state.saveLabel;
    this.cancel.hidden = state.keeps;
    this.note.textContent = state.dirty && !state.keeps ? "Unsaved changes" : "";
    this.find.hidden = !state.searchable;
    if (!this.phone) this.search.hidden = !state.searchable;
    // A setup window was asked for, so the keyboard goes to it; a map or a
    // status window that a script opened leaves the command line alone.
    if (first && state.save && !this.phone) this.page.contentWindow?.focus();
  }

  /** The page changed tabs itself: a search would hide which one is open. */
  stepped() {
    if (this.query.value) this.clearSearch();
  }

  followTitle() {
    let inside = null;
    try { inside = this.page.contentDocument; } catch { return; }
    const follow = () => {
      const name = inside?.title?.trim();
      if (!name || name === this.name) return;
      this.name = name;
      this.title.textContent = name.replace(/\s+v?\d+(\.\d+)+\S*$/i, "");
      this.title.title = name;
      this.el.setAttribute("aria-label", name);
      this.settle();
      this.ontitle?.(name);
    };
    follow();
    if (inside?.head) new MutationObserver(follow).observe(inside.head, { subtree: true, childList: true, characterData: true });
  }

  // ---- Save, Close, search, keys ----

  save() {
    this.query.blur();
    this.api?.save();
  }

  close() {
    if (this.state.keeps) this.save();
    else if (this.state.save && this.api?.edits()) this.ask();
    else this.onclose();
  }

  ask() {
    if (this.asking) return;
    if (this.tucked) this.tuck(false);
    const done = (run) => () => { this.asking.remove(); this.asking = null; run?.(); };
    const save = h("button.lich-save", { onclick: done(() => this.save()) }, "Save and close");
    this.asking = h("div.lich-ask", { onkeydown: (event) => { if (event.key === "Escape") { event.stopPropagation(); done()(); } } },
      h("div", { role: "alertdialog", "aria-label": "Save your changes?" },
        h("strong", null, "Save your changes?"), h("span", null, "Closing now would lose them."),
        save, h("button.lich-cancel", { onclick: done(() => this.onclose()) }, "Close without saving"),
        h("button.lich-keep", { onclick: done() }, "Keep editing")));
    this.el.append(this.asking);
    save.focus();
  }

  toggleSearch() {
    this.search.hidden = !this.search.hidden;
    if (this.search.hidden) this.clearSearch();
    else { this.tuck(false); this.query.focus(); }
  }

  clearSearch() {
    this.query.value = "";
    this.api?.search("");
  }

  /** Tab moves through the window's tabs, from the frame as from the page. */
  key(event) {
    if (event.key !== "Tab" || event.ctrlKey || event.altKey || event.metaKey || this.asking || this.state.tabs < 2) return;
    if (this.api?.step(event.shiftKey ? -1 : 1)) {
      event.preventDefault();
      this.page.contentWindow?.focus();
    }
  }

  // ---- Where it sits: desktop ----

  float(size, offset) {
    this.offset = offset;
    this.centre(size?.w || 560, (size?.h || 440) + CHROME_PX);
    // Shown once its page says what it is, or soon after if it never does.
    this.el.classList.add("opening");
    setTimeout(() => this.el.classList.remove("opening"), 1200);
    this.bar.addEventListener("pointerdown", (event) => {
      if (event.target.closest("button, input, label") || this.el.classList.contains("max")) return;
      const { x, y } = this.box;
      this.drag(event, this.bar, (dx, dy) => this.put({ ...this.box, x: x + dx, y: y + dy }));
    });
    this.bar.addEventListener("dblclick", (event) => { if (!event.target.closest("button, input, label")) this.toggleMax(); });
    this.onresize = () => this.put(this.box);
    addEventListener("resize", this.onresize);
  }

  handle() {
    return h("span.lich-size", { "aria-hidden": "true", onpointerdown: (event) => {
      if (this.el.classList.contains("max")) {
        this.box = { x: this.el.offsetLeft, y: this.el.offsetTop, w: this.el.offsetWidth, h: this.el.offsetHeight };
        this.toggleMax();
      }
      const { w, h: high } = this.box;
      this.drag(event, event.currentTarget, (dx, dy) => this.put({ ...this.box, w: w + dx, h: high + dy }));
    } });
  }

  drag(event, grip, move) {
    if (event.button) return;
    event.preventDefault();
    const [x, y] = [event.clientX, event.clientY];
    grip.setPointerCapture(event.pointerId);
    // The page under the pointer would swallow the moves.
    this.el.classList.add("moving");
    const follow = (moved) => { this.moved = true; move(moved.clientX - x, moved.clientY - y); };
    grip.addEventListener("pointermove", follow);
    grip.addEventListener("lostpointercapture", () => {
      this.el.classList.remove("moving");
      grip.removeEventListener("pointermove", follow);
      this.remember();
    }, { once: true });
  }

  put(box) {
    this.box = fitBox(box, { width: innerWidth, height: innerHeight });
    Object.assign(this.el.style, { left: `${this.box.x}px`, top: `${this.box.y}px`, width: `${this.box.w}px`, height: `${this.box.h}px` });
  }

  toggleMax(on = !this.el.classList.contains("max")) {
    this.showMax(on);
    this.moved = true;
    this.remember();
  }

  showMax(on) {
    this.el.classList.toggle("max", on);
    const label = on ? "Back to its own size" : "Fill the screen";
    this.max.title = label;
    this.max.setAttribute("aria-label", label);
  }

  centre(w, high) {
    const cap = { w: Math.min(w, innerWidth - 48), h: Math.min(high, innerHeight - 48) };
    this.put({ x: Math.round((innerWidth - cap.w) / 2) + this.offset, y: Math.round((innerHeight - cap.h) / 2) + this.offset, ...cap });
  }

  /** Keep where the player left it; its size alone if they never moved it. */
  remember() {
    if (this.phone || this.alone || !this.settled) return;
    const { x, y, w, h: high } = this.box;
    const place = this.moved ? { x, y, w, h: high, max: this.el.classList.contains("max") } : { w, h: high };
    try { localStorage.setItem(PLACES, JSON.stringify({ ...readPlaces(), [this.settled]: place })); } catch { /* private browsing */ }
  }

  /**
   * Once the page and its name are known: back to where a window of this name
   * was last left. Lich keeps one size for every device, so the size it asks
   * for may be a phone's; this browser keeps its own from the first time on.
   */
  settle() {
    const key = windowKey(this.name);
    if (this.phone || this.alone || this.moved || !this.state.ready || !key || this.settled === key) return;
    this.settled = key;
    const place = readPlaces()[key];
    if (place?.x !== undefined) {
      this.put(place);
      this.moved = true;
      this.showMax(Boolean(place.max));
    } else if (place) this.centre(place.w, place.h);
    else {
      if (this.state.searchable) this.centre(Math.max(this.box.w, SETTINGS_PX.w), Math.max(this.box.h, SETTINGS_PX.h));
      this.remember();
    }
    this.el.classList.remove("opening");
  }

  // ---- Where it sits: phone ----

  tuck(on) {
    if (!this.phone || this.tucked === on) return;
    this.tucked = on;
    this.el.classList.toggle("tucked", on);
    this.grab.setAttribute("aria-label", on ? "Bring the window back" : "Tuck the window away");
    // It waits just above the command line, wherever the keyboard moves that.
    const console = document.getElementById("console");
    const rest = () => { this.el.style.top = this.tucked && console ? `${console.getBoundingClientRect().top - this.bar.offsetHeight - 6}px` : ""; };
    this.resting?.disconnect();
    if (on && console) {
      this.resting = new ResizeObserver(rest);
      for (const el of [console, document.getElementById("app")]) if (el) this.resting.observe(el);
    }
    rest();
    this.ontuck?.(on);
  }

  remove() {
    this.repaint.disconnect();
    this.resting?.disconnect();
    if (this.onresize) removeEventListener("resize", this.onresize);
    this.el.remove();
  }
}
