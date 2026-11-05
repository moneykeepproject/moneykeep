// Starts the MoneyKeep capture app. Trunk builds the wasm-bindgen module with
// unhashed file names (Trunk.toml: filehash = false); this file loads it so the page
// needs no inline script under its Content-Security-Policy (script-src 'self').
//
// shell.js (mobile-capture.md revisions 3 and 9) first sets up `window.mkCapture`
// (the browser's install offer and the app's redraw and resize hooks), registers
// the service worker at once, and keeps the canvas the size of the visible
// viewport; then the app starts on the canvas.
import init from "./moneykeep-capture.js";
import { setup } from "./shell.js";

setup(window);
init();
