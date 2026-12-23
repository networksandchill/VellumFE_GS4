import { GLYPH_GROUPS } from "./glyphs.js";

/** Stroke icons on a 24-unit grid; colour and weight come from CSS. */
export const ICONS = Object.freeze({
  menu: '<path d="M4 7h16M4 12h16M4 17h10"/>',
  chevron: '<path d="m7 10 5 5 5-5"/>',
  back: '<path d="m14 6-6 6 6 6"/>',
  next: '<path d="m10 6 6 6-6 6"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  minus: '<path d="M5 12h14"/>',
  close: '<path d="m6.5 6.5 11 11m0-11-11 11"/>',
  search: '<circle cx="11" cy="11" r="6"/><path d="m15.5 15.5 4.5 4.5"/>',
  send: '<path d="M5 12h13m-5.5-6 6 6-6 6"/>',
  gear: '<circle cx="12" cy="12" r="3"/><path stroke-linejoin="round" d="M10.2 5.3L10.4 2.5L13.6 2.5L13.8 5.3L15.4 6.0L17.5 4.2L19.8 6.5L18.0 8.6L18.7 10.2L21.5 10.4L21.5 13.6L18.7 13.8L18.0 15.4L19.8 17.5L17.5 19.8L15.4 18.0L13.8 18.7L13.6 21.5L10.4 21.5L10.2 18.7L8.6 18.0L6.5 19.8L4.2 17.5L6.0 15.4L5.3 13.8L2.5 13.6L2.5 10.4L5.3 10.2L6.0 8.6L4.2 6.5L6.5 4.2L8.6 6.0Z"/>',
  palette: '<path d="M12 4a8 8 0 1 0 0 16c1.6 0 1.8-1.1 1.2-2-.8-1.3 .1-2.5 1.5-2.5H17a3 3 0 0 0 3-3C20 7.4 16.4 4 12 4Z"/><circle cx="8.5" cy="11" r=".8"/><circle cx="12" cy="8" r=".8"/><circle cx="15.5" cy="10.5" r=".8"/>',
  map: '<path d="m9 5-5 2v12l5-2 6 2 5-2V5l-5 2-6-2Zm0 0v12m6-10v12"/>',
  target: '<circle cx="12" cy="12" r="7"/><circle cx="12" cy="12" r="2.5"/><path d="M12 2v4m0 12v4M2 12h4m12 0h4"/>',
  expand: '<path d="M14 5h5v5M10 19H5v-5M19 5l-6 6m-8 8 6-6"/>',
  person: '<circle cx="12" cy="7.5" r="3.5"/><path d="M5 20c.6-4.3 3.3-6.5 7-6.5s6.4 2.2 7 6.5"/>',
  people: '<circle cx="9" cy="8" r="3"/><path d="M3.5 19c.4-3.6 2.5-5.5 5.5-5.5s5.1 1.9 5.5 5.5M15 5.5a3 3 0 0 1 0 5.5m2 3c2 .7 3.2 2.3 3.5 5"/>',
  speech: '<path d="M5 5h14v10H11l-4 4v-4H5Z"/>',
  thought: '<path d="M8 15a4 4 0 0 1-.8-7.9A5 5 0 0 1 17 8a3.6 3.6 0 0 1-.6 7Z"/><circle cx="8" cy="18" r="1"/><circle cx="5.5" cy="20.5" r=".5"/>',
  skull: '<path d="M7 16v-2.2A6.5 6.5 0 1 1 17 13.8V16h-2v3H9v-3Z"/><circle cx="9.5" cy="11" r="1.2"/><circle cx="14.5" cy="11" r="1.2"/>',
  scroll: '<path d="M7 5h10a2 2 0 0 1 2 2v1h-4M7 5a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h8a2 2 0 0 0 2-2V8M9 10h4m-4 3.5h4"/>',
  bag: '<path d="M8 8V6.5a4 4 0 0 1 8 0V8m-10.5 0h13l1 11.5h-15Z"/>',
  book: '<path d="M12 7c-2-1.5-4.5-2-8-2v13c3.5 0 6 .5 8 2 2-1.5 4.5-2 8-2V5c-3.5 0-6 .5-8 2Zm0 0v13"/>',
  heart: '<path d="M12 19.5C6 15.5 4 12.5 4 9.5A4 4 0 0 1 12 8a4 4 0 0 1 8 1.5c0 3-2 6-8 10Z"/>',
  spark: '<path d="M12 3c.8 5 3 7.7 8 9-5 1.3-7.2 4-8 9-.8-5-3-7.7-8-9 5-1.3 7.2-4 8-9Z"/>',
  sword: '<path d="M19.5 4.5 9 15m-3-3 6 6m-4.5-1.5L4 20M19.5 4.5 19 9l-7.5 7.5-4-4L15 5Z"/>',
  shield: '<path d="M12 3.5 5 6v5.5c0 4.5 2.8 7.3 7 9 4.2-1.7 7-4.5 7-9V6Z"/>',
  hand: '<path d="M8 12V6.5a1.4 1.4 0 0 1 2.8 0V11m0-5.5a1.4 1.4 0 0 1 2.8 0V11m0-4a1.4 1.4 0 0 1 2.8 0v6.5c0 4-2 6.5-5.4 6.5-2.6 0-4-1.2-5.2-3.5L4.3 13c-.6-1.4 1-2.2 1.9-1.2L8 14"/>',
  eye: '<path d="M3 12c2.5-4 5.5-6 9-6s6.5 2 9 6c-2.5 4-5.5 6-9 6s-6.5-2-9-6Z"/><circle cx="12" cy="12" r="2.5"/>',
  boot: '<path d="M8 4h6v8c3 .5 5.5 2 5.5 5v2H8Zm0 15v-3"/>',
  door: '<path d="M7 20V4h10v16M4 20h16m-6-8v.5"/>',
  hood: '<path d="M12 3.5c-5 2.5-7 6.5-7 16.5h14c0-10-2-14-7-16.5Zm0 6c-2 1-3 2.7-3 5.5h6c0-2.8-1-4.5-3-5.5Z"/>',
  flask: '<path d="M10 4h4m-3 0v5l-5 9.5c-.5 1 .2 1.5 1 1.5h10c.8 0 1.5-.5 1-1.5L13 9V4M8 15h8"/>',
  bolt: '<path d="M13 3 6 13.5h5L10.5 21 18 10h-5Z"/>',
  layers: '<path d="m12 4 8.5 4.5L12 13 3.5 8.5Zm-8 8.5 8 4.3 8-4.3M4 16l8 4.3L20 16"/>',
  window: '<path d="M4 5h16v14H4Zm0 4h16"/>',
  refresh: '<path d="M19 12a7 7 0 1 1-2-5l2 2m0-5v5h-5"/>',
  logout: '<path d="M14 5H6v14h8m-4-7h10m-3.5-3.5L20 12l-3.5 3.5"/>',
  type: '<path d="M4 18 9 6l5 12M5.7 14h6.6M16 18v-7m0 3.5c0-2 4-2.5 4 0V18c-3.5.5-4-.5-4-2"/>',
  coins: '<ellipse cx="12" cy="7" rx="6.5" ry="3"/><path d="M5.5 7v5c0 1.7 2.9 3 6.5 3s6.5-1.3 6.5-3V7m-13 5v5c0 1.7 2.9 3 6.5 3s6.5-1.3 6.5-3v-5"/>',
  gauge: '<path d="M4.5 17a8.5 8.5 0 1 1 15 0M12 13l4-4"/><circle cx="12" cy="13" r="1.2"/>',
  star: '<path d="m12 4 2.4 5.1 5.6.7-4.1 3.9 1 5.5L12 16.5l-4.9 2.7 1-5.5L4 9.8l5.6-.7Z"/>',
  hourglass: '<path d="M7 4h10M7 20h10M8 4c0 5 8 6 8 10.5V20M16 4c0 5-8 6-8 10.5V20"/>',
  bandage: '<path d="m5.5 13 7.5-7.5a3.9 3.9 0 0 1 5.5 5.5L11 18.5A3.9 3.9 0 0 1 5.5 13Zm3.2-3.2 5.5 5.5"/>',
  phone: '<path d="M8 3.5h8a1 1 0 0 1 1 1v15a1 1 0 0 1-1 1H8a1 1 0 0 1-1-1v-15a1 1 0 0 1 1-1Zm3 14.5h2"/>',
  keyboard: '<path d="M3.5 6.5h17v11h-17Zm3.5 4h.01m3.3 0h.01m3.3 0h.01m3.3 0h.01M8 14.2h8"/>',
  arrow: '<path d="M12 19V5m-6 6 6-6 6 6"/>',
});

/** A picture's markup: a line icon by name, or "g:" and a glyph's name. */
export function iconMarkup(name) {
  if (Object.hasOwn(ICONS, name || "")) return ICONS[name];
  const outline = name?.startsWith("g:") ? GLYPHS.get(name.slice(2)) : null;
  return outline ? `<path fill="currentColor" stroke="none" d="${outline}"/>` : null;
}

const GLYPHS = new Map(Object.values(GLYPH_GROUPS).flatMap((group) => Object.entries(group)));

/** Every picture an action can have, by group: [{ name, icons: [{ id, name }] }]. */
export function iconChoices() {
  const readable = (name) => name.replace(/_/g, " ");
  return [
    ...Object.entries(GLYPH_GROUPS).map(([name, group]) => ({ name, icons: Object.keys(group).map((id) => ({ id: `g:${id}`, name: readable(id) })) })),
    { name: "Line drawings", icons: Object.keys(ICONS).filter((id) => !CONTROLS.has(id)).map((id) => ({ id, name: readable(id) })) },
  ];
}
/** Parts of the page's own buttons, not pictures. */
const CONTROLS = new Set(["menu", "chevron", "back", "next", "check", "close", "expand", "window", "type"]);

const ACTION_ICONS = [
  [/\b(incant|cast|prep|channel|evoke|spell)\b/i, "spark"],
  [/\b(attack|kill|slay|ambush|hunt|bigshot|cman|weapon|feat|fire|hurl)\b/i, "sword"],
  [/\b(stance|guard|shield|defen)/i, "shield"],
  [/\b(hide|sneak|stealth|unhide)\b/i, "hood"],
  [/\b(loot|sell|silver|deposit|bank|coin)/i, "coins"],
  [/\b(search|skin|get|put|stow|grab|take|gather)\b/i, "hand"],
  [/\b(health|heal|herb|tend|wound|cure)/i, "heart"],
  [/\b(drink|potion|quaff|eat)\b/i, "flask"],
  [/\b(look|glance|observe|assess)\b/i, "eye"],
  [/\b(go2|travel|walk|go|climb|north|south|east|west)\b/i, "boot"],
  [/\b(exp|experience|info|skills?|goals?|level)/i, "star"],
  [/\b(stand|sit|kneel|lie)\b/i, "person"],
  [/\b(inv|inventory|pack|bag)/i, "bag"],
  [/\b(say|tell|think|whisper|chat)\b/i, "speech"],
  [/\b(group|join|disband|who)\b/i, "people"],
  [/^;/, "bolt"],
];

/** An action's own picture, or the one its name suggests. */
export function buttonIcon(button) {
  return iconMarkup(button.icon) ? button.icon : actionIcon(button.label, button.command);
}

/** A picture for a command button, guessed from its label, then command. */
export function actionIcon(label, command = "") {
  for (const source of [label, command]) {
    const hit = ACTION_ICONS.find(([pattern]) => pattern.test(source || ""));
    if (hit) return hit[1];
  }
  return "spark";
}
