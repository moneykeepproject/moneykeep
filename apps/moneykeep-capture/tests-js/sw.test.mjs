// mobile-capture.md AT32: the service worker caches only the app shell and sends
// /api/ requests to the network. Runs web/sw.js in a minimal fake of the service
// worker globals (Node 22 test runner, no packages).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const source = readFileSync(new URL("../web/sw.js", import.meta.url), "utf8");

function load() {
  const handlers = {};
  const cached = new Map(); // cache name -> Set of paths
  const fetched = [];
  const self = {
    location: { origin: "https://capture.example.com" },
    addEventListener: (type, fn) => {
      handlers[type] = fn;
    },
    skipWaiting: async () => {},
    clients: { claim: async () => {} },
  };
  const caches = {
    open: async (name) => {
      if (!cached.has(name)) cached.set(name, new Set());
      return {
        addAll: async (paths) => paths.forEach((p) => cached.get(name).add(p)),
      };
    },
    keys: async () => [...cached.keys()],
    delete: async (name) => cached.delete(name),
    match: async (req) => {
      const path = new URL(req.url).pathname;
      for (const set of cached.values()) if (set.has(path)) return { cachedPath: path };
      return undefined;
    },
  };
  const fetch = async (req) => {
    fetched.push(req.url);
    return { network: true };
  };
  vm.runInNewContext(source, { self, caches, fetch, URL, Promise });
  return { handlers, cached, fetched };
}

async function install(sw) {
  let wait;
  sw.handlers.install({ waitUntil: (p) => (wait = p) });
  await wait;
}

function fetchEvent(sw, url, method = "GET") {
  let responded = null;
  sw.handlers.fetch({
    request: { url, method },
    respondWith: (p) => (responded = p),
  });
  return responded;
}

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
  for (const p of paths) assert.ok(!p.startsWith("/api/"), p);
});

test("/api/ requests go to the network and are not cached", async () => {
  const sw = load();
  await install(sw);
  for (const [url, method] of [
    ["https://capture.example.com/api/v1/lists", "GET"],
    ["https://capture.example.com/api/v1/expenses", "POST"],
    ["https://capture.example.com/api/v1/health", "GET"],
  ]) {
    assert.equal(fetchEvent(sw, url, method), null, url);
  }
  const [paths] = [...sw.cached.values()];
  assert.ok(![...paths].some((p) => p.startsWith("/api/")));
});

test("the shell is served cache-first; other pages are left to the browser", async () => {
  const sw = load();
  await install(sw);
  const hit = await fetchEvent(sw, "https://capture.example.com/start.js");
  assert.deepEqual(hit, { cachedPath: "/start.js" });
  assert.equal(sw.fetched.length, 0);
  assert.equal(fetchEvent(sw, "https://capture.example.com/other"), null);
});

test("activate deletes old caches, the ones from before the rename too", async () => {
  const sw = load();
  await (await caches_of(sw)).open("mc-capture-v1");
  await install(sw);
  let wait;
  sw.handlers.activate({ waitUntil: (p) => (wait = p) });
  await wait;
  assert.deepEqual([...sw.cached.keys()], ["moneykeep-capture-v2"]);
});

async function caches_of(sw) {
  // Seed an old cache through the same fake.
  return {
    open: async (name) => sw.cached.set(name, new Set(["/old.js"])),
  };
}
