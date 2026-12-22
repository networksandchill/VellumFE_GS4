/**
 * Quick buttons: actions that float over the phone's story.
 *
 * What is saved is a list of { group, label, x, y }: which action, and where,
 * as fractions of the free space (1, 1 is the bottom right corner), so a
 * layout fits any screen. With nothing saved, the host's own floating macros
 * are shown, or else the first few actions, so there is something to change.
 */
import { macroEntries } from "../despana/macros.js";
import { h, icon, emptyNote } from "./dom.js";
import { actionIcon } from "./icons.js";

const HOLD_MS = 450;
const MOVE_PX = 6;
const PER_COLUMN = 5;
const STARTERS = 3;

const fraction = (value, fallback) => (Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : fallback);

/** Up the right edge from the bottom, then a second column. */
export function defaultPlace(index) {
  return { x: 1 - Math.floor(index / PER_COLUMN) * 0.34, y: 1 - (index % PER_COLUMN) * 0.17 };
}

export function sameAction(a, b) {
  return a.label === b.label && (a.group || null) === (b.group || null);
}

/** Match the saved list to the actions that still exist. */
export function resolveButtons(saved, macros) {
  const entries = macroEntries(macros);
  const floating = entries.filter(({ group }) => group === null);
  const starters = floating.length ? floating : entries.slice(0, STARTERS);
  const list = Array.isArray(saved) ? saved : starters.map(({ group, button }) => ({ group, label: button.label }));
  return list.flatMap((item, index) => {
    const entry = entries.find(({ group, button }) => sameAction(item, { group, label: button.label }));
    if (!entry) return [];
    const place = defaultPlace(index);
    return [{ group: entry.group, label: entry.button.label, button: entry.button, x: fraction(item.x, place.x), y: fraction(item.y, place.y) }];
  });
}

export const savedForm = (buttons) => buttons.map(({ group, label, x, y }) => ({ group, label, x, y }));

/** Add an action in the first free default place, or take it away. */
export function toggleButton(buttons, action) {
  if (buttons.some((entry) => sameAction(entry, action))) return buttons.filter((entry) => !sameAction(entry, action));
  let index = 0;
  const taken = ({ x, y }) => buttons.some((entry) => Math.abs(entry.x - x) < 0.12 && Math.abs(entry.y - y) < 0.1);
  while (index < 15 && taken(defaultPlace(index))) index += 1;
  return [...buttons, { ...action, ...defaultPlace(index) }];
}

/**
 * Pixel places for buttons of one size in a box. On a screen shorter than the
 * one they were arranged on, some would overlap; those step sideways, inward.
 */
export function spread(buttons, width, height, size, gap = 6) {
  const [roomX, roomY] = [Math.max(0, width - size), Math.max(0, height - size)];
  const placed = [];
  for (const { x, y } of buttons) {
    const spot = { left: x * roomX, top: y * roomY };
    const step = (x > 0.5 ? -1 : 1) * (size + gap);
    const hit = () => placed.some((other) => Math.abs(other.left - spot.left) < size && Math.abs(other.top - spot.top) < size);
    for (let left = spot.left; hit(); spot.left = left) {
      left += step;
      if (left < 0 || left > roomX) {
        // No free space this way; better overlapping than off the screen.
        spot.left = x * roomX;
        break;
      }
    }
    placed.push(spot);
  }
  return placed;
}

/** The buttons on screen. `onmove` saves; `onrun` presses. */
export class QuickLayer {
  constructor({ onrun, onmove, onhold = null }) {
    Object.assign(this, { onrun, onmove, onhold, arranging: false, buttons: [] });
    this.el = h("div.quick-layer", { role: "group", "aria-label": "Quick buttons" });
    new ResizeObserver(() => this.place()).observe(this.el);
  }

  update(buttons) {
    this.buttons = buttons;
    this.el.replaceChildren(...buttons.map((entry) => this.node(entry)));
    this.place();
  }

  place() {
    const nodes = [...this.el.children];
    if (!nodes.length || !this.el.clientWidth) return;
    const spots = spread(this.buttons, this.el.clientWidth, this.el.clientHeight, nodes[0].offsetWidth);
    nodes.forEach((node, index) => {
      node.style.left = `${spots[index].left}px`;
      node.style.top = `${spots[index].top}px`;
    });
  }

  arrange(on) {
    this.arranging = on;
    this.el.classList.toggle("arranging", on);
  }

  node(entry) {
    const { button } = entry;
    const node = h("button.quick", { style: { "--tone": button.color } },
      icon(actionIcon(button.label, button.command)), h("span", null, button.label));
    let start = null;
    let moved = false;
    let hold = null;
    node.addEventListener("pointerdown", (event) => {
      start = { x: event.clientX, y: event.clientY, left: node.offsetLeft, top: node.offsetTop };
      moved = false;
      node.setPointerCapture(event.pointerId);
      if (!this.arranging && this.onhold) hold = setTimeout(() => { moved = true; this.onhold(); }, HOLD_MS);
    });
    node.addEventListener("pointermove", (event) => {
      if (!start) return;
      const [dx, dy] = [event.clientX - start.x, event.clientY - start.y];
      if (!moved && Math.hypot(dx, dy) < MOVE_PX) return;
      clearTimeout(hold);
      moved = true;
      if (!this.arranging) return;
      const [roomX, roomY] = [this.el.clientWidth - node.offsetWidth, this.el.clientHeight - node.offsetHeight];
      entry.x = fraction((start.left + dx) / roomX, 0);
      entry.y = fraction((start.top + dy) / roomY, 0);
      node.style.left = `${entry.x * roomX}px`;
      node.style.top = `${entry.y * roomY}px`;
    });
    const end = () => {
      clearTimeout(hold);
      if (start && moved && this.arranging) this.onmove(this.buttons);
      start = null;
    };
    node.addEventListener("pointerup", end);
    node.addEventListener("pointercancel", end);
    node.addEventListener("click", () => {
      if (!moved && !this.arranging) this.onrun(button, node);
      moved = false;
    });
    node.addEventListener("contextmenu", (event) => event.preventDefault());
    return node;
  }
}

/** The checklist that decides which actions float; used on both devices. */
export function quickChecklist(ctx, onchange) {
  const buttons = ctx.phone.buttons();
  const groups = new Map();
  for (const { group, button } of macroEntries(ctx.view()?.macros)) {
    const name = group || "Floating";
    groups.set(name, [...(groups.get(name) || []), { group, label: button.label, button }]);
  }
  if (!groups.size) return [emptyNote("No actions yet. Add some in Settings on a desktop.")];
  return [...groups].map(([name, entries]) => h("section", null, h("h3", null, name),
    entries.map((entry) => h("label.pick", null,
      h("input", {
        type: "checkbox",
        checked: buttons.some((candidate) => sameAction(candidate, entry)),
        onchange: () => { ctx.phone.setButtons(toggleButton(ctx.phone.buttons(), entry)); onchange?.(); },
      }),
      icon(actionIcon(entry.label, entry.button.command)), h("span", null, entry.label)))));
}
