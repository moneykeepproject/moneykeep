// mobile-capture.md AT32 and revision 6 (AT44–AT47): the service worker caches only
// the app shell, sends /api/ requests to the network, and serves the shell
// network-first. Runs web/sw.js in a minimal fake of the service worker globals
// (Node 22 test runner, no packages).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const source = readFileSync(new URL("../web/sw.js", import.meta.url), "utf8");
const ORIGIN = "https://capture.example.com";

function pathOf(req) {
  return new URL(typeof req === "string" ? req : req.url, ORIGIN).pathname;
}

// A fake response. `type` is "basic", "opaque" or "opaqueredirect".
function response(body, { status = 200, type = "basic" } = {}) {
  return {
    body,
    status,
    type,
    ok: status >= 200 && status <= 299,
    clone() {
      return response(body, { status, type });
    },
  };
}

// `network(path)` answers a fetch: a response, or throws (offline).
function load(network = (path) => response(`network ${path}`)) {
  const handlers = {};
  const cached = new Map(); // cache name -> Map of path -> response
  const fetched = [];
  const self = {
    location: { origin: ORIGIN },
    addEventListener: (type, fn) => {
      handlers[type] = fn;
    },
    skipWaiting: async () => {},
    clients: { claim: async () => {} },
  };
  const caches = {
    open: async (name) => {
      if (!cached.has(name)) cached.set(name, new Map());
      const entries = cached.get(name);
      return {
        addAll: async (paths) =>
          paths.forEach((p) => entries.set(p, response(`cached ${p}`))),
        put: async (req, res) => {
          entries.set(pathOf(req), res);
        },
      };
    },
    keys: async () => [...cached.keys()],
    delete: async (name) => cached.delete(name),
    match: async (req) => {
      const path = pathOf(req);
      for (const entries of cached.values()) if (entries.has(path)) return entries.get(path);
      return undefined;
    },
  };
  const fetch = async (req) => {
    fetched.push(req.url);
    return network(pathOf(req));
  };
  vm.runInNewContext(source, { self, caches, fetch, URL, Promise });
  const sw = { handlers, cached, fetched, network };
  return sw;
}

async function install(sw) {
  let wait;
  sw.handlers.install({ waitUntil: (p) => (wait = p) });
  await wait;
}

async function activate(sw) {
  let wait;
  sw.handlers.activate({ waitUntil: (p) => (wait = p) });
  await wait;
}

function fetchEvent(sw, url, { method = "GET", mode = "no-cors" } = {}) {
  let responded = null;
  sw.handlers.fetch({
    request: { url, method, mode },
    respondWith: (p) => (responded = p),
  });
  return responded;
}

const offline = () => {
  throw new TypeError("Failed to fetch");
};

test("install caches only shell files, never the API", async () => {
  const sw = load();
  await install(sw);
  assert.equal(sw.cached.size, 1);
  const [paths] = [...sw.cached.values()];
  assert.ok(paths.has("/"));
  assert.ok(paths.has("/index.html"));
  assert.ok(paths.has("/moneykeep-capture_bg.wasm"));
  assert.ok(paths.has("/manifest.webmanifest"));
  assert.ok(paths.has("/icons/icon-512.png"));
  for (const p of paths.keys()) assert.ok(!p.startsWith("/api/"), p);
});

test("/api/ requests go to the network and are not cached", async () => {
  const sw = load();
  await install(sw);
  for (const [url, method] of [
    [`${ORIGIN}/api/v1/lists`, "GET"],
    [`${ORIGIN}/api/v1/expenses`, "POST"],
    [`${ORIGIN}/api/v1/health`, "GET"],
  ]) {
    assert.equal(fetchEvent(sw, url, { method }), null, url);
  }
  const [paths] = [...sw.cached.values()];
  assert.ok(![...paths.keys()].some((p) => p.startsWith("/api/")));
});

test("non-shell pages and non-GET requests are left to the browser", async () => {
  const sw = load();
  await install(sw);
  assert.equal(fetchEvent(sw, `${ORIGIN}/other`), null);
  assert.equal(fetchEvent(sw, `${ORIGIN}/other`, { mode: "navigate" }), null);
  assert.equal(fetchEvent(sw, `${ORIGIN}/start.js`, { method: "POST" }), null);
  assert.equal(sw.fetched.length, 0);
});

test("AT44: a page load uses the network's answer, an opaque redirect too", async () => {
  let answer = response("network page");
  const sw = load(() => answer);
  await install(sw);
  const online = await fetchEvent(sw, `${ORIGIN}/`, { mode: "navigate" });
  assert.equal(online.body, "network page");
  assert.deepEqual(sw.fetched, [`${ORIGIN}/`]);
  // Cloudflare Access answers with a redirect to its sign-in.
  answer = response(null, { status: 0, type: "opaqueredirect" });
  const redirect = await fetchEvent(sw, `${ORIGIN}/`, { mode: "navigate" });
  assert.equal(redirect, answer, "the redirect itself, not the cached page");
  assert.equal(redirect.type, "opaqueredirect");
});

test("AT45: a page load while the network fails answers with the cached page", async () => {
  const sw = load(offline);
  await install(sw);
  const res = await fetchEvent(sw, `${ORIGIN}/`, { mode: "navigate" });
  assert.equal(res.body, "cached /index.html");
  // With only "/" cached, that is used.
  sw.cached.get("moneykeep-capture-v4").delete("/index.html");
  const res2 = await fetchEvent(sw, `${ORIGIN}/index.html`, { mode: "navigate" });
  assert.equal(res2.body, "cached /");
});

test("AT46: a shell file is network-first and refreshes the cache", async () => {
  let net = (path) => response(`new ${path}`);
  const sw = load((path) => net(path));
  await install(sw);
  const wasm = `${ORIGIN}/moneykeep-capture_bg.wasm`;
  const res = await fetchEvent(sw, wasm);
  assert.equal(res.body, "new /moneykeep-capture_bg.wasm");
  assert.deepEqual(sw.fetched, [wasm]);
  const entries = sw.cached.get("moneykeep-capture-v4");
  assert.equal(entries.get("/moneykeep-capture_bg.wasm").body, "new /moneykeep-capture_bg.wasm");
  // The network fails: the cached copy (the updated one).
  net = offline;
  assert.equal((await fetchEvent(sw, wasm)).body, "new /moneykeep-capture_bg.wasm");
  // A redirect (Access) or another status: the cached copy, and the cache is kept.
  for (const answer of [
    response(null, { status: 302 }),
    response(null, { status: 0, type: "opaqueredirect" }),
    response("error", { status: 500 }),
    response(null, { status: 0, type: "opaque" }),
  ]) {
    net = () => answer;
    assert.equal((await fetchEvent(sw, wasm)).body, "new /moneykeep-capture_bg.wasm");
    assert.equal(entries.get("/moneykeep-capture_bg.wasm").body, "new /moneykeep-capture_bg.wasm");
  }
  // Nothing cached: the network's answer.
  entries.delete("/start.js");
  const redirect = response(null, { status: 0, type: "opaqueredirect" });
  net = () => redirect;
  assert.equal(await fetchEvent(sw, `${ORIGIN}/start.js`), redirect);
});

test("AT47: install uses moneykeep-capture-v4; activate deletes the old caches", async () => {
  const sw = load();
  sw.cached.set("moneykeep-capture-v3", new Map([["/", response("old")]]));
  sw.cached.set("mc-capture-v1", new Map([["/old.js", response("old")]]));
  await install(sw);
  assert.ok(sw.cached.has("moneykeep-capture-v4"));
  await activate(sw);
  assert.deepEqual([...sw.cached.keys()], ["moneykeep-capture-v4"]);
});
