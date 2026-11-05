// mobile-capture.md revision 9, tests 61 and 66: the page fills the visible
// viewport (index.html's canvas rules and shell.js's resize helper), and the
// browser's install offer reaches the app at once. Runs web/shell.js with minimal
// fakes of the browser globals (Node 22 test runner, no packages).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

import {
  createCapture,
  fitCanvas,
  registerWorker,
  safeInsets,
  setup,
  viewportSize,
} from "../web/shell.js";

const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");

// A minimal event target.
function target(extra = {}) {
  const handlers = {};
  return {
    handlers,
    addEventListener(type, fn) {
      (handlers[type] ||= []).push(fn);
    },
    fire(type, ev = {}) {
      for (const fn of handlers[type] || []) fn(ev);
    },
    ...extra,
  };
}

// A fake ResizeObserver whose observations the test triggers.
function observers() {
  const made = [];
  class FakeObserver {
    constructor(cb) {
      this.cb = cb;
      this.observed = [];
      made.push(this);
    }
    observe(el) {
      this.observed.push(el);
    }
    // The canvas laid out at `width` × `height` CSS px.
    report(width, height) {
      this.cb([{ contentRect: { width, height } }], this);
    }
  }
  return { FakeObserver, made };
}

// A fake window: `inner` its inner size, `vv` its visualViewport (or null).
function fakeWindow({ inner = [412, 915], vv = null, insets = ["0px", "0px"], sw = true } = {}) {
  const vars = {};
  const registered = [];
  const { FakeObserver, made } = observers();
  const canvas = { id: "canvas" };
  const probe = { id: "mk-insets" };
  const doc = {
    documentElement: {
      style: {
        setProperty(name, value) {
          vars[name] = value;
        },
      },
    },
    getElementById(id) {
      return id === "canvas" ? canvas : id === "mk-insets" ? probe : null;
    },
  };
  const win = target({
    innerWidth: inner[0],
    innerHeight: inner[1],
    visualViewport: vv ? target(vv) : null,
    document: doc,
    ResizeObserver: FakeObserver,
    getComputedStyle(el) {
      assert.equal(el, probe);
      return { paddingTop: insets[0], paddingBottom: insets[1] };
    },
    matchMedia: () => ({ matches: false }),
    navigator: sw
      ? {
          serviceWorker: {
            register(url, opts) {
              registered.push([url, opts]);
              return Promise.resolve();
            },
          },
        }
      : {},
  });
  return { win, doc, canvas, vars, registered, observers: made };
}

test("AT61: index.html gives the canvas no outline or tap highlight and dynamic viewport size", () => {
  const style = html.slice(html.indexOf("<style>"), html.indexOf("</style>"));
  const canvasRule = style.slice(style.indexOf("canvas#canvas {"));
  assert.match(canvasRule, /outline:\s*none/);
  assert.match(canvasRule, /-webkit-tap-highlight-color:\s*transparent/);
  assert.match(style, /canvas#canvas:focus, canvas#canvas:focus-visible \{ outline: none; \}/);
  // Dynamic viewport units (with a fallback), and !important so the inline size
  // Slint writes cannot pin the canvas.
  assert.match(style, /height: var\(--mk-vh, 100dvh\) !important/);
  assert.match(style, /width: var\(--mk-vw, 100dvw\) !important/);
  assert.match(style, /height: var\(--mk-vh, 100%\) !important/);
  assert.match(style, /min-width: 0 !important; min-height: 0 !important/);
  assert.match(style, /overscroll-behavior: none/);
  assert.match(style, /overflow: hidden/);
  // The page background is the app's window background in both themes.
  assert.match(style, /background: #f4f2ef/);
  assert.match(style, /prefers-color-scheme: dark\)[^}]*background: #1f1d1b/);
  assert.match(html, /viewport-fit=cover/);
  assert.match(html, /env\(safe-area-inset-bottom/);
  assert.match(html, /<link data-trunk rel="copy-file" href="web\/shell.js">/);
});

test("AT61: the viewport's size goes to the canvas, and its CSS size to the app", () => {
  const { win, doc, canvas, vars, observers: obs } = fakeWindow({ insets: ["24px", "34px"] });
  const state = createCapture(win);
  fitCanvas(win, doc, canvas, state);
  assert.equal(vars["--mk-vw"], "412px");
  assert.equal(vars["--mk-vh"], "915px");
  assert.deepEqual(obs[0].observed, [canvas], "observes the canvas");
  const sizes = [];
  state.onResize((...a) => sizes.push(a));
  obs[0].report(412, 915);
  assert.deepEqual(sizes, [[412, 915, 24, 34]]);
  // The same size again changes nothing.
  obs[0].report(412, 915);
  assert.equal(sizes.length, 1);
  // Rotation: the window's resize sets the new size; the canvas's observer tells
  // the app.
  win.innerWidth = 915;
  win.innerHeight = 412;
  win.fire("resize");
  assert.equal(vars["--mk-vw"], "915px");
  assert.equal(vars["--mk-vh"], "412px");
  obs[0].report(915, 412);
  assert.deepEqual(sizes.at(-1), [915, 412, 24, 34]);
  // A late listener gets the last size at once.
  const late = [];
  state.onResize((...a) => late.push(a));
  assert.deepEqual(late, [[915, 412, 24, 34]]);
});

test("AT61: the on-screen keyboard (visualViewport) shrinks the canvas; pinch zoom does not", () => {
  const { win, doc, canvas, vars } = fakeWindow({
    inner: [390, 844],
    vv: { width: 390, height: 844, scale: 1 },
  });
  const state = createCapture(win);
  fitCanvas(win, doc, canvas, state);
  assert.equal(vars["--mk-vh"], "844px");
  win.visualViewport.height = 500;
  win.visualViewport.fire("resize");
  assert.equal(vars["--mk-vh"], "500px");
  // Zoomed in: the window's size, not the zoomed view's.
  win.visualViewport.scale = 2;
  win.visualViewport.width = 195;
  win.visualViewport.height = 250;
  win.visualViewport.fire("resize");
  assert.equal(vars["--mk-vw"], "390px");
  assert.equal(vars["--mk-vh"], "844px");
  assert.deepEqual(viewportSize({ innerWidth: 360.4, innerHeight: 640.6 }), {
    width: 360,
    height: 641,
  });
});

test("AT61: without ResizeObserver the viewport's size goes to the app directly", () => {
  const { win, doc, canvas } = fakeWindow({ inner: [360, 740] });
  win.ResizeObserver = undefined;
  const state = createCapture(win);
  const sizes = [];
  state.onResize((...a) => sizes.push(a));
  fitCanvas(win, doc, canvas, state);
  assert.deepEqual(sizes, [[360, 740, 0, 0]]);
});

test("safe-area insets read from the probe; missing probe or values give 0", () => {
  const { win, doc } = fakeWindow({ insets: ["47px", "34px"] });
  assert.deepEqual(safeInsets(win, doc), { top: 47, bottom: 34 });
  const bare = fakeWindow({ insets: ["", "auto"] });
  assert.deepEqual(safeInsets(bare.win, bare.doc), { top: 0, bottom: 0 });
  assert.deepEqual(safeInsets(win, { getElementById: () => null }), { top: 0, bottom: 0 });
});

test("AT66: an install offer arriving after start calls the app's callback once and is kept", () => {
  const { win } = fakeWindow();
  const state = setup(win);
  assert.equal(win.mkCapture, state, "window.mkCapture (renamed from mcCapture)");
  assert.equal(win.mcCapture, undefined);
  let calls = 0;
  state.listen(() => calls++);
  let prevented = false;
  let prompted = 0;
  const offer = {
    preventDefault() {
      prevented = true;
    },
    prompt() {
      prompted++;
    },
  };
  win.fire("beforeinstallprompt", offer);
  assert.equal(calls, 1, "the app is told once");
  assert.equal(state.installEvent, offer, "the offer is kept");
  assert.ok(prevented, "the browser's own banner is held back");
  // Install app: the offer is used once and the app redraws without it.
  assert.equal(state.install(), true);
  assert.equal(prompted, 1);
  assert.equal(state.installEvent, null);
  assert.equal(calls, 2);
  assert.equal(state.install(), false);
  // Installed: the app is told, and knows it runs installed.
  win.fire("beforeinstallprompt", offer);
  win.fire("appinstalled");
  assert.equal(state.installEvent, null);
  assert.equal(state.standalone, true);
  assert.equal(calls, 4);
});

test("AT66: an offer before the app listens is kept for its first draw", () => {
  const { win } = fakeWindow();
  const state = setup(win);
  const offer = { preventDefault() {}, prompt() {} };
  win.fire("beforeinstallprompt", offer);
  assert.equal(state.installEvent, offer);
  let calls = 0;
  state.listen(() => calls++);
  assert.equal(calls, 0);
});

test("the service worker is registered at once, not after load", () => {
  const { win, registered } = fakeWindow();
  setup(win);
  assert.deepEqual(registered, [["/sw.js", { scope: "/" }]]);
  assert.equal(win.handlers.load, undefined, "no load handler");
  const none = fakeWindow({ sw: false });
  assert.equal(registerWorker(none.win), false);
});
