// Starts the MoneyKeep capture app. Trunk builds the wasm-bindgen module with
// unhashed file names (Trunk.toml: filehash = false); this file loads it so the page
// needs no inline script under its Content-Security-Policy (script-src 'self').
//
// Revision 3 (installable app): registers the service worker after load, and keeps
// the browser's install offer for the app's "Install app" button in
// `window.mcCapture`.
import init from "./moneykeep-capture.js";

const state = {
  installEvent: null,
  standalone:
    window.matchMedia("(display-mode: standalone)").matches || navigator.standalone === true,
  install() {
    const e = state.installEvent;
    if (!e) return false;
    state.installEvent = null;
    e.prompt();
    return true;
  },
};
window.mcCapture = state;

window.addEventListener("beforeinstallprompt", (e) => {
  e.preventDefault();
  state.installEvent = e;
});
window.addEventListener("appinstalled", () => {
  state.installEvent = null;
});
window.addEventListener("load", () => {
  if ("serviceWorker" in navigator) {
    navigator.serviceWorker.register("/sw.js", { scope: "/" }).catch(() => {});
  }
});

init();
