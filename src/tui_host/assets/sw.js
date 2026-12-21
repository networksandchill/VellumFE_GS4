// VellumFE browser TUI host service worker: makes the pages installable
// (standalone windows pass through more shortcuts than a browser tab) and
// paints the shell while the host is unreachable. Network-first, shell
// only: never the API, websockets, or relayed /s/ traffic.

const CACHE = "vellum-tui-shell-v6";
const SHELL = [
  "./",
  "manifest.webmanifest",
  "icon.svg",
  "assets/term.css",
  "assets/start.js",
  "assets/common.js",
  "assets/term.js",
  "assets/keys.js",
  "assets/popups.js",
  "assets/webui-core.js",
  "assets/webui-render.js",
  "assets/webui.css",
  "assets/xterm.mjs",
  "assets/xterm.css",
  "assets/addon-fit.mjs",
  "assets/addon-web-links.mjs",
  "assets/addon-clipboard.mjs",
  "assets/addon-unicode11.mjs",
  "assets/addon-webgl.mjs",
  "assets/0xproto-nerd.woff2",
];

const scopeUrl = (p) => new URL(p, self.registration.scope).href;

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches.open(CACHE).then((c) => c.addAll(SHELL.map(scopeUrl))).then(() => self.skipWaiting())
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim())
  );
});

self.addEventListener("fetch", (event) => {
  const req = event.request;
  if (req.method !== "GET") return;
  const url = new URL(req.url);
  if (url.origin !== location.origin) return;
  const scope = new URL(self.registration.scope);
  const rel = url.pathname.startsWith(scope.pathname) ? url.pathname.slice(scope.pathname.length) : null;
  if (rel === null) return;
  // Terminal pages share one cached shell per session URL.
  const cacheable = SHELL.includes(rel || "./") || rel === "" || rel.startsWith("t/");
  if (!cacheable) return;
  event.respondWith(
    fetch(req)
      .then((res) => {
        if (res.ok) {
          const copy = res.clone();
          caches.open(CACHE).then((c) => c.put(req, copy));
        }
        return res;
      })
      .catch(() => caches.match(req).then((hit) => hit || Response.error()))
  );
});
