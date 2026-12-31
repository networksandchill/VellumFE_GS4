/**
 * Runs inside the page Lich serves for a script window. Lich keeps drawing the
 * page and handling every click; this restyles and rearranges what it drew,
 * and answers the Lumen frame around it (lich-frame.js), which holds the title,
 * search, Save and Close. Lich replaces its whole page on every change, so
 * all of this is applied again after each one.
 *
 * It does nothing unless that frame is there: the terminal's popups load the
 * same page and stay as they are.
 */

import { isSaveNote, keyOf, matches, nextTab, savesOnClose, stackOrder, swipeTurn } from "./lich-rules.js";
import { readableColor } from "./streams.js";
import { flickSpeed, readMove } from "./swipe.js";

const NARROW_PX = 620;
/** Fewer settings than this need no search box. */
const SEARCH_FROM = 12;
const SLIDE_MS = 220;
const CONTROLS = "input, select, textarea";

const root = document.documentElement;
const pages = document.getElementById("pages");
const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
const visible = (el) => el && !el.hidden && !el.disabled;
const words = (el) => (el?.textContent || "").replace(/\s+/g, " ").trim();

// ---- Reading the page ---------------------------------------------------------------------

/** The page's own Save and Cancel, by the keys Lich's settings forms give them. */
function findActions(buttons) {
  const byKey = (...keys) => keys.map((key) => buttons.find((button) => keyOf(button.dataset.cid) === key)).find(Boolean) || null;
  const named = (pattern) => buttons.find((button) => pattern.test(words(button))) || null;
  const save = byKey("save", "apply") || named(/^save\s*(&|and)\s*close$/i);
  return { save, cancel: save && (byKey("cancel", "close") || named(/^cancel$/i)) };
}

const valueOf = (control) => (["checkbox", "radio"].includes(control.type) ? control.checked : control.value);
const cidOf = (el) => el.closest("[data-cid]")?.dataset.cid || "";

// ---- State --------------------------------------------------------------------------------

let host = null; // the frame
let page = null;
let actions = { save: null, cancel: null };
let keeps = false; // closing saves, so there is nothing to lose
let query = "";
let first = new Map(); // what each control held before the player touched it
let touched = false;
let pressed = false; // a button that may have changed something was used
let waiting = null; // edits carried over from another window
let lastReport = "";

const currentPage = () => [...pages.children].find((el) => el.matches(".webui-page:not(.webui-picture-held)")) || null;
const tabsOf = () => page?.querySelector(".lumen-tabs") || null;
const tabButtons = () => [...(tabsOf()?.querySelectorAll(":scope > .tab-list > button, :scope > .tab-header > .tab-list > button") || [])];
const panels = () => [...(tabsOf()?.querySelectorAll(":scope > .tab-panel") || [])];
const controls = () => [...(page?.querySelectorAll(CONTROLS) || [])].filter((el) => !el.closest(".webui-table, .webui-choice-picker"));

function edits() {
  const changed = {};
  for (const control of controls()) {
    const cid = cidOf(control);
    if (cid && first.has(cid) && first.get(cid) !== valueOf(control)) changed[cid] = valueOf(control);
  }
  return changed;
}
const isDirty = () => Boolean(actions.save) && (pressed || (touched && Object.keys(edits()).length > 0));

function report() {
  if (!host) return;
  const buttons = tabButtons();
  const state = {
    ready: Boolean(page), form: Boolean(page?.classList.contains("lumen-form")),
    save: Boolean(actions.save), saveLabel: words(actions.save), saveDisabled: Boolean(actions.save?.disabled),
    keeps, dirty: isDirty(), tabs: buttons.filter(visible).length,
    searchable: Boolean(page?.classList.contains("lumen-form")) && controls().length >= SEARCH_FROM,
  };
  const text = JSON.stringify(state);
  if (text === lastReport) return;
  lastReport = text;
  host.changed(state);
}

// ---- Rearranging --------------------------------------------------------------------------

function liftActions() {
  actions = findActions([...page.querySelectorAll('button[data-cid]')].filter((button) => !button.closest("dialog, .webui-context-menu")));
  keeps = false;
  if (!actions.save) return;
  const rows = new Set();
  for (const button of [actions.save, actions.cancel].filter(Boolean)) {
    button.classList.add("lumen-lifted");
    rows.add(button.closest(".webui-columns, .webui-grid, .webui-stack"));
  }
  for (const note of page.querySelectorAll(".webui-text")) {
    if (!isSaveNote(words(note)) || note.querySelector("button")) continue;
    note.classList.add("lumen-lifted");
    keeps ||= savesOnClose(words(note));
  }
  for (const row of rows) {
    if (!row || row === page || [...row.children].some((child) => !child.classList.contains("lumen-lifted") && words(child))) continue;
    if (row.querySelector(CONTROLS)) continue;
    row.classList.add("lumen-lifted");
    if (row.previousElementSibling?.matches(".webui-divider")) row.previousElementSibling.classList.add("lumen-lifted");
  }
}

function markTabs() {
  const tabs = [...page.querySelectorAll(".webui-tabs")].find((el) => !el.parentElement.closest(".webui-tabs"));
  if (!tabs) return;
  tabs.classList.add("lumen-tabs");
  // Lich can keep every tab laid out so that its window fits the largest.
  // This one scrolls instead, so the closed ones needn't take up room.
  delete tabs.dataset.sizeToAll;
  const buttons = tabButtons();
  panels().forEach((panel, index) => { panel.dataset.lumenTab = words(buttons[index]); });
  // One tab has nowhere to go; its name is the window's title already.
  if (buttons.filter((button) => !button.hidden).length < 2) buttons[0]?.parentElement.classList.add("lumen-lifted");
  const list = buttons[0]?.parentElement;
  list?.addEventListener("scroll", () => fadeEnds(list), { passive: true });
  list?.addEventListener("wheel", (event) => { if (!event.deltaX) list.scrollLeft += event.deltaY; }, { passive: true });
  showTab(buttons.find((button) => button.getAttribute("aria-selected") === "true"));
}

function showTab(button) {
  const list = button?.parentElement;
  if (!list) return;
  list.scrollLeft = button.offsetLeft - (list.clientWidth - button.offsetWidth) / 2;
  fadeEnds(list);
}

/** Fade the end of the tab row that has more beyond it. */
function fadeEnds(list) {
  list.style.setProperty("--lumen-more-left", list.scrollLeft > 2 ? "28px" : "0px");
  list.style.setProperty("--lumen-more-right", list.scrollLeft < list.scrollWidth - list.clientWidth - 2 ? "28px" : "0px");
}

function markSheets() {
  const inner = panels().map((panel) => panel.querySelector(":scope > .webui-scroll > .webui-stack") || panel.querySelector(":scope > .webui-stack, :scope > .webui-scroll") || panel);
  if (inner.length) inner.forEach((el) => el.classList.add("lumen-sheet"));
  else page.querySelector(":scope > .webui-stack")?.classList.add("lumen-sheet");
}

const isLabel = (el) => el.matches(".webui-text") && !el.querySelector(CONTROLS);
const hasControl = (el) => Boolean(el.querySelector(CONTROLS));

function markColumns() {
  for (const row of page.querySelectorAll(".webui-columns")) {
    const cells = [...row.children];
    if (row.dataset.compact !== "true") {
      row.classList.add("lumen-cols");
      row.dataset.n = String(Math.min(6, cells.length));
    } else if (cells.length === 2 && isLabel(cells[0]) && hasControl(cells[1])) row.classList.add("lumen-pair");
    else if (cells.length > 2 && cells.some((cell) => hasControl(cell) || cell.matches("button"))) row.classList.add("lumen-wraps");
  }
  // On a phone a table of a few columns fits by wrapping its words instead of
  // running off the side, which leaves sideways to the tabs.
  for (const table of page.querySelectorAll(".webui-table")) table.classList.toggle("lumen-fitted", (table.rows[0]?.cells.length || 0) <= 4);
  for (const group of page.querySelectorAll(".webui-group")) {
    const rows = [...group.children].filter((el) => el.tagName !== "LEGEND");
    if (rows.length > 1 && rows.every((row) => row.matches(".lumen-cols") && [...row.children].every((cell) => cell.matches(".field.inline")))) group.classList.add("lumen-checks");
  }
  // A heading row followed by rows with as many cells is a table in disguise.
  for (const heads of page.querySelectorAll('.webui-columns[data-compact="true"]')) {
    const names = [...heads.children];
    if (names.length < 2 || !names.every(isLabel) || !names.every((el) => words(el))) continue;
    let row = heads.nextElementSibling;
    let found = 0;
    for (; row?.matches('.webui-columns[data-compact="true"]') && row.children.length === names.length; row = row.nextElementSibling) {
      row.classList.remove("lumen-pair", "lumen-wraps");
      row.classList.add("lumen-card");
      row.style.setProperty("--lumen-across", names.length > 3 ? "2" : "1");
      [...row.children].forEach((cell, index) => {
        if (isLabel(cell)) cell.classList.add(/^\W*$/.test(words(cell)) ? "lumen-blank" : "lumen-wide");
        else if (cell.matches(".field")) cell.dataset.lumenHead = words(names[index]).replace(/\s*\(\?\)$/, "");
      });
      found += 1;
    }
    if (found) heads.classList.add("lumen-heads");
  }
  for (const grid of page.querySelectorAll(".webui-grid")) {
    const cells = [...grid.children];
    const line = (value) => parseInt(value, 10) || 0;
    const placed = cells.map((cell) => ({
      cell, row: line(cell.style.gridRowStart || cell.style.gridRow), column: line(cell.style.gridColumnStart || cell.style.gridColumn),
      kind: cell.matches("button") ? "button" : isLabel(cell) ? "label" : cell.matches(".field") && !words(cell.querySelector(".field-label")) ? "bare" : "named",
    }));
    const order = stackOrder(placed);
    cells.forEach((cell, index) => cell.style.setProperty("--lumen-order", order[index]));
    // Column headings go to the cells under them once the columns fold.
    const top = Math.min(...placed.map(({ row }) => row));
    const heads = placed.filter(({ row }) => row === top);
    if (!top || heads.length < 2 || !heads.every(({ kind, cell }) => kind === "label" && words(cell))) continue;
    const under = placed.filter(({ row, kind, column }) => row > top && kind === "bare" && heads.some((head) => head.column === column));
    if (under.length < 2) continue;
    for (const { cell } of heads) cell.classList.add("lumen-headcell");
    for (const { cell, column } of under) cell.dataset.lumenHead = words(heads.find((head) => head.column === column).cell).replace(/\s*\(\?\)$/, "");
  }
}

/** Colours a script picked for a pale window, shifted just enough to read here. */
function readColors() {
  const surface = getComputedStyle(root).getPropertyValue("--lu-panel-solid").trim();
  if (!/^#/.test(surface)) return;
  const hex = (css) => {
    const part = /^rgba?\((\d+),\s*(\d+),\s*(\d+)/.exec(css);
    return part && `#${part.slice(1, 4).map((value) => Number(value).toString(16).padStart(2, "0")).join("")}`;
  };
  for (const el of [...page.querySelectorAll('[style*="color"]')].slice(0, 400)) {
    if (!el.style.color || el.closest('.webui-composite, .webui-story, [style*="background"]')) continue;
    // Kept, so that a change of theme starts from the script's own colour.
    const was = el.dataset.lumenColor ||= hex(el.style.color) || "";
    if (was) el.style.color = readableColor(was, surface, 4);
  }
}

/** The shape depends on the room there is, so this also runs on every resize. */
function fit() {
  const narrow = innerWidth <= NARROW_PX;
  root.classList.toggle("lumen-narrow", narrow);
  if (!page?.classList.contains("lumen-form")) return;
  for (const wrap of page.querySelectorAll(".webui-table-wrap")) wrap.classList.toggle("lumen-pans", wrap.scrollWidth > wrap.clientWidth + 1);
  for (const grid of page.querySelectorAll(".webui-grid")) {
    if (grid.closest(".webui-composite, .webui-overlay") || !grid.querySelector(CONTROLS)) continue;
    grid.classList.remove("lumen-stacked", "lumen-tight");
    const box = grid.parentElement;
    const over = () => box.clientWidth && grid.scrollWidth > box.clientWidth + 1;
    // First the boxes give up their width, then the columns fold.
    if (!narrow && over()) grid.classList.add("lumen-tight");
    if (narrow || over()) grid.classList.add("lumen-stacked");
  }
}

function applySearch() {
  const on = Boolean(query.trim()) && Boolean(page?.classList.contains("lumen-form"));
  root.classList.toggle("lumen-searching", on);
  if (!page) return;
  for (const el of page.querySelectorAll(".lumen-miss")) el.classList.remove("lumen-miss");
  const tabs = tabButtons();
  const selected = tabs.findIndex((button) => button.getAttribute("aria-selected") === "true");
  panels().forEach((panel, index) => { panel.inert = !on && index !== selected; });
  let hits = 0;
  if (on) {
    const labelled = ".lumen-card, .lumen-pair";
    const units = [...page.querySelectorAll(`${labelled}, .field, .webui-table-wrap`)]
      .filter((el) => el.matches(labelled) || !el.closest(labelled));
    const miss = (el) => el.classList.add("lumen-miss");
    for (const unit of units) {
      const group = unit.closest(".webui-group");
      const said = [unit, ...unit.querySelectorAll("[title], [placeholder]")].flatMap((el) => [el.title, el.placeholder]);
      const text = [words(unit), ...said, words(group?.querySelector(":scope > legend")), unit.closest(".tab-panel")?.dataset.lumenTab].filter(Boolean).join(" ");
      if (matches(query, text)) hits += 1;
      else miss(unit);
    }
    // Whatever is left with nothing to show goes too, from the inside out.
    const kept = units.filter((unit) => !unit.classList.contains("lumen-miss"));
    const boxes = [...page.querySelectorAll(".tab-panel, .lumen-sheet .webui-group, .lumen-sheet .webui-columns, .lumen-sheet .webui-stack, .lumen-sheet .webui-grid")];
    for (const box of boxes) if (!kept.some((unit) => box.contains(unit) || unit.contains(box))) miss(box);
  }
  none.classList.toggle("shown", on && !hits);
}

const none = document.createElement("p");
none.className = "lumen-none";
none.textContent = "No setting matches that. Try a shorter word.";

function dress() {
  page = currentPage();
  if (!page) {
    actions = { save: null, cancel: null };
    report();
    return;
  }
  drag = null;
  liftActions();
  const form = Boolean(actions.save || page.querySelector(".webui-tabs") || (page.querySelector(".field") && !page.querySelector(".webui-composite")));
  page.classList.toggle("lumen-form", form);
  if (form) {
    markTabs();
    markSheets();
    markColumns();
  }
  readColors();
  for (const control of controls()) {
    const cid = cidOf(control);
    if (cid && !first.has(cid)) first.set(cid, valueOf(control));
  }
  fit();
  applySearch();
  if (waiting) restore();
  report();
}

/** Type the edits made in the window this one replaces back in. */
function restore() {
  const carried = waiting;
  waiting = null;
  for (const control of controls()) {
    const value = carried.edits[cidOf(control)];
    if (value === undefined || value === valueOf(control)) continue;
    touched = true;
    if (typeof value === "boolean") control.click();
    else {
      control.value = value;
      for (const type of ["input", "change"]) control.dispatchEvent(new Event(type, { bubbles: true }));
    }
  }
  pressed ||= carried.pressed;
}

// ---- Tabs: keys and swipes ------------------------------------------------------------------

function pick(button) {
  if (!button) return;
  document.activeElement?.blur?.(); // commits what was being typed
  button.click();
  showTab(button);
}

function neighbour(by, wrap) {
  const buttons = tabButtons();
  const at = buttons.findIndex((button) => button.getAttribute("aria-selected") === "true");
  return { buttons, at, to: nextTab(buttons.map(visible), at, by, wrap) };
}

function step(by) {
  const { buttons, to } = neighbour(by, true);
  if (to < 0) return false;
  host?.stepped?.();
  pick(buttons[to]);
  return true;
}

addEventListener("keydown", (event) => {
  if (event.key !== "Tab" || event.ctrlKey || event.altKey || event.metaKey) return;
  if (document.querySelector("dialog[open]") || !page?.classList.contains("lumen-form")) return;
  if (tabButtons().filter(visible).length < 2) return;
  event.preventDefault();
  event.stopImmediatePropagation();
  step(event.shiftKey ? -1 : 1);
}, true);

let drag = null;

/** Something under the finger wants the sideways move for itself. */
function takesSideways(target) {
  if (target.closest?.("input[type=range], .webui-composite, .split-handle, .tab-list, .webui-story, dialog")) return true;
  for (let el = target; el && el !== page; el = el.parentElement) {
    if (el.scrollWidth > el.clientWidth + 1 && /auto|scroll/.test(getComputedStyle(el).overflowX)) return true;
  }
  return false;
}

/** Stand a hidden tab beside the open one while the finger moves. */
function setBeside(index) {
  const panel = panels()[index];
  const open = panels()[drag.at];
  if (!panel) return null;
  drag.styles.set(panel, panel.style.cssText);
  Object.assign(panel.style, { position: "absolute", top: `${open.offsetTop}px`, left: "0", width: `${open.offsetWidth}px`, height: `${open.offsetHeight}px`, visibility: "visible", overflow: "hidden" });
  panel.hidden = false; // last: it would take half the open one's room
  return panel;
}

function place(dx, animate = false) {
  const ease = animate && !still() ? `transform ${SLIDE_MS}ms cubic-bezier(.2, .8, .3, 1)` : "none";
  const put = (panel, x) => { if (panel) Object.assign(panel.style, { transition: ease, transform: `translateX(${x}px)` }); };
  put(drag.panel, dx);
  put(drag.before, dx - drag.width);
  put(drag.after, dx + drag.width);
}

pages.addEventListener("pointerdown", (event) => {
  if (event.pointerType === "mouse" || !event.isPrimary || root.classList.contains("lumen-searching")) return;
  if (drag?.settle) drag.settle();
  drag = null;
  if (tabButtons().filter(visible).length < 2 || !event.target.closest(".lumen-tabs") || takesSideways(event.target)) return;
  drag = { id: event.pointerId, x: event.clientX, y: event.clientY, on: false, samples: [] };
});

pages.addEventListener("pointermove", (event) => {
  if (!drag || drag.settle || event.pointerId !== drag.id) return;
  if (!drag.on) {
    const move = readMove(event.clientX - drag.x, event.clientY - drag.y);
    if (move === "scroll") drag = null;
    if (move !== "swipe") return;
    const { at, to: before } = neighbour(-1, false);
    const { to: after } = neighbour(1, false);
    Object.assign(drag, { on: true, at, left: before, right: after, x: event.clientX, panel: panels()[at] });
    drag.width = drag.panel.offsetWidth;
    drag.styles = new Map([[drag.panel, drag.panel.style.cssText]]);
    drag.before = before >= 0 ? setBeside(before) : null;
    drag.after = after >= 0 ? setBeside(after) : null;
    try { pages.setPointerCapture(event.pointerId); } catch { /* already lifted */ }
  }
  let dx = event.clientX - drag.x;
  if ((dx > 0 && !drag.before) || (dx < 0 && !drag.after)) dx /= 4; // nothing that way
  drag.samples.push({ x: event.clientX, t: event.timeStamp });
  drag.dx = dx;
  place(dx);
});

function lift(event) {
  if (!drag || drag.settle || event.pointerId !== drag.id) return;
  if (!drag.on) { drag = null; return; }
  const move = drag;
  move.samples.push({ x: event.type === "pointerup" ? event.clientX : move.samples.at(-1).x, t: event.timeStamp });
  const turn = event.type !== "pointerup" ? 0
    : swipeTurn({ dx: move.dx || 0, speed: flickSpeed("right", move.samples), width: move.width, before: move.before, after: move.after });
  place(-turn * move.width, true);
  const timer = setTimeout(() => move.settle?.(), still() ? 0 : SLIDE_MS + 20);
  move.settle = () => {
    clearTimeout(timer);
    move.settle = null;
    const target = turn < 0 ? move.left : move.right;
    if (move.panel.isConnected) {
      const buttons = tabButtons();
      // Show the new tab now; Lich's own redraw follows a moment later.
      for (const [panel, index] of [[move.panel, move.at], [move.before, move.left], [move.after, move.right]]) {
        if (!panel) continue;
        panel.style.cssText = move.styles.get(panel);
        panel.hidden = index !== (turn ? target : move.at);
        panel.inert = panel.hidden;
      }
      if (turn) {
        pick(buttons[target]);
        buttons.forEach((button, index) => button.setAttribute("aria-selected", String(index === target)));
      }
    }
    if (drag === move) drag = null;
  };
  const swallow = (click) => { if (click.isTrusted) { click.stopPropagation(); click.preventDefault(); } };
  addEventListener("click", swallow, { capture: true, once: true });
  setTimeout(() => removeEventListener("click", swallow, { capture: true }), 60);
}
pages.addEventListener("pointerup", lift);
pages.addEventListener("pointercancel", lift);

// ---- Double taps ----------------------------------------------------------------------------

/**
 * Tables edit and move their rows on a double click. The first tap selects,
 * which redraws the page, so a phone never sees two clicks on one element.
 */
let tap = { at: 0, x: 0, y: 0 };
let doubled = 0;
addEventListener("dblclick", (event) => { if (event.isTrusted) doubled = performance.now(); }, true);
pages.addEventListener("click", (event) => {
  if (!event.isTrusted || event.pointerType !== "touch" || !event.target.closest?.(".webui-table td") || event.target.matches(CONTROLS)) return;
  const now = performance.now();
  const second = now - tap.at < 450 && Math.hypot(event.clientX - tap.x, event.clientY - tap.y) < 24;
  tap = { at: second ? 0 : now, x: event.clientX, y: event.clientY };
  if (!second) return;
  setTimeout(() => {
    if (performance.now() - doubled < 400) return; // the browser sent its own
    document.elementFromPoint(tap.x, tap.y)?.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, detail: 2, clientX: tap.x, clientY: tap.y }));
  }, 90);
}, true);

// ---- Edits --------------------------------------------------------------------------------

for (const type of ["input", "change"]) {
  pages.addEventListener(type, (event) => {
    if (!event.isTrusted || !event.target.matches?.(CONTROLS)) return;
    touched = true;
    // A table's cells go to the script as they are typed, not with Save.
    if (event.target.closest(".webui-table")) pressed ||= Boolean(actions.save);
    report();
  });
}
pages.addEventListener("click", (event) => {
  if (!event.isTrusted) return;
  const button = event.target.closest?.("button");
  if (button?.closest(".webui-number-stepper")) touched = true;
  else if (button && !button.closest(".tab-list, th, .webui-context-menu") && !button.classList.contains("lumen-lifted") && actions.save) pressed = true;
  setTimeout(report);
});

// ---- The frame ----------------------------------------------------------------------------

const api = {
  save() {
    document.activeElement?.blur?.();
    // A blur can redraw the page, so press the button that is there afterwards.
    setTimeout(() => actions.save?.click(), 60);
  },
  search(text) {
    query = text;
    applySearch();
  },
  step,
  edits: () => (isDirty() ? { edits: edits(), pressed } : null),
  carry(edited) {
    waiting = edited;
    if (page && edited) { restore(); report(); }
  },
  theme(vars, { touch }) {
    for (const [name, value] of Object.entries(vars)) root.style.setProperty(name, value);
    root.classList.toggle("lumen-touch", touch);
    if (!page) return;
    readColors();
    fit(); // a theme can bring a wider font
  },
};

function start(frame) {
  host = frame;
  root.classList.add("lumen");
  document.body.append(none);
  host.ready(api);
  new MutationObserver(dress).observe(pages, { childList: true });
  addEventListener("resize", () => { fit(); showTab(tabButtons().find((button) => button.getAttribute("aria-selected") === "true")); });
  document.fonts?.addEventListener("loadingdone", fit);
  dress();
}

let around = null;
try { around = window.frameElement?.lumenFrame; } catch { /* framed by someone else */ }
if (around && pages) start(around);
