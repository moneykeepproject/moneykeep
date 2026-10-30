// MoneyKeep capture service worker (mobile-capture.md revision 3; W3C Service
// Workers). Caches the app shell so the app opens offline and its outbox keeps
// working; never caches the API: /api/ requests always go to the network. On
// activation every other cache is deleted, including the caches of the app from
// before the rename (branding.md step 7).
const VERSION = "moneykeep-capture-v2";
const SHELL = [
  "/",
  "/index.html",
  "/start.js",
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
  // The shell: cache first, the network when it is missing.
  event.respondWith(caches.match(request).then((hit) => hit || fetch(request)));
});
