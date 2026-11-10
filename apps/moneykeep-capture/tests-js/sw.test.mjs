// mobile-capture.md AT32, revision 6 (AT44–AT47), revision 14 (AT80–AT81) and
// revision 15 (tests 84–85): the service worker caches only the app shell, one cache
// per build, sends /api/ requests to the network, serves the shell network-first,
// and never mixes the glue and the module of different builds. Runs web/sw.js in a minimal fake of the service worker globals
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

// The build the tests' worker is (the server writes it into sw.js).
const BUILD = "0.9.0+aaaaaaaaaaaa";
const CACHE = `moneykeep-capture-${BUILD}`;

// `network(path, init)` answers a fetch: a response, or throws (offline).
function load(network = (path) => response(`network ${path}`), build = BUILD, globals = {}) {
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
          paths.forEach((p) => entries.set(p, response(`cached ${name} ${p}`))),
        put: async (req, res) => {
          entries.set(pathOf(req), res);
        },
        match: async (req) => entries.get(pathOf(req)),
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
  const fetch = async (req, init) => {
    fetched.push(typeof req === "string" ? req : req.url);
    return network(pathOf(req), init);
  };
  // The pages the worker tells (clients.get(id).postMessage).
  const told = [];
  self.clients.get = async (id) => ({ postMessage: (data) => told.push([id, data]) });
  const stamped = source.replaceAll("__MK_CAPTURE_VERSION__", build);
  vm.runInNewContext(stamped, { self, caches, fetch, URL, Promise, Date, ...globals });
  const sw = { handlers, cached, fetched, network, told };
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

function fetchEvent(sw, url, { method = "GET", mode = "no-cors", clientId = "page-1" } = {}) {
  let responded = null;
  sw.handlers.fetch({
    clientId,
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
  assert.equal(res.body, `cached ${CACHE} /index.html`);
  // With only "/" cached, that is used.
  sw.cached.get(CACHE).delete("/index.html");
  const res2 = await fetchEvent(sw, `${ORIGIN}/index.html`, { mode: "navigate" });
  assert.equal(res2.body, `cached ${CACHE} /`);
});

test("AT46: a shell file is network-first and refreshes the cache", async () => {
  // Revision 15: the glue and the module are served as a pair (AT85); the other
  // shell files keep this behaviour.
  let net = (path) => response(`new ${path}`);
  const sw = load((path) => net(path));
  await install(sw);
  const file = `${ORIGIN}/start.js`;
  const res = await fetchEvent(sw, file);
  assert.equal(res.body, "new /start.js");
  assert.deepEqual(sw.fetched, [file]);
  const entries = sw.cached.get(CACHE);
  assert.equal(entries.get("/start.js").body, "new /start.js");
  // The network fails: the cached copy (the updated one).
  net = offline;
  assert.equal((await fetchEvent(sw, file)).body, "new /start.js");
  // A redirect (Access) or another status: the cached copy, and the cache is kept.
  for (const answer of [
    response(null, { status: 302 }),
    response(null, { status: 0, type: "opaqueredirect" }),
    response("error", { status: 500 }),
    response(null, { status: 0, type: "opaque" }),
  ]) {
    net = () => answer;
    assert.equal((await fetchEvent(sw, file)).body, "new /start.js");
    assert.equal(entries.get("/start.js").body, "new /start.js");
  }
  // Nothing cached: the network's answer.
  entries.delete("/shell.js");
  const redirect = response(null, { status: 0, type: "opaqueredirect" });
  net = () => redirect;
  assert.equal(await fetchEvent(sw, `${ORIGIN}/shell.js`), redirect);
});

test("AT47/AT84: install uses this build's cache; activate deletes the old caches", async () => {
  const sw = load();
  sw.cached.set("moneykeep-capture-v3", new Map([["/", response("old")]]));
  sw.cached.set("mc-capture-v1", new Map([["/old.js", response("old")]]));
  await install(sw);
  assert.ok(sw.cached.has(CACHE));
  await activate(sw);
  assert.deepEqual([...sw.cached.keys()], [CACHE]);
});

// Revision 14: Cloudflare answers for the computer while it is off.
const CF_1033 = "<!DOCTYPE html><html><head><title>Cloudflare Tunnel error</title></head><body>Error 1033</body></html>";

test("AT80: a page load answered with 5xx uses the cached shell; 4xx and redirects pass through", async () => {
  let answer = response(CF_1033, { status: 530 });
  const sw = load(() => answer);
  await install(sw);
  const r530 = await fetchEvent(sw, `${ORIGIN}/`, { mode: "navigate" });
  assert.equal(r530.body, `cached ${CACHE} /index.html`, "530: the cached app, not Cloudflare's page");
  for (const status of [500, 502, 503, 504, 520, 521, 522, 523, 524, 525, 526, 527]) {
    answer = response(`error ${status}`, { status });
    const r = await fetchEvent(sw, `${ORIGIN}/`, { mode: "navigate" });
    assert.equal(r.body, `cached ${CACHE} /index.html`, `${status}`);
  }
  // A 404 is shown as it is.
  answer = response("not found", { status: 404 });
  assert.equal(await fetchEvent(sw, `${ORIGIN}/`, { mode: "navigate" }), answer);
  // Access's redirect to its sign-in is still passed through.
  answer = response(null, { status: 0, type: "opaqueredirect" });
  assert.equal(await fetchEvent(sw, `${ORIGIN}/`, { mode: "navigate" }), answer);
  // A 200 is the network's page.
  answer = response("network page");
  assert.equal((await fetchEvent(sw, `${ORIGIN}/`, { mode: "navigate" })).body, "network page");
  // Nothing cached: the 530 answer is shown.
  sw.cached.clear();
  answer = response(CF_1033, { status: 530 });
  assert.equal(await fetchEvent(sw, `${ORIGIN}/`, { mode: "navigate" }), answer);
});

test("AT81/AT84: activation deletes -v3 and -v4 and other builds' caches", async () => {
  const sw = load();
  sw.cached.set("moneykeep-capture-v3", new Map([["/", response("old")]]));
  sw.cached.set("moneykeep-capture-v4", new Map([["/", response("old")]]));
  sw.cached.set("moneykeep-capture-0.8.0+bbbbbbbbbbbb", new Map([["/", response("old")]]));
  await install(sw);
  assert.ok(sw.cached.has(CACHE));
  await activate(sw);
  assert.deepEqual([...sw.cached.keys()], [CACHE]);
});

test("AT84: the cache name is the build the server wrote into sw.js", async () => {
  assert.match(source, /const VERSION = "moneykeep-capture-__MK_CAPTURE_VERSION__";/);
  assert.ok(!source.includes("moneykeep-capture-v4"), "no fixed cache name any more");
  const a = load(undefined, "1.0.0+111111111111");
  await install(a);
  assert.deepEqual([...a.cached.keys()], ["moneykeep-capture-1.0.0+111111111111"]);
  // A new build installs its own cache next to the old one, then activation
  // deletes the old one.
  const b = load(undefined, "1.0.1+222222222222");
  b.cached.set("moneykeep-capture-1.0.0+111111111111", a.cached.get("moneykeep-capture-1.0.0+111111111111"));
  await install(b);
  assert.equal(b.cached.size, 2);
  await activate(b);
  assert.deepEqual([...b.cached.keys()], ["moneykeep-capture-1.0.1+222222222222"]);
});

// Revision 15: the glue and the module of one build, together.
const GLUE = `${ORIGIN}/moneykeep-capture.js`;
const WASM = `${ORIGIN}/moneykeep-capture_bg.wasm`;

// Build A's worker, installed, with build B's cache present too (B installing).
async function buildA(network) {
  const sw = load(network);
  await install(sw);
  sw.cached.set(
    "moneykeep-capture-0.9.1+bbbbbbbbbbbb",
    new Map([
      ["/moneykeep-capture.js", response("B glue (cached)")],
      ["/moneykeep-capture_bg.wasm", response("B wasm (cached)")],
    ]),
  );
  return sw;
}

test("AT85: glue from build B and the module redirected: both from build A's cache; the page is told", async () => {
  const sw = await buildA((path) =>
    path === "/moneykeep-capture.js"
      ? response("B glue")
      : response(null, { status: 0, type: "opaqueredirect" }),
  );
  const glue = await fetchEvent(sw, GLUE);
  const wasm = await fetchEvent(sw, WASM);
  assert.equal(glue.body, `cached ${CACHE} /moneykeep-capture.js`, "never build B's glue");
  assert.equal(wasm.body, `cached ${CACHE} /moneykeep-capture_bg.wasm`);
  // One network round for the pair: both fetched once, redirects not followed.
  assert.deepEqual(sw.fetched.sort(), [GLUE, WASM].sort());
  await new Promise((r) => setTimeout(r, 0));
  // (The message is made in the worker's context: compared as JSON.)
  assert.deepEqual(JSON.parse(JSON.stringify(sw.told)), [
    ["page-1", { type: "moneykeep-capture-shell", build: BUILD, reason: "redirect" }],
  ]);
  // The cache is not changed by build B's glue.
  assert.equal(sw.cached.get(CACHE).get("/moneykeep-capture.js").body, `cached ${CACHE} /moneykeep-capture.js`);
});

test("AT85: the module first, the glue redirected (302): both cached, the page told once", async () => {
  const sw = await buildA((path) =>
    path === "/moneykeep-capture_bg.wasm" ? response("B wasm") : response(null, { status: 302 }),
  );
  const wasm = await fetchEvent(sw, WASM);
  const glue = await fetchEvent(sw, GLUE);
  assert.equal(wasm.body, `cached ${CACHE} /moneykeep-capture_bg.wasm`);
  assert.equal(glue.body, `cached ${CACHE} /moneykeep-capture.js`);
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(sw.told.length, 1);
});

test("AT85: both ok from the network: both from the network, nothing told", async () => {
  const sw = await buildA((path, init) => {
    assert.equal(init && init.redirect, "manual", "redirects are seen, not followed");
    return response(`B ${path}`);
  });
  assert.equal((await fetchEvent(sw, GLUE)).body, "B /moneykeep-capture.js");
  assert.equal((await fetchEvent(sw, WASM)).body, "B /moneykeep-capture_bg.wasm");
  assert.equal(sw.fetched.length, 2);
  // The next page load starts a new round.
  assert.equal((await fetchEvent(sw, GLUE)).body, "B /moneykeep-capture.js");
  assert.equal(sw.fetched.length, 4);
  await new Promise((r) => setTimeout(r, 0));
  assert.deepEqual(sw.told, []);
});

test("AT85: one of the pair offline or 5xx: both from this build's cache, nothing told", async () => {
  for (const other of [offline, () => response("error", { status: 530 }), () => response(null, { status: 0, type: "opaque" })]) {
    const sw = await buildA((path) => (path === "/moneykeep-capture.js" ? response("B glue") : other()));
    assert.equal((await fetchEvent(sw, GLUE)).body, `cached ${CACHE} /moneykeep-capture.js`);
    assert.equal((await fetchEvent(sw, WASM)).body, `cached ${CACHE} /moneykeep-capture_bg.wasm`);
    await new Promise((r) => setTimeout(r, 0));
    assert.deepEqual(sw.told, []);
  }
});

test("AT85: nothing cached for this build: the network's answers (or its failure)", async () => {
  const redirect = response(null, { status: 0, type: "opaqueredirect" });
  const sw = load((path) => (path === "/moneykeep-capture.js" ? response("glue") : redirect));
  assert.equal((await fetchEvent(sw, GLUE)).body, "glue");
  assert.equal(await fetchEvent(sw, WASM), redirect);
  const off = load(offline);
  await assert.rejects(fetchEvent(off, GLUE), TypeError);
});

// Revision 18: fake timers the test runs by hand.
function clock() {
  const pending = [];
  return {
    setTimeout(fn, ms) {
      const t = { fn, ms };
      pending.push(t);
      return t;
    },
    clearTimeout(t) {
      const i = pending.indexOf(t);
      if (i >= 0) pending.splice(i, 1);
    },
    pending,
    fire() {
      for (const t of pending.splice(0)) t.fn();
    },
  };
}

test("revision 18: a page load that gets no answer opens the cached app after 6 s", async () => {
  const c = clock();
  const sw = load(() => new Promise(() => {}), BUILD, { setTimeout: c.setTimeout, clearTimeout: c.clearTimeout });
  await install(sw);
  const answer = fetchEvent(sw, `${ORIGIN}/`, { mode: "navigate" });
  await Promise.resolve();
  assert.equal(c.pending.length, 1);
  assert.equal(c.pending[0].ms, 6000, "before the page's own 8 s");
  c.fire();
  assert.equal((await answer).body, `cached ${CACHE} /index.html`);
  // An answer in time clears the timer.
  const quick = load(() => response("network page"), BUILD, { setTimeout: c.setTimeout, clearTimeout: c.clearTimeout });
  await install(quick);
  assert.equal((await fetchEvent(quick, `${ORIGIN}/`, { mode: "navigate" })).body, "network page");
  assert.equal(c.pending.length, 0);
});

test("revision 18: the glue and module with no answer come from the cache, marked as such", async () => {
  const c = clock();
  class FakeHeaders {
    constructor(init) {
      this.map = new Map(init instanceof FakeHeaders ? init.map : Object.entries(init || {}));
    }
    set(k, v) {
      this.map.set(k, v);
    }
    get(k) {
      return this.map.has(k) ? this.map.get(k) : null;
    }
  }
  class FakeResponse {
    constructor(body, init) {
      this.body = body;
      this.status = init.status;
      this.headers = init.headers;
      this.ok = true;
    }
  }
  const sw = load(() => new Promise(() => {}), BUILD, {
    setTimeout: c.setTimeout,
    clearTimeout: c.clearTimeout,
    Headers: FakeHeaders,
    Response: FakeResponse,
  });
  await install(sw);
  for (const entries of sw.cached.values()) {
    for (const r of entries.values()) r.headers = new FakeHeaders({ "Content-Type": "application/wasm" });
  }
  const glue = fetchEvent(sw, `${ORIGIN}/moneykeep-capture.js`);
  const wasm = fetchEvent(sw, `${ORIGIN}/moneykeep-capture_bg.wasm`);
  await Promise.resolve();
  c.fire();
  const [g, w] = await Promise.all([glue, wasm]);
  assert.equal(g.body, `cached ${CACHE} /moneykeep-capture.js`);
  assert.equal(w.body, `cached ${CACHE} /moneykeep-capture_bg.wasm`);
  assert.equal(w.headers.get("X-MK-From-Cache"), "1");
  assert.equal(w.headers.get("Content-Type"), "application/wasm");
});
