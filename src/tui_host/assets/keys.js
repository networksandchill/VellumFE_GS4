// On-screen key row: the escape sequences a real terminal sends for keys a
// phone or tablet keyboard lacks, plus sticky Ctrl/Alt for the next key.
// Pure functions (no DOM) so node can test them.

const CSI = "\x1b[";

// F1-F4 are SS3 sequences; F5+ are CSI n ~ (xterm numbering skips 16, 22).
const FKEY_CODES = { 5: 15, 6: 17, 7: 18, 8: 19, 9: 20, 10: 21, 11: 23, 12: 24 };

export function fkey(n) {
  if (n >= 1 && n <= 4) return "\x1bO" + "PQRS"[n - 1];
  const code = FKEY_CODES[n];
  return code ? `${CSI}${code}~` : "";
}

// Arrows honour DECCKM (application cursor keys), which TUIs often enable.
export function arrow(dir, appCursor) {
  const ch = { up: "A", down: "B", right: "C", left: "D" }[dir];
  if (!ch) return "";
  return (appCursor ? "\x1bO" : CSI) + ch;
}

export const NAV = {
  esc: "\x1b",
  tab: "\t",
  stab: `${CSI}Z`,
  home: `${CSI}H`,
  end: `${CSI}F`,
  pgup: `${CSI}5~`,
  pgdn: `${CSI}6~`,
  ins: `${CSI}2~`,
  del: `${CSI}3~`,
  enter: "\r",
};

// Apply sticky modifiers to typed input. Ctrl folds a single letter or one
// of @[\]^_ (and space, ?) to its control code; Alt prefixes ESC (meta).
// Multi-char input (paste, escape sequences) passes through untouched
// apart from Alt, which only applies to single keys too.
export function applyModifiers(data, mods) {
  if (!mods || (!mods.ctrl && !mods.alt) || data.length !== 1) return data;
  let out = data;
  if (mods.ctrl) {
    const c = data.charCodeAt(0);
    if (c >= 0x61 && c <= 0x7a) out = String.fromCharCode(c - 0x60); // a-z
    else if (c >= 0x40 && c <= 0x5f) out = String.fromCharCode(c - 0x40); // @A-Z[\]^_
    else if (c === 0x20) out = "\x00"; // Ctrl+Space
    else if (c === 0x3f) out = "\x7f"; // Ctrl+?
  }
  if (mods.alt) out = "\x1b" + out;
  return out;
}

// xterm-style modified sequences for nav keys pressed with sticky
// modifiers (e.g. Ctrl+Left = CSI 1;5D). Param: 1 + shift(1) + alt(2) + ctrl(4).
export function modifyNav(seq, mods) {
  if (!mods || (!mods.ctrl && !mods.alt)) return seq;
  const param = 1 + (mods.alt ? 2 : 0) + (mods.ctrl ? 4 : 0);
  let m = /^\x1b[\[O]([A-DHF])$/.exec(seq);
  if (m) return `${CSI}1;${param}${m[1]}`;
  m = /^\x1b\[(\d+)~$/.exec(seq);
  if (m) return `${CSI}${m[1]};${param}~`;
  if (seq.length === 1 || seq === "\x1b") return applyModifiers(seq, mods);
  return seq;
}
