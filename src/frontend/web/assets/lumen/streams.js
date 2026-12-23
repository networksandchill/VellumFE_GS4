/** Stream names, line classification and text colour. No DOM. */

const LABELS = Object.freeze({
  main: "Story", thoughts: "Thoughts", speech: "Speech", talk: "Talk", whisper: "Whispers",
  conversation: "Conversation", announcements: "Announcements", death: "Deaths", logons: "Arrivals",
  familiar: "Familiar", combat: "Combat", bounty: "Bounty", society: "Society", loot: "Loot",
  worldEvents: "World", ambients: "Ambients", charsheet: "Sheet", charprofile: "Profile",
  reserve: "Reserved", custom: "Custom", group: "Group", assess: "Assess", bank: "Bank",
});

/** Streams drawn by a panel of their own, or that only carry raw counts. */
const NOT_TABS = new Set([
  "room", "inv", "spells", "percwindow", "playerlist", "playercount", "targetlist", "targetcount",
]);

/** Listed first and in this order wherever streams are offered. */
const ORDER = ["main", "thoughts", "speech", "announcements", "death", "logons", "familiar", "loot"];

export function isTabStream(id) {
  return typeof id === "string" && id !== "" && !NOT_TABS.has(id.toLowerCase());
}

export function streamLabel(id, catalog = null) {
  if (LABELS[id]) return LABELS[id];
  const known = catalog?.get(id);
  if (known) return known;
  return id.replace(/([a-z])([A-Z])/g, "$1 $2").replace(/[_-]+/g, " ").replace(/^./, (c) => c.toUpperCase());
}

export function sortStreams(ids) {
  const rank = (id) => (ORDER.includes(id) ? ORDER.indexOf(id) : ORDER.length);
  return [...new Set(ids)].filter(isTabStream)
    .sort((a, b) => rank(a) - rank(b) || streamLabel(a).localeCompare(streamLabel(b)));
}

export function lineText(line) {
  return (line?.segments || []).map((segment) => segment.text || "").join("");
}

/** "s>" is sitting; the other states are capitals. */
const PROMPT = /^[A-Z!s]{0,8}>$/;

/** The command on an echoed line, or "". Each letter of a prompt can be a segment of its own. */
export function typedCommand(segments) {
  let prompt = "";
  for (const [at, { text }] of segments.entries()) {
    prompt += text;
    if (PROMPT.test(prompt.trim())) return segments.slice(at + 1).map((segment) => segment.text).join("").trim();
    if (prompt.length > 9) break;
  }
  return "";
}

/**
 * What a story line is, for styling:
 * "prompt" a bare prompt, "echo" a prompt with the typed command after it,
 * "room" a room title, "script" a command a Lich script sent, "blank", or
 * "text".
 */
export function classifyLine(line) {
  const text = lineText(line);
  if (!text.trim()) return "blank";
  if (PROMPT.test(text.trimEnd())) return "prompt";
  const segments = line.segments || [];
  if (segments.some((segment) => segment.mono)) return /^\[[^\]]+\]>/.test(text) ? "script" : "text";
  if (typedCommand(segments)) return "echo";
  return isRoomTitle(text, segments) ? "room" : "text";
}

/**
 * Plenty of brackets are not rooms: "[SMR result: 120 (Open d100: 71)]". Room
 * ids settle it; without them, a title is coloured by the game's roomName
 * style and reads like a name.
 */
function isRoomTitle(text, segments) {
  const title = parseRoomTitle(text);
  if (!title || title.name.length < 3) return false;
  if (title.uid || title.lich) return true;
  return Boolean(segments[0]?.fg) && !/[:!?.\]]/.test(title.name);
}

/** Split "[Town, Square - 228] (u1234)" into its parts. */
export function parseRoomTitle(text) {
  const match = /^\[(.+?)(?:\s+-\s+(\d+))?\](?:\s+\((u?\d+)\))?\s*$/.exec(text.trim());
  return match ? { name: match[1], lich: match[2] || null, uid: match[3] || null } : null;
}

/**
 * Column-aligned output (experience, info, skills) needs a fixed-width font.
 * Sentences spaced apart are prose, and so are combat rolls. Lich marks both
 * its tables and its chatter as `mono`, so there a narrower gap is enough.
 */
export function looksTabular(text, mono = false) {
  if (/\bvs\b.*=/.test(text)) return false;
  if (mono) return /[^\s.!?:"'] {2,}\S/.test(text) || /^\s*[|+][-|+ =]|[\u2500-\u257f]/.test(text);
  return /[^\s.!?"'] {3,}\S/.test(text) || /^ {4,}\S.*:\s/.test(text);
}

/**
 * The game brackets a table in fixed-width output, and a short row such as
 * "  Remaining Health Points:   345" only reads as one beside the others. So
 * once such a stretch has a row that is plainly tabular, all of it is, so one
 * command's output never mixes two fonts. `add` returns the items (one per line) to set as table rows.
 */
export class TableBlock {
  waiting = [];
  table = false;

  add(line, item) {
    const text = lineText(line);
    if (!text.trim()) return [];
    if (!line.segments.some((segment) => segment.mono)) {
      this.waiting = [];
      this.table = false;
      return looksTabular(text) ? [item] : [];
    }
    const tabular = looksTabular(text, true);
    this.table ||= tabular;
    if (tabular || text.length <= 100) this.waiting.push(item);
    return this.table ? this.waiting.splice(0) : [];
  }
}

function luminance([r, g, b]) {
  const [lr, lg, lb] = [r, g, b].map((value) => {
    const c = value / 255;
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
}

/** Black or white, whichever reads better on `ground`. */
export function inkOn(ground) {
  const color = parseHex(ground);
  return !color || contrast(color, [255, 255, 255]) >= contrast(color, [16, 16, 16]) ? "#ffffff" : "#101010";
}

function contrast(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

function parseHex(hex) {
  const match = /^#([0-9a-f]{6})$/i.exec(hex || "");
  if (!match) return null;
  const n = parseInt(match[1], 16);
  return [n >> 16, (n >> 8) & 255, n & 255];
}

/**
 * Game and highlight colours were picked for a black terminal. Shift one
 * toward white (or black, on a light surface) just enough to be readable,
 * keeping its hue. Unknown formats pass through.
 */
export function readableColor(hex, surface, minimum = 4.5) {
  const color = parseHex(hex);
  const ground = parseHex(surface);
  if (!color || !ground || contrast(color, ground) >= minimum) return hex;
  const target = luminance(ground) < 0.4 ? 255 : 0;
  for (let step = 1; step <= 20; step += 1) {
    const mixed = color.map((value) => Math.round(value + (target - value) * (step / 20)));
    if (contrast(mixed, ground) >= minimum) {
      return `#${mixed.map((value) => value.toString(16).padStart(2, "0")).join("")}`;
    }
  }
  return target ? "#ffffff" : "#000000";
}

/** Indicators worth showing, with label and tone, worst first. */
export const CONDITIONS = [
  ["dead", "Dead", "bad"], ["stunned", "Stunned", "bad"], ["bleeding", "Bleeding", "bad"], ["poisoned", "Poisoned", "bad"],
  ["diseased", "Diseased", "bad"], ["webbed", "Webbed", "warn"], ["prone", "Prone", "warn"], ["kneeling", "Kneeling", "warn"],
  ["sitting", "Sitting", "warn"], ["hidden", "Hidden", "good"], ["invisible", "Invisible", "good"], ["joined", "Grouped", "good"],
];

export const SHORT_VITALS = { health: "HP", mana: "MP", stamina: "ST", spirit: "SP" };
