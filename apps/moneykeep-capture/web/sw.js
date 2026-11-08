// MoneyKeep capture service worker (mobile-capture.md revisions 3, 6 and 14; W3C
// Service Workers). Caches the app shell so the app opens offline and its outbox
// keeps working; never caches the API: /api/ requests always go to the network.
// The shell is network-first (revision 6): page loads use the network's answer as
// it is, a redirect to Cloudflare Access's sign-in included, and fall back to the
// cached page only when the network fails or (revision 14) answers with status 500
// or higher — Cloudflare's own error page while the computer is off (530 for a
// tunnel that is down; 502–504, 520–527); a 4xx is shown as it is; other shell
// files refresh the cache
// from ok answers. On activation every other cache is deleted, including the
// caches of the app from before the rename (branding.md step 7).
const VERSION = "moneykeep-capture-v4";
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

function isApi(url) {
  return new URL(url, self.location.origin).pathname.startsWith("/api/");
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
  const path = new URL(request.url, self.location.origin).pathname;
  if (!SHELL.includes(path)) {
    return;
  }
  if (request.mode === "navigate") {
    event.respondWith(page(request));
  } else {
    event.respondWith(shellFile(request));
  }
});

// A page load: the network's answer as it is (an opaque redirect too, so the
// browser follows it to Access's sign-in, and a 4xx); the cached page when the
// network fails or answers with status 500 or higher (revision 14), or the
// network's answer when nothing is cached.
function page(request) {
  const cachedPage = () => caches.match("/index.html").then((hit) => hit || caches.match("/"));
  return fetch(request).then(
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

// Another shell file: network first; an ok answer (status 200, not opaque)
// replaces the cached copy; a failed fetch, a redirect or any other status uses the
// cached copy, or the network's answer when nothing is cached.
function shellFile(request) {
  return fetch(request).then(
    (res) => {
      if (res.ok && res.status === 200 && res.type !== "opaque" && res.type !== "opaqueredirect") {
        const copy = res.clone();
        return caches
          .open(VERSION)
          .then((cache) => cache.put(request, copy))
          .catch(() => {})
          .then(() => res);
      }
      return caches.match(request).then((hit) => hit || res);
    },
    (err) =>
      caches.match(request).then((hit) => {
        if (hit) return hit;
        throw err;
      }),
  );
}
