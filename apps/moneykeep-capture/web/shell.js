// The page side of the MoneyKeep capture app, kept apart from start.js (which loads
// the wasm module) so Node can test it with fake browser globals
// (tests-js/shell.test.mjs). mobile-capture.md revisions 3, 9 and 15.
//
// - `window.mkCapture`: the browser's install offer for the app's "Install app"
//   button, and the hooks the app registers: `listen(fn)` (called when the offer
//   arrives or goes, so the app redraws at once) and `onResize(fn)` (called with
//   the canvas's CSS size and the safe-area insets whenever they change).
// - The canvas fills the visible viewport: the size goes into the CSS variables
//   `--mk-vw` / `--mk-vh` that index.html's canvas rule uses (with !important, so
//   a size Slint writes into the canvas's inline style cannot pin it), at load and
//   on every viewport change (window resize, rotation, the address bar, the
//   on-screen keyboard through `visualViewport`).
// - The service worker is registered at once (not after `load`), so the browser
//   can make its install offer sooner on a first visit.
// - Revision 15: the page knows its build (index.html's `moneykeep-capture-version`
//   meta tag, which the server fills in). When the service worker says it answered
//   the app from its cache of another build because the network answered with a
//   redirect (Cloudflare Access's sign-in), the page reloads once, so the browser
//   goes through the sign-in instead of showing a blank screen.
// - `startApp`: starts the app; when the module fails to start, a short message with
//   a Reload button instead of a blank screen.

/** The visible viewport's CSS size: `visualViewport` when not pinch-zoomed (it
 * shrinks for the on-screen keyboard), else the window's inner size. */
export function viewportSize(win) {
  const vv = win.visualViewport;
  if (vv && vv.width > 0 && vv.height > 0 && Math.abs((vv.scale || 1) - 1) < 0.01) {
    return { width: Math.round(vv.width), height: Math.round(vv.height) };
  }
  return { width: Math.round(win.innerWidth), height: Math.round(win.innerHeight) };
}

/** The safe-area insets (CSS `env(safe-area-inset-*)`) in CSS pixels, read from a
 * probe element whose padding is set to them in index.html (`#mk-insets`). */
export function safeInsets(win, doc) {
  const probe = doc.getElementById("mk-insets");
  if (!probe || !win.getComputedStyle) return { top: 0, bottom: 0 };
  const cs = win.getComputedStyle(probe);
  const px = (v) => {
    const n = parseFloat(v);
    return Number.isFinite(n) && n > 0 ? n : 0;
  };
  return { top: px(cs.paddingTop), bottom: px(cs.paddingBottom) };
}

/** The install offer and the app's hooks (`window.mkCapture`). */
export function createCapture(win) {
  const state = {
    installEvent: null,
    standalone:
      (win.matchMedia ? win.matchMedia("(display-mode: standalone)").matches : false) ||
      (win.navigator && win.navigator.standalone === true),
    listener: null,
    resizer: null,
    size: null,
    install() {
      const e = state.installEvent;
      if (!e) return false;
      state.installEvent = null;
      e.prompt();
      state.changed();
      return true;
    },
    // The app's redraw: called whenever the offer arrives or goes.
    listen(fn) {
      state.listener = typeof fn === "function" ? fn : null;
    },
    changed() {
      if (state.listener) state.listener();
    },
    // The app's resize: called with (width, height, insetTop, insetBottom) in CSS
    // pixels; at once with the last size when one is known.
    onResize(fn) {
      state.resizer = typeof fn === "function" ? fn : null;
      if (state.resizer && state.size) {
        const s = state.size;
        state.resizer(s.width, s.height, s.top, s.bottom);
      }
    },
    resized(width, height, top, bottom) {
      const s = state.size;
      if (s && s.width === width && s.height === height && s.top === top && s.bottom === bottom) {
        return;
      }
      state.size = { width, height, top, bottom };
      if (state.resizer) state.resizer(width, height, top, bottom);
    },
  };
  win.addEventListener("beforeinstallprompt", (e) => {
    e.preventDefault();
    state.installEvent = e;
    state.changed();
  });
  win.addEventListener("appinstalled", () => {
    state.installEvent = null;
    state.standalone = true;
    state.changed();
  });
  return state;
}

/** Keep the canvas the size of the visible viewport and tell the app its size.
 * Returns the function that applies the current size (called once here). */
export function fitCanvas(win, doc, canvas, state) {
  const root = doc.documentElement;
  const report = (width, height) => {
    const ins = safeInsets(win, doc);
    state.resized(width, height, ins.top, ins.bottom);
  };
  const apply = () => {
    const { width, height } = viewportSize(win);
    if (width <= 0 || height <= 0) return;
    root.style.setProperty("--mk-vw", `${width}px`);
    root.style.setProperty("--mk-vh", `${height}px`);
    // Where ResizeObserver is missing, report the viewport's size directly.
    if (!observer) report(width, height);
  };
  // The canvas's own CSS size, as laid out, whenever it changes.
  const observer =
    typeof win.ResizeObserver === "function"
      ? new win.ResizeObserver((entries) => {
          const r = entries[entries.length - 1].contentRect;
          if (r.width > 0 && r.height > 0) report(Math.round(r.width), Math.round(r.height));
        })
      : null;
  if (observer && canvas) observer.observe(canvas);
  win.addEventListener("resize", apply);
  win.addEventListener("orientationchange", apply);
  if (win.visualViewport) win.visualViewport.addEventListener("resize", apply);
  apply();
  return apply;
}

/** Register the service worker now (scope /). */
export function registerWorker(win) {
  const sw = win.navigator && win.navigator.serviceWorker;
  if (!sw) return false;
  sw.register("/sw.js", { scope: "/" }).catch(() => {});
  return true;
}

/** The page's build: index.html's `<meta name="moneykeep-capture-version">`, or
 * null when it has none. */
export function pageBuild(doc) {
  const meta = doc && doc.querySelector ? doc.querySelector('meta[name="moneykeep-capture-version"]') : null;
  const v = meta && typeof meta.getAttribute === "function" ? meta.getAttribute("content") : null;
  return v ? v : null;
}

const RELOADED_KEY = "moneykeep-capture-reloaded";

/** Revision 15: a message from the service worker that it served the app from its
 * cache of build `build` because the network answered with a redirect. Reloads the
 * page (a navigation, so the browser goes through the sign-in) when that build is
 * not the page's, once for each pair of builds. Returns whether it reloaded. */
export function onWorkerMessage(win, data) {
  if (!data || data.type !== "moneykeep-capture-shell" || data.reason !== "redirect") return false;
  const mine = pageBuild(win.document);
  if (!mine || typeof data.build !== "string" || data.build === mine) return false;
  const pair = `${data.build}>${mine}`;
  let store = null;
  try {
    store = win.sessionStorage || null;
    if (store && store.getItem(RELOADED_KEY) === pair) return false;
    if (store) store.setItem(RELOADED_KEY, pair);
  } catch (_) {
    // Without session storage the reload still happens once per page load.
    if (win.__mkCaptureReloaded === pair) return false;
  }
  win.__mkCaptureReloaded = pair;
  win.location.reload();
  return true;
}

/** Listen to the service worker's messages. */
export function watchWorker(win) {
  const sw = win.navigator && win.navigator.serviceWorker;
  if (!sw || typeof sw.addEventListener !== "function") return false;
  sw.addEventListener("message", (e) => onWorkerMessage(win, e && e.data));
  return true;
}

/** Everything start.js does before it loads the app. */
export function setup(win) {
  const doc = win.document;
  const state = createCapture(win);
  win.mkCapture = state;
  watchWorker(win);
  registerWorker(win);
  fitCanvas(win, doc, doc.getElementById("canvas"), state);
  return state;
}

/** The message shown when the app's module fails to start (revision 15). */
export const START_FAILED =
  "MoneyKeep couldn't start. Close the app and open it again while your computer is on.";

// Slint's web event loop (winit) leaves the app's start with this exception once
// the app runs; it is not a failure.
function isControlFlow(err) {
  const text = err && typeof err === "object" ? String(err.message || "") : String(err || "");
  return text.includes("Using exceptions for control flow");
}

/** Show START_FAILED and a Reload button over the canvas. */
export function showStartFailure(win) {
  const doc = win.document;
  if (doc.getElementById("mk-start-failed")) return doc.getElementById("mk-start-failed");
  const dark = win.matchMedia ? win.matchMedia("(prefers-color-scheme: dark)").matches : false;
  const box = doc.createElement("div");
  box.id = "mk-start-failed";
  box.setAttribute("role", "alert");
  Object.assign(box.style, {
    position: "fixed",
    inset: "0",
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    justifyContent: "center",
    gap: "20px",
    padding: "24px",
    boxSizing: "border-box",
    textAlign: "center",
    font: "17px/1.4 system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif",
    background: dark ? "#1f1d1b" : "#f4f2ef",
    color: dark ? "#f4f2ef" : "#1f1d1b",
  });
  const text = doc.createElement("p");
  text.style.margin = "0";
  text.style.maxWidth = "320px";
  text.textContent = START_FAILED;
  const button = doc.createElement("button");
  button.type = "button";
  button.textContent = "Reload";
  Object.assign(button.style, {
    font: "inherit",
    fontWeight: "600",
    minHeight: "44px",
    padding: "0 28px",
    border: "0",
    borderRadius: "8px",
    background: "#1f6f5c",
    color: "#ffffff",
  });
  button.addEventListener("click", () => win.location.reload());
  box.appendChild(text);
  box.appendChild(button);
  doc.body.appendChild(box);
  return box;
}

/** Start the app with `init` (the wasm-bindgen module's loader). A failure to
 * start (fetching, compiling or instantiating the module, or its start function
 * throwing) shows START_FAILED with Reload. Resolves to whether it started. */
export function startApp(win, init) {
  let started;
  try {
    started = Promise.resolve(init());
  } catch (err) {
    started = Promise.reject(err);
  }
  return started.then(
    () => true,
    (err) => {
      if (isControlFlow(err)) return true;
      showStartFailure(win);
      return false;
    },
  );
}
