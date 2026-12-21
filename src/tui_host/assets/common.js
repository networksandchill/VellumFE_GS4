// Helpers shared by the host's pages.

const KEY = "vellum-tui-token";

export function token() {
  try { return localStorage.getItem(KEY) || ""; } catch { return ""; }
}

export function setToken(t) {
  try { localStorage.setItem(KEY, t); } catch { /* private mode: session only */ }
}

// `#token=…` (the pairing link) is stored once and dropped from the URL so
// it doesn't end up in history or a shared screenshot.
export function adoptHashToken() {
  const m = /(?:^#|&)token=([^&]+)/.exec(location.hash);
  if (!m) return;
  setToken(decodeURIComponent(m[1]));
  history.replaceState(null, "", location.pathname + location.search);
}

// The host's root URL. Works when a proxy (tailscale serve) mounts the host
// under a path prefix: pages are "/" and "/t/<name>".
export function rootUrl() {
  const i = location.pathname.indexOf("/t/");
  const base = i >= 0 ? location.pathname.slice(0, i + 1) : location.pathname.replace(/[^/]*$/, "");
  return new URL(base, location.origin);
}

export function wsUrl(path, root) {
  const u = new URL(path, root);
  u.protocol = u.protocol === "https:" ? "wss:" : "ws:";
  return u.href;
}
