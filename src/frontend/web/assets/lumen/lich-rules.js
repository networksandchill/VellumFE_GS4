/** The decisions behind Lich script windows, apart from any page. */

/** The component's own key: Lich ids end in `…/button:save`. */
export const keyOf = (cid) => /:([^/:]+)$/.exec(cid || "")?.[1] || "";

/** Notes about Save and Cancel say what the frame's buttons already show. */
export const isSaveNote = (text) => /(cancel or closing|closing the window) .*discards|changes are saved when (this window closes|you click close)/i.test(text);

/** go2 keeps every change as it is made, however the window is closed. */
export const savesOnClose = (text) => /changes are saved when this window closes/i.test(text);

/**
 * The order a placed grid's cells read in when there is no room for its
 * columns. When each setting says its own name (a ticked box, or a label in the
 * cell before it) that is column by column, as they were grouped; a real
 * table goes row by row, its buttons after the boxes they act on. `kind` is
 * "label", "named", "bare" or "button".
 */
export function stackOrder(cells) {
  const at = new Map(cells.map((cell) => [`${cell.row}/${cell.column}`, cell]));
  const label = ({ row, column }) => at.get(`${row}/${column - 1}`)?.kind === "label";
  const table = cells.some((cell) => cell.kind === "bare" && !label(cell));
  return cells.map((cell) => {
    if (table) return cell.row * 100 + (cell.kind === "button" ? 50 : 0) + cell.column;
    const column = cell.kind === "bare" ? cell.column - 1 : cell.column;
    return column * 10000 + cell.row * 100 + cell.column;
  });
}

/** Does this setting answer the search? Every word must be somewhere in it. */
export function matches(query, text) {
  const hay = text.toLowerCase();
  return query.toLowerCase().split(/\s+/).filter(Boolean).every((word) => hay.includes(word));
}

/** The next tab that can be opened, `by` of 1 or -1; round the ends if `wrap`. */
export function nextTab(open, at, by, wrap) {
  for (let step = 1; step < open.length; step += 1) {
    const raw = at + by * step;
    if (!wrap && (raw < 0 || raw >= open.length)) return -1;
    const index = ((raw % open.length) + open.length) % open.length;
    if (open[index]) return index;
  }
  return -1;
}

/** Which way a lifted swipe goes: -1 back, 1 on, 0 stays. */
export function swipeTurn({ dx, speed, width, before, after }) {
  const fast = Math.abs(speed) >= 0.45;
  const back = fast ? speed > 0 && dx > 0 : dx > width * 0.3;
  const on = fast ? speed < 0 && dx < 0 : dx < -width * 0.3;
  if (back && before) return -1;
  return on && after ? 1 : 0;
}

/** A window's name without its version, so a script update keeps its place. */
export const windowKey = (title) => title.replace(/\s*v?\d+(\.\d+)+\S*\s*$/i, "").trim().toLowerCase();

/** Keep a window on the screen, and no bigger than it. */
export function fitBox({ x, y, w, h }, { width, height }, min = { w: 220, h: 130 }) {
  const size = { w: Math.max(min.w, Math.min(w, width - 16)), h: Math.max(min.h, Math.min(h, height - 16)) };
  return { x: Math.max(0, Math.min(x, width - Math.min(size.w, 120))), y: Math.max(0, Math.min(y, height - 48)), ...size };
}
