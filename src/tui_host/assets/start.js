// Start page: list the host's sessions, open or stop them.
import { token, adoptHashToken, setToken, rootUrl } from "./common.js";

adoptHashToken();
const root = rootUrl();
const list = document.getElementById("sessions");
const pair = document.getElementById("pair");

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

document.getElementById("pair-form").addEventListener("submit", (e) => {
  e.preventDefault();
  setToken(document.getElementById("pair-token").value.trim());
  document.getElementById("pair-error").hidden = true;
  load();
});

load();
setInterval(() => { if (!document.hidden) load(); }, 5000);
if ("serviceWorker" in navigator) navigator.serviceWorker.register(new URL("sw.js", root)).catch(() => {});
