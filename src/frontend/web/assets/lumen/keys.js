/** Keybinds: what can have one, which are off limits, and what is bound. No DOM. */
import { eventHotkey, normalizeHotkey } from "../despana/macros.js";

/** Lumen's own commands, with the key each has until the player picks another. */
export const KEY_COMMANDS = Object.freeze([
  { id: "left", name: "Show or hide the left side", key: "alt+[" },
  { id: "right", name: "Show or hide the right side", key: "alt+]" },
  { id: "top", name: "Show or hide the top row", key: "alt+\\" },
  { id: "map", name: "Open the map full size", key: "" },
  { id: "search", name: "Search everything", key: "" },
  { id: "settings", name: "Open settings", key: "" },
  { id: "command", name: "Go to the command line", key: "" },
]);
const MAX_COMMANDS = 100;

const valid = (key) => {
  try {
    return normalizeHotkey(key);
  } catch {
    return "";
  }
};

/** Saved choices by command id; "" means no key. Defaults are left out. */
export function normalizeKeys(raw) {
  const keys = {};
  for (const { id } of KEY_COMMANDS) {
    const saved = raw?.[id];
    if (saved === "" || (typeof saved === "string" && valid(saved))) keys[id] = valid(saved);
  }
  return keys;
}

/** Keys that send a game command: [{ key, command }], one per key. */
export function normalizeKeyCommands(raw) {
  const seen = new Set();
  return (Array.isArray(raw) ? raw : []).flatMap((entry) => {
    const [key, command] = [valid(entry?.key), typeof entry?.command === "string" ? entry.command.trim() : ""];
    if (!key || !command || seen.has(key)) return [];
    seen.add(key);
    return [{ key, command }];
  }).slice(0, MAX_COMMANDS);
}

export const keyOf = (id, keys) => keys[id] ?? KEY_COMMANDS.find((entry) => entry.id === id).key;

/** What a key does here: { id } for Lumen, { command } for the game, or null. */
export function boundTo(key, { keys, keyCommands }) {
  if (!key) return null;
  const own = KEY_COMMANDS.find(({ id }) => keyOf(id, keys) === key);
  if (own) return { id: own.id, name: own.name };
  const sent = keyCommands.find((entry) => entry.key === key);
  return sent ? { command: sent.command, name: sent.command } : null;
}

export const eventKey = eventHotkey;

const TEXT_KEYS = /^(up|down|left|right|home|end|page_up|page_down|insert|delete)$/;

/**
 * Why a key can't be taken, or "". Settings are shared between computers, so
 * what macOS or a Linux desktop keeps for itself is refused on both.
 */
export function whyNot(combo) {
  let key;
  try {
    key = normalizeHotkey(combo);
  } catch (error) {
    return error.message;
  }
  const parts = key.split("+");
  const last = parts.pop();
  const has = (mod) => parts.includes(mod);
  if (has("meta")) return "macOS and Linux keep the ⌘ / Super key for themselves.";
  if (/^f\d+$/.test(last) && has("ctrl")) return "macOS and Linux use Ctrl with the function keys.";
  if (/^f\d+$/.test(last) && has("alt")) return "Linux uses Alt with the function keys.";
  if (has("ctrl") && has("alt") && /^([adlst]|delete|up|down|left|right)$/.test(last)) return "Linux desktops use that one.";
  if (/^ctrl\+shift\+[eu]$/.test(key)) return "Linux uses that one to type symbols.";
  if (/^ctrl\+(shift\+)?q$/.test(key)) return "Linux uses that one to quit the browser.";
  if (TEXT_KEYS.test(last)) return "macOS uses that one to switch desktops or move through text.";
  if (/^alt\+(shift\+)?[einu`]$/.test(key)) return "macOS uses that one to type accents.";
  if (key === "ctrl+k") return "That one opens the search.";
  if (/^ctrl\+[beo]$/.test(key)) return "macOS uses that one to edit text.";
  if (/^(f3|f7|shift\+f3|shift\+f7|ctrl\+shift\+[abmopr])$/.test(key)) return "The browser uses that one.";
  return "";
}

const NAMES = { up: "↑", down: "↓", left: "←", right: "→", page_up: "Page Up", page_down: "Page Down" };
const NUM_NAMES = { plus: "+", minus: "−", multiply: "×", divide: "÷", decimal: "." };

/** "alt+[" the way this computer writes it: ⌥[ or Alt+[. */
export function showKey(key, mac = /Mac|iP/.test(globalThis.navigator?.platform || "")) {
  if (!key) return "";
  const parts = String(key).split("+");
  const last = parts.pop();
  const num = /^num_(.+)$/.exec(last)?.[1];
  const name = num ? `Num ${NUM_NAMES[num] || num}` : NAMES[last] || last[0].toUpperCase() + last.slice(1);
  const mods = mac ? { ctrl: "⌃", alt: "⌥", shift: "⇧", meta: "⌘" } : { ctrl: "Ctrl+", alt: "Alt+", shift: "Shift+", meta: "Super+" };
  return parts.map((mod) => mods[mod] || `${mod}+`).join("") + name;
}
