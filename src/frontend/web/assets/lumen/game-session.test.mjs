import assert from "node:assert/strict";
import test from "node:test";
import { GameSession, socketUrl } from "./game-session.js";

test("the socket sits beside the page, under any prefix", () => {
  assert.equal(socketUrl({ href: "http://h:1/lumen/#token=x" }), "ws://h:1/ws");
  assert.equal(socketUrl({ href: "https://h/s/8041/lumen/?a=1" }), "wss://h/s/8041/ws");
});

function connected() {
  const sent = [];
  const socket = { readyState: 1, send: (raw) => sent.push(JSON.parse(raw)), close() {} };
  const session = new GameSession({
    location: { href: "http://h/lumen/", hash: "", protocol: "http:", host: "h" },
    token: "t",
    webSocketFactory: () => socket,
  });
  session.connect();
  socket.onopen();
  const receive = (t, d, seq = 0) => socket.onmessage({ data: JSON.stringify({ v: 1, seq, t, d }) });
  receive("hello", { session: "e", character: "Irim", streams: [] });
  receive("snapshot", { mode: "full", webui_pages: [{ id: "a/b" }] });
  return { session, sent, receive };
}

test("requests resolve by id and reject with the server's error", async () => {
  const { session, sent, receive } = connected();
  const good = session.request("settings_get");
  const bad = session.request("settings_put", { key: "x" });
  const [a, b] = sent.slice(-2).map((frame) => frame.d.request_id);
  assert.notEqual(a, b);
  receive("settings", { request_id: b, error: "nope" });
  receive("settings", { request_id: a, catalog: [1] });
  await assert.rejects(bad, /nope/);
  assert.deepEqual((await good).catalog, [1]);
  session.close();
});

test("WebUI pages come from the snapshot and later deltas", () => {
  const { session, receive } = connected();
  assert.equal(session.webui.pages.length, 1);
  const seen = [];
  session.subscribe((event) => seen.push(event.type));
  receive("webui_pages", { pages: [] });
  assert.equal(session.webui.pages.length, 0);
  assert.ok(seen.includes("webui_pages"));
  session.close();
});

test("the relay's own replies reach the page", () => {
  const sockets = [];
  const session = new GameSession({
    location: { href: "http://h/s/x/lumen/", hash: "" }, token: "old",
    webSocketFactory: () => (sockets.push({ readyState: 1, send() {}, close() {} }), sockets.at(-1)),
    setTimeout: () => 1, clearTimeout() {},
  });
  let current = "";
  session.subscribe((event) => { if (event.connection) current = event.connection.status; });
  const status = () => current;
  session.connect();
  sockets[0].onmessage({ data: '{"t":"relay_unavailable","seq":0,"d":{}}' });
  sockets[0].onclose();
  assert.deepEqual([session.absent, status()], [true, "reconnecting"]);
  session.connect();
  sockets[1].onmessage({ data: '{"t":"auth_failed","seq":0,"d":{}}' });
  assert.deepEqual([session.absent, status()], [false, "denied"]);
  session.close();
});

test("requests fail at once while offline", async () => {
  const session = new GameSession({
    location: { href: "http://h/lumen/", hash: "" }, token: "t", webSocketFactory: () => ({}),
  });
  await assert.rejects(session.request("settings_get"), /Not connected/);
});

test("a page greeted before the host knew the character learns the name later", () => {
  const { session, receive } = connected();
  receive("hello", { session: "e2", character: null, streams: [] });
  receive("snapshot", { mode: "full" });
  const names = [];
  session.subscribe((event) => names.push(event.state?.character));
  receive("lumen_config", { global: {}, character: null, character_name: null });
  assert.ok(!names.includes("Irim"));
  receive("lumen_config", { global: {}, character: {}, character_name: "Irim" });
  assert.equal(names.at(-1), "Irim");
  // Once known, settings never rename the player.
  receive("lumen_config", { global: {}, character: {}, character_name: "Other" });
  assert.equal(names.at(-1), "Irim");
  session.close();
});
