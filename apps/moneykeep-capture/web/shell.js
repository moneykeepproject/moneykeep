// The page side of the MoneyKeep capture app, kept apart from start.js (which loads
// the wasm module) so Node can test it with fake browser globals
// (tests-js/shell.test.mjs). mobile-capture.md revisions 3 and 9.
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

/** Everything start.js does before it loads the app. */
export function setup(win) {
  const doc = win.document;
  const state = createCapture(win);
  win.mkCapture = state;
  registerWorker(win);
  fitCanvas(win, doc, doc.getElementById("canvas"), state);
  return state;
}
