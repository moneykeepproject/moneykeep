// MoneyKeep capture service worker (mobile-capture.md revisions 3, 6, 14 and 15; W3C
// Service Workers). Caches the app shell so the app opens offline and its outbox
// keeps working; never caches the API: /api/ requests always go to the network.
// The shell is network-first (revision 6): page loads use the network's answer as
// it is, a redirect to Cloudflare Access's sign-in included, and fall back to the
// cached page only when the network fails or (revision 14) answers with status 500
// or higher — Cloudflare's own error page while the computer is off (530 for a
// tunnel that is down; 502–504, 520–527); a 4xx is shown as it is.
//
// Revision 15: one cache per build. The cache name carries the build's capture
// version, which the server writes into this file when it serves it (it replaces
// the placeholder below). A new build installs a new cache; activation deletes every
// other cache (other builds' `moneykeep-capture-*` caches and the caches of the app
// from before the rename, branding.md step 7). The JS glue and the wasm module of a
// build are served together: both from the network when both answer ok, else both
// from this build's cache — never one from the network and the other from a cache.
// When that happened because the network answered with a redirect (Access's
// sign-in), the page is told (a message with this build) so that, when it is of
// another build, it reloads once and the browser goes through the sign-in.
const PREFIX = "moneykeep-capture-";
const VERSION = "moneykeep-capture-__MK_CAPTURE_VERSION__";
const BUILD = VERSION.slice(PREFIX.length);
const CORE = ["/moneykeep-capture.js", "/moneykeep-capture_bg.wasm"];
const SHELL = [
  "/",
  "/index.html",
  "/start.js",
  "/shell.js",
  "/moneykeep-capture.js",
  "/moneykeep-capture_bg.wasm",
  "/manifest.webmanifest",
  "/icons/icon-192.png",
  "/icons/icon-512.png",
  "/icons/icon-512-maskable.png",
  "/icons/apple-touch-icon.png",
];
// A glue request and the module request that follows it share one network round.
const ROUND_MS = 30000;
// Revision 18: a page load or the glue and module that get no answer at all in this
// time count as a failed fetch (this build's cache is used), so a Wi-Fi address that
// doesn't answer opens the cached app instead of a blank screen. Shorter than the
// page's own 8 s, after which it says the computer can't be reached.
const NO_ANSWER_MS = 6000;

// `fetch`, failing when no answer comes within NO_ANSWER_MS (where timers exist).
function fetchOrSilent(input, init) {
  const answer = fetch(input, init);
  if (typeof setTimeout !== "function") return answer;
  return new Promise((resolve, reject) => {
    const t = setTimeout(() => reject(new TypeError("no answer")), NO_ANSWER_MS);
    answer.then(
      (res) => {
        clearTimeout(t);
        resolve(res);
      },
      (err) => {
        clearTimeout(t);
        reject(err);
      },
    );
  });
}

// Revision 18: a core file answered from this build's cache says so
// (`X-MK-From-Cache: 1`), so the loading screen goes straight to "Getting ready…".
function fromCache(hit) {
  if (!hit || typeof Response !== "function" || typeof Headers !== "function" || !hit.headers) {
    return hit;
  }
  try {
    const headers = new Headers(hit.headers);
    headers.set("X-MK-From-Cache", "1");
    return new Response(hit.body, { status: hit.status, statusText: hit.statusText, headers });
  } catch (_) {
    return hit;
  }
}

function pathOf(url) {
  return new URL(url, self.location.origin).pathname;
}

function isApi(url) {
  return pathOf(url).startsWith("/api/");
}

// This build's cached copy (never another build's cache).
function cached(path) {
  return caches.open(VERSION).then((cache) => cache.match(path));
}

// An answer usable as the shell file: status 200, not opaque, not a redirect.
function usable(res) {
  return (
    !!res &&
    res.ok &&
    res.status === 200 &&
    res.type !== "opaque" &&
    res.type !== "opaqueredirect" &&
    res.redirected !== true
  );
}

function isRedirect(res) {
  return (
    !!res &&
    (res.type === "opaqueredirect" || res.redirected === true || (res.status >= 300 && res.status < 400))
  );
}

self.addEventListener("install", (event) => {
  event.waitUntil(
    caches.open(VERSION).then((cache) => cache.addAll(SHELL)).then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== VERSION).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

self.addEventListener("fetch", (event) => {
  const request = event.request;
  // The API (and anything not a plain GET) goes to the network, uncached.
  if (request.method !== "GET" || isApi(request.url)) {
    return;
  }
  const path = pathOf(request.url);
  if (!SHELL.includes(path)) {
    return;
  }
  if (request.mode === "navigate") {
    event.respondWith(page(request));
  } else if (CORE.includes(path)) {
    event.respondWith(coreFile(event, path));
  } else {
    event.respondWith(shellFile(request, path));
  }
});

// A page load: the network's answer as it is (an opaque redirect too, so the
// browser follows it to Access's sign-in, and a 4xx); the cached page when the
// network fails or answers with status 500 or higher (revision 14), or the
// network's answer when nothing is cached.
function page(request) {
  const cachedPage = () => cached("/index.html").then((hit) => hit || cached("/"));
  return fetchOrSilent(request).then(
    (res) => {
      if (res.type !== "opaqueredirect" && res.status >= 500) {
        return cachedPage().then((hit) => hit || res);
      }
      return res;
    },
    (err) =>
      cachedPage().then((hit) => {
        if (hit) return hit;
        throw err;
      }),
  );
}

// The current network round for the glue and the module: both fetched at once
// (redirects not followed, so Access's sign-in shows as a redirect).
let round = null;

function newRound() {
  const fetchOne = (path) =>
    fetchOrSilent(new URL(path, self.location.origin).href, { redirect: "manual" }).then(
      (res) => ({ res }),
      (err) => ({ err }),
    );
  const answers = Promise.all(CORE.map(fetchOne)).then((list) => {
    const byPath = new Map(CORE.map((p, i) => [p, list[i]]));
    return {
      byPath,
      ok: list.every((a) => usable(a.res)),
      redirected: list.some((a) => isRedirect(a.res)),
    };
  });
  return { at: Date.now(), answered: new Set(), told: false, answers };
}

// The glue or the module (revision 15): from the network when both answered ok,
// else this build's cached copy (the page told to reload when a redirect was the
// reason); the network's answer only when this build has nothing cached.
function coreFile(event, path) {
  if (!round || round.answered.has(path) || Date.now() - round.at > ROUND_MS) {
    round = newRound();
  }
  const r = round;
  r.answered.add(path);
  return r.answers.then((a) => {
    const net = a.byPath.get(path);
    if (a.ok) return net.res;
    return cached(path).then((hit) => {
      if (hit) {
        if (a.redirected && !r.told) {
          r.told = true;
          tell(event.clientId);
        }
        return fromCache(hit);
      }
      if (net.res) return net.res;
      throw net.err;
    });
  });
}

// Tell the page its shell came from this build's cache because of a redirect.
function tell(clientId) {
  if (!clientId || !self.clients || typeof self.clients.get !== "function") return;
  Promise.resolve(self.clients.get(clientId))
    .then((client) => {
      if (client) client.postMessage({ type: "moneykeep-capture-shell", build: BUILD, reason: "redirect" });
    })
    .catch(() => {});
}

// Another shell file (start.js, shell.js, the manifest, the icons): network first;
// an ok answer (status 200, not opaque) replaces this build's cached copy; a failed
// fetch, a redirect or any other status uses the cached copy, or the network's
// answer when nothing is cached.
function shellFile(request, path) {
  return fetch(request).then(
    (res) => {
      if (usable(res)) {
        const copy = res.clone();
        return caches
          .open(VERSION)
          .then((cache) => cache.put(request, copy))
          .catch(() => {})
          .then(() => res);
      }
      return cached(path).then((hit) => hit || res);
    },
    (err) =>
      cached(path).then((hit) => {
        if (hit) return hit;
        throw err;
      }),
  );
}
