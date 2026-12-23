/** Menus: one popover component for menu bar, pull-downs, game links and phone sheets. */
import { h, icon } from "./dom.js";

let current = null;
let lastClosed = { anchor: null, at: 0 };

export function closeMenu() {
  current?.close();
}

/**
 * Answer a right-click with a menu. On a Mac the event comes with the button
 * still down, and Safari takes its release as a click outside the menu, so
 * wait for that first.
 */
export function openContextMenu(event, items, options) {
  event.preventDefault();
  const open = () => openMenu({ x: event.clientX, y: event.clientY }, items, options);
  if (event.buttons) addEventListener("pointerup", () => setTimeout(open), { once: true });
  else open();
}

/**
 * Open a menu by an element (or a {x, y} point).
 *
 * Items: { label, icon, hint, checked, badge, danger, disabled, run },
 * { label, items } for a nested page, { heading }, { separator: true }.
 * A `checked` item with `keep` toggles in place and leaves the menu open.
 * { node: () => element } puts a control of the caller's in the list.
 * `items` may be a promise; `filter` adds a search box with that placeholder.
 * Opening again from the same anchor closes it, as a pull-down should.
 */
export function openMenu(anchor, items, { title = "", filter = "", onclose = null } = {}) {
  if (lastClosed.anchor === anchor && performance.now() - lastClosed.at < 250) {
    lastClosed = { anchor: null, at: 0 };
    return null;
  }
  closeMenu();
  const el = h("div.menu", { popover: "auto", role: "menu", "aria-label": title || "Menu" });
  const pages = [];
  const element = anchor instanceof Element ? anchor : null;
  const menu = {
    el,
    setItems(next) {
      pages.length = 0;
      paint(next, title);
    },
    close() {
      if (el.matches(":popover-open")) el.hidePopover();
    },
  };

  function choose(item) {
    if (item.items) {
      paint(item.items, item.label, item.filter);
      return;
    }
    if (item.keep) {
      item.checked = !item.checked;
      item.run?.();
      draw();
      return;
    }
    menu.close();
    item.run?.();
  }

  function paint(list, heading, search = "") {
    pages.push({ list, heading, search });
    draw();
  }

  function draw() {
    const { list, heading, search } = pages.at(-1);
    const body = h("div.menu-items");
    const rows = list.filter(Boolean).map((item) => {
      if (item.separator) return h("hr");
      if (item.node) return item.node();
      if (item.heading) return h("div.menu-heading", null, item.heading);
      const checkable = item.checked !== undefined;
      return h("button.menu-item", {
        role: checkable ? "menuitemcheckbox" : "menuitem",
        "aria-checked": checkable ? String(Boolean(item.checked)) : null,
        "aria-haspopup": item.items ? "menu" : null,
        class: item.danger ? "danger" : null,
        disabled: Boolean(item.disabled),
        onclick: () => choose(item),
      },
      item.checked ? icon("check", "lead") : item.icon ? icon(item.icon, "lead") : h("span.lead"),
      h("span.menu-label", null, item.label),
      item.badge ? h("span.badge", null, String(item.badge)) : null,
      item.hint ? h("span.menu-hint", null, item.hint) : null,
      item.items ? icon("next") : null);
    });
    body.append(...rows);
    if (!rows.length) body.append(h("p.empty", null, "Nothing here"));
    const box = search ? h("input.menu-filter", {
      type: "search", placeholder: search, "aria-label": search, autocomplete: "off", spellcheck: false,
      oninput: () => {
        const words = box.value.toLowerCase();
        for (const row of rows) {
          row.hidden = words !== "" && !(row.matches(".menu-item") && row.textContent.toLowerCase().includes(words));
        }
      },
    }) : null;
    el.replaceChildren(...[
      pages.length > 1
        ? h("button.menu-back", { onclick: () => { pages.pop(); draw(); } }, icon("back"), heading)
        : heading ? h("div.menu-title", null, heading) : null,
      box, body,
    ].filter(Boolean));
    place();
    if (matchMedia("(pointer: fine)").matches) (box || body.querySelector("button:not(:disabled)"))?.focus({ preventScroll: true });
  }

  function place() {
    if (!el.matches(":popover-open") || document.documentElement.dataset.mode === "compact") {
      el.style.left = el.style.top = "";
      return;
    }
    const at = element?.isConnected
      ? element.getBoundingClientRect()
      : { left: anchor.x ?? 0, right: anchor.x ?? 0, top: anchor.y ?? 0, bottom: anchor.y ?? 0 };
    const gap = 6;
    const [width, height] = [el.offsetWidth, el.offsetHeight];
    const left = at.left + width > innerWidth - gap ? at.right - width : at.left;
    const below = at.bottom + gap + height <= innerHeight - gap;
    const top = below ? at.bottom + gap : at.top - gap - height;
    el.style.left = `${Math.max(gap, Math.min(left, innerWidth - width - gap))}px`;
    el.style.top = `${Math.max(gap, Math.min(top, innerHeight - height - gap))}px`;
  }

  el.addEventListener("keydown", (event) => {
    const buttons = [...el.querySelectorAll("button:not(:disabled):not([hidden])")];
    const at = buttons.indexOf(document.activeElement);
    const typing = document.activeElement?.matches("input");
    if (event.key === "ArrowDown") buttons[(at + 1) % buttons.length]?.focus();
    else if (event.key === "ArrowUp") buttons[(at - 1 + buttons.length) % buttons.length]?.focus();
    else if (event.key === "ArrowRight" && !typing && document.activeElement?.getAttribute("aria-haspopup")) document.activeElement.click();
    else if (event.key === "ArrowLeft" && !typing && pages.length > 1) { pages.pop(); draw(); }
    else if (event.key === "Enter" && typing) buttons.find((button) => button.matches(".menu-item"))?.click();
    else return;
    event.preventDefault();
    event.stopPropagation();
  });
  el.addEventListener("toggle", (event) => {
    if (event.newState !== "closed") return;
    lastClosed = { anchor, at: performance.now() };
    if (current === menu) current = null;
    element?.setAttribute("aria-expanded", "false");
    el.remove();
    onclose?.();
  });

  // Everything outside an open modal dialog is inert, menus included.
  (document.querySelector("dialog[open]") || document.body).append(el);
  current = menu;
  element?.setAttribute("aria-expanded", "true");
  el.showPopover();
  if (typeof items?.then === "function") {
    paint([{ heading: "Loading…" }], title, filter);
    items.then((list) => { if (current === menu) { pages.length = 0; paint(list, title, filter); } });
  } else {
    paint(items, title, filter);
  }
  return menu;
}

/** Score a query against a label: prefix, then word start, then letters in order. */
export function matchScore(query, label) {
  const [q, text] = [query.toLowerCase().trim(), label.toLowerCase()];
  if (!q) return 1;
  if (text.startsWith(q)) return 100 - text.length / 100;
  if (text.split(/[\s:·-]+/).some((word) => word.startsWith(q))) return 60 - text.length / 100;
  if (text.includes(q)) return 40 - text.length / 100;
  let at = 0;
  for (const letter of q) {
    at = text.indexOf(letter, at) + 1;
    if (!at) return 0;
  }
  return 10 - text.length / 100;
}

/** The command palette: every action, plus "send this to the game". */
export function openPalette(entries, send) {
  const dialog = h("dialog.palette", { "aria-label": "Command palette" });
  const list = h("div.palette-list", { role: "listbox" });
  let shown = [];
  let selected = 0;
  const input = h("input", {
    type: "text", placeholder: "Find a window, action or setting — or type a game command",
    "aria-label": "Search actions", autocomplete: "off", spellcheck: false, autocapitalize: "off",
  });
  const run = (entry) => {
    dialog.close();
    entry?.run();
  };
  const paint = () => {
    list.replaceChildren(...shown.map((entry, index) => h("button.menu-item", {
      role: "option", "aria-selected": String(index === selected), tabindex: "-1", onclick: () => run(entry),
    }, icon(entry.icon || "spark", "lead"), h("span.menu-label", null, entry.label),
    h("span.menu-hint", null, entry.group || ""))));
    list.children[selected]?.scrollIntoView({ block: "nearest" });
  };
  const search = () => {
    const query = input.value;
    shown = entries.map((entry, order) => ({ entry, order, score: matchScore(query, entry.label) }))
      .filter(({ score }) => score > 0)
      .sort((a, b) => b.score - a.score || a.order - b.order)
      .slice(0, 40).map(({ entry }) => entry);
    if (query.trim()) {
      const command = { label: `Send “${query.trim()}” to the game`, icon: "send", group: "Command", run: () => send(query.trim()) };
      if (/^[.;]/.test(query)) shown.unshift(command);
      else shown.push(command);
    }
    selected = 0;
    paint();
  };
  input.addEventListener("input", search);
  dialog.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown") selected = Math.min(shown.length - 1, selected + 1);
    else if (event.key === "ArrowUp") selected = Math.max(0, selected - 1);
    else if (event.key === "Enter") { event.preventDefault(); run(shown[selected]); return; }
    else return;
    event.preventDefault();
    paint();
  });
  dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
  dialog.addEventListener("close", () => dialog.remove());
  dialog.append(h("div.palette-input", null, icon("search"), input), list);
  document.body.append(dialog);
  search();
  dialog.showModal();
}
