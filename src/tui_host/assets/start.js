// Start page: list the host's sessions, open or stop them.
import { token, adoptHashToken, setToken, rootUrl } from "./common.js";

adoptHashToken();
const root = rootUrl();
const list = document.getElementById("sessions");
const pair = document.getElementById("pair");
// While a Phone button waits for a login, the list isn't redrawn under it.
let waiting = false;

async function load() {
  const t = token();
  if (!t) { pair.hidden = false; return; }
  let res;
  try {
    res = await fetch(new URL("api/sessions", root), { headers: { "x-vellum-token": t } });
  } catch {
    setTimeout(load, 3000);
    return;
  }
  if (res.status === 401) {
    pair.hidden = false;
    document.getElementById("pair-error").hidden = false;
    return;
  }
  pair.hidden = true;
  const { sessions } = await res.json();
  document.getElementById("empty").hidden = sessions.length > 0;
  list.replaceChildren(...sessions.map(row));
}

function row(s) {
  const li = document.createElement("li");
  li.className = "session" + (s.running ? " running" : "");
  const a = document.createElement("a");
  a.href = new URL(`t/${encodeURIComponent(s.name)}`, root).href;
  a.className = "open";
  const title = document.createElement("span");
  title.className = "name";
  title.textContent = s.name;
  const detail = document.createElement("span");
  detail.className = "detail";
  if (s.running) {
    const bits = ["running"];
    if (s.viewers) bits.push(`${s.viewers} viewer${s.viewers === 1 ? "" : "s"}`);
    if (s.web_character) bits.push("WebUI");
    detail.textContent = bits.join(" · ");
  } else if (s.exit) {
    detail.textContent = `ended (code ${s.exit.code}) · open to restart`;
  } else {
    detail.textContent = s.command || "login shell";
  }
  a.append(title, detail);
  li.appendChild(a);
  if (s.character || s.web_character) li.appendChild(phoneButton(s, detail));
  if (s.running) {
    const stop = document.createElement("button");
    stop.type = "button";
    stop.className = "stop";
    stop.textContent = "Stop";
    stop.title = "Hang up this session (like closing its terminal window)";
    stop.addEventListener("click", async () => {
      if (!confirm(`Hang up ${s.name}?`)) return;
      await fetch(new URL(`api/sessions/${encodeURIComponent(s.name)}/stop`, root), {
        method: "POST", headers: { "x-vellum-token": token() },
      });
      setTimeout(load, 300);
    });
    li.appendChild(stop);
  }
  return li;
}

// The phone client (the character's own Vellum web page, relayed under
// /s/<name>/). Starts the session first when it isn't running, then waits
// for the character's web server to come up (Lich login takes a while).
function phoneButton(s, detail) {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "phone";
  b.textContent = "Phone";
  b.title = "Open the touch client for this character";
  const open = () => {
    location.href = new URL(`s/${encodeURIComponent(s.name)}/play`, root).href +
      `#token=${encodeURIComponent(token())}`;
  };
  b.addEventListener("click", async () => {
    if (s.running && s.web_character) return open();
    b.disabled = true;
    waiting = true;
    try { await startAndWait(); } finally { waiting = false; b.disabled = false; }
  });
  async function startAndWait() {
    if (!s.running) {
      const res = await fetch(new URL(`api/sessions/${encodeURIComponent(s.name)}/start`, root), {
        method: "POST", headers: { "x-vellum-token": token() },
      }).catch(() => null);
      if (!res || !res.ok) {
        detail.textContent = "could not start";
        return;
      }
    }
    detail.textContent = "logging in…";
    for (let i = 0; i < 90; i++) {
      await new Promise((r) => setTimeout(r, 1000));
      const res = await fetch(new URL("api/sessions", root), {
        headers: { "x-vellum-token": token() },
      }).catch(() => null);
      if (!res || !res.ok) continue;
      const now = (await res.json()).sessions.find((x) => x.name === s.name);
      if (now && now.web_character) return open();
      if (now && !now.running) break;
    }
    detail.textContent = "did not come up · open the terminal to see why";
  }
  return b;
}

document.getElementById("pair-form").addEventListener("submit", (e) => {
  e.preventDefault();
  setToken(document.getElementById("pair-token").value.trim());
  document.getElementById("pair-error").hidden = true;
  load();
});

load();
setInterval(() => { if (!document.hidden && !waiting) load(); }, 5000);
if ("serviceWorker" in navigator) navigator.serviceWorker.register(new URL("sw.js", root)).catch(() => {});
