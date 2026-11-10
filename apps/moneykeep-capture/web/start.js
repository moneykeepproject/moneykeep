// Starts the MoneyKeep capture app. Trunk builds the wasm-bindgen module with
// unhashed file names (Trunk.toml: filehash = false); this file loads it so the page
// needs no inline script under its Content-Security-Policy (script-src 'self').
//
// shell.js (mobile-capture.md revisions 3, 9 and 15) first sets up `window.mkCapture`
// (the browser's install offer and the app's redraw and resize hooks), registers
// the service worker at once, and keeps the canvas the size of the visible
// viewport; then the app starts on the canvas. If the module fails to start, the
// page shows a short message with a Reload button instead of a blank screen.
// The module is imported here (not with a static import) so a glue file that cannot
// be loaded shows that message too.
//
// Revision 18: shell.js downloads the program (showing its progress on the loading
// card) and hands its bytes to the glue's loader; without them the glue fetches it
// itself.
import { setup, startApp } from "./shell.js";

setup(window);
startApp(window, (program) =>
  import("./moneykeep-capture.js").then((glue) =>
    glue.default(program ? { module_or_path: program } : undefined),
  ),
);
