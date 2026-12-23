import { ICONS, iconMarkup } from "./icons.js";

/** Build an element: h("button.tile", { onclick }, "Text", node, null). */
export function h(spec, props = null, ...children) {
  const [tag, ...classes] = spec.split(".");
  const node = document.createElement(tag || "div");
  if (classes.length) node.className = classes.join(" ");
  if (tag === "button") node.type = "button";
  for (const [key, value] of Object.entries(props || {})) {
    if (value === null || value === undefined || value === false) continue;
    if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
    else if (key === "class") node.classList.add(...String(value).split(" ").filter(Boolean));
    else if (key === "style") for (const [name, css] of Object.entries(value)) { if (css !== null && css !== undefined) node.style.setProperty(name, css); }
    else if (key === "dataset") Object.assign(node.dataset, value);
    else if (key in node && !key.startsWith("aria") && key !== "role" && key !== "list") node[key] = value;
    else node.setAttribute(key, value === true ? "" : value);
  }
  node.append(...children.flat(Infinity).filter((child) => child !== null && child !== undefined && child !== false));
  return node;
}

export function icon(name, className = "") {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("class", `icon ${className}`.trim());
  svg.setAttribute("aria-hidden", "true");
  svg.innerHTML = iconMarkup(name) || ICONS.spark;
  return svg;
}

export function iconButton(name, label, onclick, props = {}) {
  return h("button.icon-button", { title: label, "aria-label": label, onclick, ...props }, icon(name));
}

export function emptyNote(text) {
  return h("p.empty", null, text);
}

/** Replace children only when the signature changed, so idle panels stay put. */
export function renderIfChanged(host, signature, build) {
  const key = typeof signature === "string" ? signature : JSON.stringify(signature);
  if (host._signature === key) return false;
  host._signature = key;
  host.replaceChildren(...[build()].flat());
  return true;
}

/**
 * Remember where a list was scrolled to and put it back after a redraw. The
 * game empties a list and fills it again a moment later, and an empty list
 * scrolls to its top; only a scroll by the player counts as a new place.
 */
export function keepScroll(el) {
  let place = 0;
  el.addEventListener("scroll", () => {
    const end = el.scrollHeight - el.clientHeight;
    const squeezed = el.scrollTop < place && end < place && el.scrollTop >= end - 1;
    if (el.isConnected && el.clientHeight && !squeezed) place = el.scrollTop;
  }, { passive: true });
  return () => { if (place && el.scrollTop !== place) el.scrollTop = place; };
}
