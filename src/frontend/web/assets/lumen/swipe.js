/** Swiping a phone drawer shut: it follows the finger, then closes or springs back. */

/** How far a finger moves before it is scrolling or swiping, not tapping. */
const SLOP_PX = 10;
/** Let go past this share of the drawer's width and it closes. */
const CLOSE_SHARE = 0.35;
/** A flick this fast (px/ms) decides by itself, either way. */
const FLICK = 0.45;
/** Only the last moments count towards a flick, so a pause cancels it. */
const FLICK_MS = 90;
/** Longer than the drawer's transition, for when there is none to wait for. */
const SETTLE_MS = 260;

/** What the finger is doing: "swipe", "scroll", or null while it could be a tap. */
export function readMove(dx, dy) {
  if (Math.hypot(dx, dy) < SLOP_PX) return null;
  return Math.abs(dx) > Math.abs(dy) * 1.2 ? "swipe" : "scroll";
}

/** How far the drawer has moved off its own side; it can't be pulled further in. */
export const pushed = (side, dx) => Math.max(0, side === "left" ? -dx : dx);

/** Speed in px/ms towards the drawer's own side, over the last moments. */
export function flickSpeed(side, samples) {
  const last = samples.at(-1);
  const first = samples.find((sample) => last.t - sample.t <= FLICK_MS);
  if (last.t <= first.t) return 0;
  return (side === "left" ? first.x - last.x : last.x - first.x) / (last.t - first.t);
}

export function shouldClose({ distance, width, speed }) {
  if (Math.abs(speed) >= FLICK) return speed > 0 && distance > 0;
  return distance > width * CLOSE_SHARE;
}

/**
 * Listen on `root`, which holds the drawers and the scrim beside them.
 * `opened()` gives the open drawer as `{ side, el }`, or null; `close(side)`
 * runs once it has slid away.
 */
export function bindSwipeClose(root, { scrim, opened, close }) {
  let swipe = null;
  let settling = null;

  const place = (el, side, distance) => {
    el.style.translate = `${side === "left" ? -distance : distance}px`;
    scrim.style.opacity = String(1 - Math.min(1, distance / swipe.width));
  };
  const reset = (el) => {
    el.style.translate = "";
    el.style.transition = "";
    scrim.style.opacity = "";
    scrim.style.transition = "";
  };
  const settle = () => {
    if (!settling) return;
    const { el, side, closing, timer } = settling;
    clearTimeout(timer);
    settling = null;
    // Closing first: clearing the styles of an open drawer would show it again.
    if (closing && opened()?.side === side) close(side);
    reset(el);
  };

  root.addEventListener("pointerdown", (event) => {
    if (event.pointerType === "mouse" || !event.isPrimary) return;
    settle();
    const drawer = opened();
    if (!drawer || event.target.closest?.("input[type=range]")) return;
    swipe = { ...drawer, id: event.pointerId, x: event.clientX, y: event.clientY, width: drawer.el.offsetWidth, on: false, samples: [] };
  });

  root.addEventListener("pointermove", (event) => {
    if (event.pointerId !== swipe?.id) return;
    const dx = event.clientX - swipe.x;
    if (!swipe.on) {
      const move = readMove(dx, event.clientY - swipe.y);
      if (move === "scroll") swipe = null;
      if (move !== "swipe") return;
      swipe.on = true;
      // From here the drawer moves from under the finger; start from where it is.
      swipe.x = event.clientX;
      root.setPointerCapture(event.pointerId);
      swipe.el.style.transition = scrim.style.transition = "none";
    }
    swipe.samples.push({ x: event.clientX, t: event.timeStamp });
    swipe.distance = pushed(swipe.side, event.clientX - swipe.x);
    place(swipe.el, swipe.side, swipe.distance);
  });

  const end = (event) => {
    if (event.pointerId !== swipe?.id) return;
    const { el, side, on, width, distance, samples } = swipe;
    if (!on) {
      swipe = null;
      return;
    }
    // The lift counts as a sample: a finger that stopped first is no flick.
    samples.push({ x: event.type === "pointerup" ? event.clientX : samples.at(-1).x, t: event.timeStamp });
    const closing = event.type === "pointerup" && opened()?.side === side
      && shouldClose({ distance, width, speed: flickSpeed(side, samples) });
    el.style.transition = "";
    scrim.style.transition = "opacity .2s ease";
    place(el, side, closing ? width * 1.02 : 0);
    swipe = null;
    settling = { el, side, closing, timer: setTimeout(settle, SETTLE_MS) };
    // Lifting the finger must not press what the swipe began on.
    const swallow = (click) => { click.stopPropagation(); click.preventDefault(); };
    addEventListener("click", swallow, { capture: true, once: true });
    setTimeout(() => removeEventListener("click", swallow, { capture: true }), 50);
  };
  root.addEventListener("pointerup", end);
  root.addEventListener("pointercancel", end);
}
