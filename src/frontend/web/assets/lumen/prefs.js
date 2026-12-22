/**
 * Appearance. Some settings are the same everywhere; others (text size) are
 * kept separately for desktops and phones, and either can be set from here.
 * The host holds the real copy; this browser keeps one to paint with at once.
 */

import { inkOn } from "./streams.js";

const KEY = "lumen-prefs-v2";
const FIRST_KEY = "lumen-prefs";

export const THEMES = Object.freeze([
  { id: "sapphire", name: "Sapphire", surface: "#0a131a" },
  { id: "ember", name: "Ember", surface: "#171010" },
  { id: "verdant", name: "Verdant", surface: "#0a1512" },
  { id: "parchment", name: "Parchment", surface: "#f3ead6" },
]);

export const FONTS = Object.freeze([
  { id: "sans", name: "Alegreya Sans" },
  { id: "serif", name: "Alegreya" },
  { id: "system", name: "System" },
  { id: "mono", name: "Monospace" },
]);

export const BUTTON_SIZES = Object.freeze([
  { id: "small", name: "Small" },
  { id: "medium", name: "Medium" },
  { id: "large", name: "Large" },
]);

export const DEFAULTS = Object.freeze({
  appearance: Object.freeze({ theme: "sapphire", font: "sans", prompts: false, bold: false, roomBand: true, roomColor: "", numpad: true, mapMode: "drawn" }),
  desktop: Object.freeze({ size: 17, backdrop: true }),
  mobile: Object.freeze({ size: 18, backdrop: true, buttonSize: "medium", buttonFade: 15 }),
  /** This browser only. */
  local: Object.freeze({ macroGroup: "" }),
});
const SECTIONS = Object.keys(DEFAULTS);

const clamp = (value, min, max, fallback) => Math.min(max, Math.max(min, Math.round(value) || fallback));

export function normalizePrefs(raw) {
  const prefs = {};
  for (const section of SECTIONS) {
    prefs[section] = { ...DEFAULTS[section] };
    for (const [key, fallback] of Object.entries(DEFAULTS[section])) {
      if (typeof raw?.[section]?.[key] === typeof fallback) prefs[section][key] = raw[section][key];
    }
  }
  const { appearance, desktop, mobile } = prefs;
  if (!THEMES.some(({ id }) => id === appearance.theme)) appearance.theme = DEFAULTS.appearance.theme;
  if (!FONTS.some(({ id }) => id === appearance.font)) appearance.font = DEFAULTS.appearance.font;
  if (!BUTTON_SIZES.some(({ id }) => id === mobile.buttonSize)) mobile.buttonSize = DEFAULTS.mobile.buttonSize;
  // Empty means: go with the theme.
  if (!/^#[0-9a-f]{6}$/i.test(appearance.roomColor)) appearance.roomColor = "";
  desktop.size = clamp(desktop.size, 12, 28, DEFAULTS.desktop.size);
  mobile.size = clamp(mobile.size, 12, 28, DEFAULTS.mobile.size);
  mobile.buttonFade = Math.min(80, Math.max(0, Math.round(mobile.buttonFade)));
  return prefs;
}

export function readJson(key) {
  try {
    return JSON.parse(localStorage.getItem(key));
  } catch {
    return null;
  }
}

export function writeJson(key, value) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Private windows may refuse storage; the page works without it.
  }
}

/** The first Lumen kept one flat set per browser; it was a desktop's. */
function firstPrefs() {
  const old = readJson(FIRST_KEY);
  return old ? { appearance: old, desktop: old, local: old } : null;
}

export class Prefs {
  constructor(device = "desktop") {
    this.device = device;
    const stored = readJson(KEY) || firstPrefs();
    /** Did this browser have settings of its own before now? */
    this.stored = Boolean(stored);
    this.values = normalizePrefs(stored);
    this.listeners = new Set();
    /** Set by the app: sends { section: changes } to the host. */
    this.save = null;
  }

  sectionOf(key, device = this.device) {
    if (key in DEFAULTS.appearance) return "appearance";
    return key in DEFAULTS.local ? "local" : device;
  }

  get(key, device = this.device) {
    return this.values[this.sectionOf(key, device)][key];
  }

  get surface() {
    return THEMES.find((theme) => theme.id === this.values.appearance.theme).surface;
  }

  set(changes, device = this.device) {
    const patch = {};
    for (const [key, value] of Object.entries(changes)) (patch[this.sectionOf(key, device)] ??= {})[key] = value;
    const next = { ...this.values };
    for (const [section, values] of Object.entries(patch)) next[section] = { ...next[section], ...values };
    this.replace(normalizePrefs(next));
    delete patch.local;
    if (Object.keys(patch).length) this.save?.(patch);
  }

  /** Take the host's copy. What this browser alone knows stays. */
  adopt(shared) {
    this.replace(normalizePrefs({ ...shared, local: this.values.local }));
  }

  /** Everything the host should hold, for seeding it the first time. */
  shared() {
    const { local, ...rest } = this.values;
    return rest;
  }

  replace(next) {
    const changed = SECTIONS.flatMap((section) => Object.keys(next[section])
      .filter((key) => next[section][key] !== this.values[section][key]));
    this.values = next;
    writeJson(KEY, next);
    if (!changed.length) return;
    this.apply();
    for (const listener of this.listeners) listener(changed);
  }

  apply() {
    const root = document.documentElement;
    root.dataset.device = this.device;
    root.dataset.theme = this.get("theme");
    root.dataset.font = this.get("font");
    root.dataset.backdrop = this.get("backdrop") ? "on" : "off";
    root.dataset.prompts = this.get("prompts") ? "on" : "off";
    root.dataset.bold = this.get("bold") ? "on" : "off";
    root.dataset.roomBand = this.get("roomBand") ? "on" : "off";
    const room = this.get("roomColor");
    for (const [name, value] of [["--room-band", room], ["--room-ink", room && inkOn(room)]]) {
      if (value) root.style.setProperty(name, value);
      else root.style.removeProperty(name);
    }
    root.style.setProperty("--story-size", `${this.get("size") / 16}rem`);
    root.dataset.buttons = this.get("buttonSize", "mobile");
    root.style.setProperty("--button-solid", `${100 - this.get("buttonFade", "mobile")}%`);
    document.querySelector('meta[name="theme-color"]')?.setAttribute("content", this.surface);
  }
}
