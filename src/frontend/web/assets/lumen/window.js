/**
 * A Lich script window popped out into a browser window of its own. The Lumen
 * page that opened it hands over what it needs (dialogs.js, `popOut`): the
 * page's address, the edits made so far, and how to reach the host.
 */

import { h } from "./dom.js";
import { LichFrame } from "./lich-frame.js";

const root = document.documentElement;
const id = location.hash.slice(1);
let handoff = null;
try { handoff = opener?.lumenPopped?.(id, window); } catch { /* opened by something else */ }

/** Ask the host itself, so this works after the Lumen page has gone. */
function closeInLich() {
  const socket = new WebSocket(handoff.host);
  const done = () => window.close();
  socket.onopen = () => {
    socket.send(JSON.stringify({ t: "auth", token: handoff.token }));
    socket.send(JSON.stringify({ t: "lich_close", id: handoff.id }));
    setTimeout(done, 150);
  };
  socket.onerror = done;
}

/** The theme follows the Lumen page for as long as that is open. */
function followTheme() {
  const from = opener.document.documentElement;
  const copy = () => {
    root.dataset.theme = from.dataset.theme;
    root.dataset.font = from.dataset.font || "";
    root.style.cssText = from.style.cssText;
  };
  copy();
  new opener.MutationObserver(copy).observe(from, { attributes: true, attributeFilter: ["data-theme", "data-font", "style"] });
}

if (!handoff) document.body.append(h("p.empty", null, "This window belongs to a Lumen page that has closed. Open it again from the game."));
else {
  let leaving = false;
  followTheme();
  const frame = new LichFrame({
    url: handoff.url, phone: false, alone: true, edits: handoff.edits,
    onclose: () => { leaving = true; closeInLich(); },
    onback: (edits) => { leaving = true; handoff.back(edits); window.close(); },
    ontitle: (title) => { document.title = title; },
  });
  document.body.append(frame.el);
  addEventListener("beforeunload", (event) => {
    if (!leaving && !handoff.ended() && frame.api?.edits()) event.preventDefault();
  });
}
