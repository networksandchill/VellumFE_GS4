/**
 * Lumen's session: Despana's protocol reducer plus the parts of the wire it
 * does not model (request/reply settings, Lich WebUI pages, login).
 */
import DesktopSession from "../despana/session.js";

const REPLIES = new Set(["settings", "highlights", "streams", "lumen_config"]);
const REQUEST_TIMEOUT_MS = 8000;

/** `/lumen/` behind any prefix talks to the `/ws` beside it. */
export function socketUrl(location) {
  const url = new URL("../ws", location.href);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  url.search = "";
  url.hash = "";
  return url.href;
}

export class GameSession extends DesktopSession {
  constructor(options) {
    super({ url: socketUrl(options.location), ...options });
    this._requests = new Map();
    this._requestId = 0;
    this.webui = { pages: [], connected: false };
  }

  get token() {
    return this._token || "";
  }

  /** Send a frame that is not a game command. Returns false when offline. */
  sendFrame(type, data = {}) {
    if (this._socket?.readyState !== 1 || !this._synchronized) return false;
    this._socket.send(JSON.stringify({ t: type, d: data }));
    return true;
  }

  /** Send a correlated request; resolves with the reply, rejects on error. */
  request(type, data = {}) {
    // Far above the ids link taps and map requests use on this connection.
    const id = 1_000_000 + ++this._requestId;
    return new Promise((resolve, reject) => {
      if (!this.sendFrame(type, { ...data, request_id: id })) {
        reject(new Error("Not connected"));
        return;
      }
      const timer = setTimeout(() => {
        this._requests.delete(id);
        reject(new Error("No reply from Vellum"));
      }, REQUEST_TIMEOUT_MS);
      this._requests.set(id, { resolve, reject, timer });
    });
  }

  _handleSnapshot(payload) {
    if (Array.isArray(payload?.webui_pages)) {
      this.webui = { pages: payload.webui_pages, connected: true };
    }
    super._handleSnapshot(payload);
  }

  _handleDelta(type, seq, payload) {
    if (REPLIES.has(type)) {
      // Without a request id it announces a change made in another browser.
      if (type === "lumen_config" && !payload?.request_id) {
        this._emit(type, { payload });
        return;
      }
      const pending = this._requests.get(payload?.request_id);
      if (!pending) return;
      this._requests.delete(payload.request_id);
      clearTimeout(pending.timer);
      if (payload.error) pending.reject(Object.assign(new Error(payload.error), { refused: true }));
      else pending.resolve(payload);
      return;
    }
    if (type === "webui_pages") {
      this.webui = { pages: payload?.pages || [], connected: true };
    } else if (type === "webui_connected") {
      const connected = payload?.connected === true;
      this.webui = { pages: connected ? this.webui.pages : [], connected };
    }
    if (type.startsWith("webui_") || type === "profiles") {
      this._emit(type, { payload });
      return;
    }
    super._handleDelta(type, seq, payload);
  }
}
