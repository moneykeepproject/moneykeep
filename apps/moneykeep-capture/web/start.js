// Starts the MoneyKeep capture app. Trunk builds the wasm-bindgen module with
// unhashed file names (Trunk.toml: filehash = false); this file loads it so the page
// needs no inline script under its Content-Security-Policy (script-src 'self').
import init from "./moneykeep-capture.js";

init();
