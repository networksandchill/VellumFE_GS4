/** Which picture stands in for a character. No DOM. */

/** Styles named for a class, then the nearest look for the rest. */
const BY_CLASS = {
  cleric: "clerics_gold_and_marble", empath: "empaths_rosewood", ranger: "rangers_oak",
  rogue: "rogues_black_leather", sorcerer: "sorcerers_obsidian", warrior: "warriors_steel",
  bard: "mahogany_and_gold", monk: "bamboo", paladin: "gilded_white", wizard: "moonstone",
};
const PEOPLES = ["dwarven_granite", "elven_silver", "giantkin_timber", "krolvin_ship_wood"];
const BLANK = "stealth";

export const DEFAULT_DOLL = Object.freeze({ style: "auto", figure: "male" });

/** "stealth_male_rangers_oak.png" is the male figure in the style "rangers_oak". */
export function parseFile(file) {
  const stem = file.replace(/\.\w+$/, "");
  const [, set, figure, style] = /^([a-z]+)_(male|female)(?:_(.+))?$/.exec(stem) || [];
  return figure ? { style: style || set, figure } : { style: stem, figure: null };
}

/** Where a picture is. A changed one has a new address, so browsers keep them. */
export const dollPath = ({ file, version }) => `dolls/${encodeURIComponent(file)}${version ? `?v=${version}` : ""}`;

export function groupStyles(dolls) {
  const styles = new Map();
  for (const doll of dolls) {
    const { style, figure } = parseFile(doll.file);
    const entry = styles.get(style) || { id: style, name: styleName(style), files: {} };
    entry.files[figure || "any"] = doll;
    styles.set(style, entry);
  }
  return styles;
}

function styleName(id) {
  const words = id.replace(/^(cleric|empath|ranger|rogue|sorcerer|warrior)s_/, "$1's ").replace(/_/g, " ");
  return id === BLANK ? "Plain" : words[0].toUpperCase() + words.slice(1);
}

/** Class styles, then peoples, then the rest by name. */
export function sortStyles(styles) {
  const order = [...Object.values(BY_CLASS), ...PEOPLES];
  const rank = ({ id }) => (order.includes(id) ? order.indexOf(id) : order.length);
  return [...styles.values()].sort((a, b) => rank(a) - rank(b) || a.name.localeCompare(b.name));
}

/** The picture for a saved choice, or null for the drawn figure. */
export function chooseDoll(choice, profession, styles) {
  const { style, figure } = { ...DEFAULT_DOLL, ...choice };
  const pick = (entry) => (entry ? entry.files[figure] || entry.files.any || Object.values(entry.files)[0] : null);
  if (style !== "auto") return pick(styles.get(style));
  return pick(styles.get(BY_CLASS[(profession || "").toLowerCase()])) || pick(styles.get(BLANK));
}
