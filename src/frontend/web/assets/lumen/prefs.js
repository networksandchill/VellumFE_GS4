/**
 * Appearance. Some settings are the same everywhere; others (text size) are
 * kept separately for desktops and phones, and either can be set from here.
 * The host holds the real copy; this browser keeps one to paint with at once.
 */

import { normalizeKeyCommands, normalizeKeys } from "./keys.js";
import { SHORT_VITALS, inkOn, readableColor } from "./streams.js";

const KEY = "lumen-prefs-v2";
const FIRST_KEY = "lumen-prefs";

export const THEMES = Object.freeze([
  { id: "sapphire", name: "Sapphire", surface: "#0a131a" },
  { id: "ember", name: "Ember", surface: "#171010" },
  { id: "verdant", name: "Verdant", surface: "#0a1512" },
  { id: "parchment", name: "Parchment", surface: "#f3ead6" },
  { id: "terminal", name: "Terminal", surface: "#262427" },
]);
/** One of the themes above with the player's own colours over it. */
export const CUSTOM = Object.freeze({ id: "custom", name: "Custom" });

/** What the Custom theme can recolour, and the CSS variable behind each. */
export const COLORS = Object.freeze([
  { key: "colorWindow", name: "Windows", css: "--surface" },
  { key: "colorText", name: "Text", css: "--ink" },
  { key: "colorTitle", name: "Titles", css: "--gold-bright" },
  { key: "colorFrame", name: "Frames", css: "--gold" },
  { key: "colorAccent", name: "Accents", css: "--accent" },
  { key: "colorLink", name: "Links", css: "--link" },
  { key: "colorCreature", name: "Creatures", css: "--monster" },
  { key: "colorHealth", name: "Health", css: "--health" },
  { key: "colorMana", name: "Mana", css: "--mana" },
  { key: "colorStamina", name: "Stamina", css: "--stamina" },
  { key: "colorSpirit", name: "Spirit", css: "--spirit" },
]);
const NO_COLORS = Object.fromEntries(COLORS.map(({ key }) => [key, ""]));
const HEX = /^#[0-9a-f]{6}$/i;

/** Colours the story window restates when it has a background of its own. */
const STORY_INKS = [["--ink", 7], ["--ink-dim", 5], ["--ink-faint", 3.5], ["--link", 5], ["--monster", 5], ["--gold-bright", 5]];

export const FONTS = Object.freeze([
  { id: "sans", name: "Alegreya Sans" },
  { id: "serif", name: "Alegreya" },
  { id: "system", name: "System" },
  { id: "mono", name: "Monospace" },
  { id: "proto", name: "0xProto Nerd Font" },
]);
const knownFont = (font) => FONTS.some(({ id }) => id === font);

/** Text sizes on offer, in pixels. */
export const SIZES = Object.freeze({ min: 10, max: 28 });

/** The game's effect lists, in the order they are shown unless changed. */
export const EFFECT_KINDS = Object.freeze([
  { id: "ActiveSpells", name: "Spells" },
  { id: "Buffs", name: "Buffs" },
  { id: "Debuffs", name: "Debuffs" },
  { id: "Cooldowns", name: "Cooldowns" },
]);

export const BUTTON_SIZES = Object.freeze([
  { id: "small", name: "Small" },
  { id: "medium", name: "Medium" },
  { id: "large", name: "Large" },
]);

/** How the injuries window marks a doll picture. The character cards are too small for the drawn ones. */
export const WOUND_MARKERS = Object.freeze([
  { id: "classic", name: "Classic circles" },
  { id: "visceral", name: "Visceral" },
]);

/** A theme and what recolours it. Desktops and phones each have their own. */
const LOOK = Object.freeze({ theme: "sapphire", customBase: "sapphire", ...NO_COLORS, storyColor: "", storyOpacity: 100 });

export const DEFAULTS = Object.freeze({
  appearance: Object.freeze({ font: "sans", terminalFont: "proto", prompts: false, bold: false, roomBand: true, roomColor: "", effectsOrder: Object.freeze(EFFECT_KINDS.map(({ id }) => id)), vitalsOrder: Object.freeze(Object.keys(SHORT_VITALS)), numpad: true, mapMode: "drawn", hideMinorScars: false, woundMarkers: "classic", expOfCap: false, keys: Object.freeze({}), keyCommands: Object.freeze([]) }),
  /** `windows` holds the ones set apart: { id: { font, size, plain } }; plain has no border or title. */
  desktop: Object.freeze({ ...LOOK, size: 17, backdrop: true, windows: Object.freeze({}) }),
  mobile: Object.freeze({ ...LOOK, size: 18, backdrop: true, buttonSize: "medium", buttonFade: 15, windows: Object.freeze({}) }),
  /** This browser only. */
  local: Object.freeze({ macroGroup: "" }),
});
const SECTIONS = Object.keys(DEFAULTS);

const clamp = (value, min, max, fallback) => Math.min(max, Math.max(min, Math.round(value) || fallback));

/** Keep what is usable: a missing font or size goes with the general one. */
function normalizeWindows(raw) {
  const windows = {};
  for (const [id, own] of Object.entries(raw || {})) {
    const kept = {};
    if (knownFont(own?.font)) kept.font = own.font;
    if (Number.isFinite(own?.size)) kept.size = clamp(own.size, SIZES.min, SIZES.max, SIZES.min);
    if (own?.plain === true) kept.plain = true;
    if (Object.keys(kept).length) windows[id] = kept;
  }
  return windows;
}

export function normalizePrefs(raw) {
  const prefs = {};
  for (const section of SECTIONS) {
    prefs[section] = { ...DEFAULTS[section] };
    for (const [key, fallback] of Object.entries(DEFAULTS[section])) {
      // One look used to serve every device; go on from that.
      const saved = raw?.[section]?.[key] ?? (key in LOOK ? raw?.appearance?.[key] : undefined);
      if (typeof saved === typeof fallback) prefs[section][key] = saved;
    }
  }
  const { appearance, desktop, mobile } = prefs;
  const known = (theme) => THEMES.some(({ id }) => id === theme);
  for (const look of [desktop, mobile]) {
    if (!known(look.theme) && look.theme !== CUSTOM.id) look.theme = LOOK.theme;
    if (!known(look.customBase)) look.customBase = LOOK.customBase;
    look.storyOpacity = Math.min(100, Math.max(0, Math.round(look.storyOpacity)));
    // Empty means: go with the theme.
    for (const key of ["storyColor", ...Object.keys(NO_COLORS)]) if (!HEX.test(look[key])) look[key] = "";
  }
  for (const key of ["font", "terminalFont"]) if (!knownFont(appearance[key])) appearance[key] = DEFAULTS.appearance[key];
  appearance.keys = normalizeKeys(appearance.keys);
  appearance.keyCommands = normalizeKeyCommands(appearance.keyCommands);
  // Each kind once, with any that are missing at the end.
  for (const key of ["effectsOrder", "vitalsOrder"]) {
    const kinds = DEFAULTS.appearance[key];
    const order = Array.isArray(appearance[key]) ? appearance[key] : [];
    appearance[key] = [...new Set([...order.filter((kind) => kinds.includes(kind)), ...kinds])];
  }
  for (const device of [desktop, mobile]) device.windows = normalizeWindows(device.windows);
  if (!BUTTON_SIZES.some(({ id }) => id === mobile.buttonSize)) mobile.buttonSize = DEFAULTS.mobile.buttonSize;
  if (!WOUND_MARKERS.some(({ id }) => id === appearance.woundMarkers)) appearance.woundMarkers = DEFAULTS.appearance.woundMarkers;
  if (!HEX.test(appearance.roomColor)) appearance.roomColor = "";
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
    return this.color("colorWindow") || THEMES.find((theme) => theme.id === this.baseTheme).surface;
  }

  get storySurface() {
    return this.get("storyColor") || this.surface;
  }

  /** The built-in theme in use, under any custom colours. */
  get baseTheme() {
    return this.baseThemeOf(this.device);
  }

  baseThemeOf(device) {
    const { theme, customBase } = this.values[device];
    return theme === CUSTOM.id ? customBase : theme;
  }

  /** The setting behind the font in use: the Terminal theme has its own. */
  get fontKey() {
    return this.baseTheme === "terminal" ? "terminalFont" : "font";
  }

  /** One window's own { font, size, plain }, any of which may be missing. */
  windowText(id) {
    return this.get("windows")[id] || {};
  }

  /** Change one window's own settings; null goes back to the general one. */
  setWindowText(id, change) {
    const windows = { ...this.get("windows"), [id]: { ...this.windowText(id), ...change } };
    const { device } = this;
    this.replace(normalizePrefs({ ...this.values, [device]: { ...this.values[device], windows } }));
    this.save?.({ [device]: { windows: { [id]: change } } });
  }

  /** The size a window's text has when it has none of its own. */
  usualSize(id) {
    if (id === "command") return this.baseTheme === "terminal" ? 15 : 17;
    if (id === "vitals") return 14;
    return id.startsWith("stream:") ? this.get("size") : this.baseTheme === "terminal" ? 14 : 15;
  }

  /** A custom colour, while the Custom theme is on. */
  color(key) {
    return this.get("theme") === CUSTOM.id ? this.get(key) : "";
  }

  /** How far game colours are lifted. The terminal shows them as they are. */
  contrast(link) {
    if (this.baseTheme === "terminal") return 3;
    return link ? 7.5 : 4.5;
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
      .filter((key) => JSON.stringify(next[section][key]) !== JSON.stringify(this.values[section][key])));
    this.values = next;
    writeJson(KEY, next);
    if (!changed.length) return;
    this.apply();
    for (const listener of this.listeners) listener(changed);
  }

  apply() {
    const root = document.documentElement;
    root.dataset.device = this.device;
    root.dataset.theme = this.baseTheme;
    this.applyColors(root);
    root.dataset.font = this.get(this.fontKey);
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

  applyColors(root) {
    const set = (name, value) => (value ? root.style.setProperty(name, value) : root.style.removeProperty(name));
    const styles = getComputedStyle(root);
    for (const { key, css } of COLORS) set(css, this.color(key));
    // Everything that is a shade of the window or the text follows it.
    const surface = this.color("colorWindow");
    for (const name of ["--ink-dim", "--ink-faint", "--panel", "--panel-solid", "--raised", "--rule"]) set(name, "");
    const theme = (name) => styles.getPropertyValue(name).trim();
    if (surface) {
      if (!this.color("colorText")) set("--ink", readableColor(theme("--ink"), surface, 7));
      set("--panel", `color-mix(in srgb, ${surface} 78%, transparent)`);
      set("--panel-solid", `color-mix(in srgb, ${surface} 94%, var(--ink))`);
      set("--raised", `color-mix(in srgb, ${surface} 86%, var(--ink))`);
    }
    if (surface || this.color("colorText")) {
      set("--ink-dim", `color-mix(in srgb, var(--ink) 72%, ${this.surface})`);
      set("--ink-faint", `color-mix(in srgb, var(--ink) 52%, ${this.surface})`);
      set("--rule", "color-mix(in srgb, var(--ink) 16%, transparent)");
    }
    const story = this.get("storyColor");
    set("--story-bg", story);
    set("--story-alpha", `${this.get("storyOpacity")}%`);
    root.dataset.storyColor = story ? "on" : "off";
    for (const [name, minimum] of STORY_INKS) {
      const own = theme(name);
      set(`--story${name.slice(1)}`, story && (HEX.test(own) ? readableColor(own, story, minimum) : `color-mix(in srgb, ${inkOn(story)} 65%, ${story})`));
    }
  }
}
