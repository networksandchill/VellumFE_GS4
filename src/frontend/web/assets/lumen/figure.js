/** The body figure that shows injuries, in the drawer and on character cards. */
import { h } from "./dom.js";

/** Body parts as shapes, facing the reader: the character's right is on our left. */
const BODY = {
  head: '<path d="M60 8c8 0 13 6 13 14 0 9-6 17-13 17S47 31 47 22C47 14 52 8 60 8Z"/>',
  neck: '<path d="M54 38h12v8H54Z"/>',
  chest: '<path d="M42 47q18-5 36 0l3 12-3 24H42l-3-24Z"/>',
  abdomen: '<path d="M42 85h36l1 22q-19 8-38 0Z"/>',
  rightArm: '<path d="M40 48q-10 2-12 14l-6 38 9 2 9-34Z"/>',
  leftArm: '<path d="M80 48q10 2 12 14l6 38-9 2-9-34Z"/>',
  rightHand: '<path d="m21 102 9 2q2 9-3 15-6 2-9-4Z"/>',
  leftHand: '<path d="m99 102-9 2q-2 9 3 15 6 2 9-4Z"/>',
  rightLeg: '<path d="M41 109q9 4 18 4l-2 42-3 40H44l-1-42Z"/>',
  leftLeg: '<path d="M79 109q-9 4-18 4l2 42 3 40h10l1-42Z"/>',
  rightEye: '<circle cx="54.5" cy="22" r="2.6"/>',
  leftEye: '<circle cx="65.5" cy="22" r="2.6"/>',
};

const partName = (part) => (part === "nsys" ? "nerves" : part.replace(/([A-Z])/g, " $1").toLowerCase());

/** Holds the drawn body, or a doll picture once `paintFigure` is given one. */
export function bodyFigure() {
  return h("div.figure");
}

/** Injuries with the faintest scars (level 4) left out. */
export const withoutMinorScars = (injuries) => Object.fromEntries(Object.entries(injuries).filter(([, level]) => level !== 4));

/** The game clears every injury and sends the list again a moment later; an empty list has to last this long to be believed. */
export const SETTLE_MS = 400;

/**
 * Levels 1-3 are wounds, 4-6 scars. `doll` is { file, src, anchors, dots } or
 * null; a picture that fails to load gives way to the drawn body.
 */
export function paintFigure(figure, injuries, doll = null) {
  figure._latest = [injuries, doll];
  const hurt = Object.values(injuries).some(Boolean);
  if (!hurt && figure._hurt) {
    figure._settling ||= setTimeout(() => {
      figure._settling = 0;
      figure._hurt = false;
      paint(figure, ...figure._latest);
    }, SETTLE_MS);
    return;
  }
  clearTimeout(figure._settling);
  figure._settling = 0;
  figure._hurt = hurt;
  paint(figure, injuries, doll);
}

function paint(figure, injuries, doll) {
  const shown = doll && figure.dataset.failed !== doll.file ? doll : null;
  const key = shown?.file || "drawn";
  if (figure.dataset.doll !== key) {
    figure.dataset.doll = key;
    if (shown) {
      figure.replaceChildren(h("div.doll", null, h("img", {
        src: shown.src, alt: "Injuries", draggable: false,
        // Wound positions are fractions of the picture, so the box takes its shape.
        onload: ({ target }) => target.parentElement.style.setProperty("--shape", target.naturalWidth / target.naturalHeight),
        onerror: () => { figure.dataset.failed = shown.file; paint(figure, ...figure._latest); },
      })));
    } else {
      figure.innerHTML = `<svg viewBox="8 2 104 200" role="img" aria-label="Injuries">${
        Object.entries(BODY).map(([part, shape]) => `<g data-part="${part}">${shape}</g>`).join("")}</svg>`;
    }
  }
  if (!shown) {
    for (const part of figure.querySelectorAll("[data-part]")) part.dataset.level = injuries[part.dataset.part] || 0;
    return;
  }
  paintDots(figure.firstElementChild, injuries, shown);
}

/** Markers stay in place between paints: a new one loads its art again, which shows as a flicker. */
function paintDots(box, injuries, { anchors, dots }) {
  const old = new Map([...box.querySelectorAll(".dot")].map((dot) => [dot.dataset.part, dot]));
  for (const [part, level] of Object.entries(injuries)) {
    const at = anchors[part];
    if (!at || !level) continue;
    let dot = old.get(part);
    old.delete(part);
    if (!dot) box.append(dot = h("i.dot", { dataset: { part } }));
    if (dot.dataset.level !== String(level)) {
      const rank = level > 3 ? level - 3 : level;
      dot.dataset.level = level;
      dot.title = `${partName(part)}: ${level > 3 ? "scar" : "wound"} ${rank}`;
      dot.textContent = rank;
    }
    dot.style.setProperty("left", `${at[0] * 100}%`);
    dot.style.setProperty("top", `${at[1] * 100}%`);
    dot.style.setProperty("--dot", dots.diameter);
  }
  for (const dot of old.values()) dot.remove();
}
