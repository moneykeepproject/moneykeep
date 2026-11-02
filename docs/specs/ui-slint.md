# Spec: Move the user interface to Slint (owner request 2026-11-02)

- **Area / module:** front ends — desktop app (`mk-ui`, `moneykeep-app`) and phone app
  (`moneykeep-capture`)
- **Spec writer:** Claude session 2026-11-02 (spec-writer role)
- **Date:** 2026-11-02
- **Status:** draft

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Owner request | 2026-11-02: change the UI toolkit to Slint for a modern look. Owner decisions: Slint **Royalty-free License 2.0**; both the desktop and the phone app move; the switch happens **all at once** (one release replaces the old UI); **Fluent** style | |
| 2 | Library docs | Slint documentation (language, Rust API, styles incl. `fluent`/`fluent-dark`, accessibility properties, `Path`, images incl. SVG, web/wasm support, testing backend `i-slint-backend-testing`) — https://docs.slint.dev | The testing backend is preliminary and does not follow semver: pin it with `=x.y.z` |
| 3 | Licence | Slint LICENSE.md (GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0) and LicenseRef-Slint-Royalty-free-2.0 §2 (attribution: show the `AboutSlint` widget in an About screen reachable from the top-level menu, or the attribution badge on the public download page), §3 (no embedded systems), no stand-alone redistribution of Slint, no applications that expose Slint's APIs | MoneyKeep's own code stays MIT OR Apache-2.0 |
| 4 | Specs | `app-desktop.md` (all revisions), `dashboards.md`, `expenses.md`, `mobile-capture.md`, `branding.md` and every spec that defines a screen | They remain the behaviour reference |

## Principle

This is a **toolkit change, not a behaviour change**. Every screen, field, button,
message, keyboard shortcut, accessible name and acceptance test in the existing specs
keeps its meaning. Where a spec names an egui mechanism (immediate-mode panels, the
egui test harness), read it as the equivalent Slint mechanism. Business logic stays in
the command registry; the UI still talks to books only through registry commands.

## Licence and attribution

- Slint is used under the **Royalty-free License 2.0** (owner decision). `deny.toml`
  gets an owner-approved exception allowing `LicenseRef-Slint-Royalty-free-2.0` for
  the `slint` crate family only (`slint`, `slint-build`, `i-slint-*`), with a comment
  naming the decision date; the general allowlist is unchanged.
- **About MoneyKeep** dialog (new), reachable from the top bar (a small "i" icon button
  after Close book, and the start screen's footer link "About"): app name, tag line
  "Apps for Financial Management", version and build, MoneyKeep's licence (MIT OR
  Apache-2.0), a "Third-party licences" list, and Slint's **`AboutSlint`** widget
  (licence §2(a)). The phone app shows the same in its menu's **About** screen.
- NOTICE and ATTRIBUTION record the Slint licence choice. MoneyKeep never exposes
  Slint's API to scripts or plugins.

## Desktop app

- `mk-ui` is rebuilt on Slint: `.slint` files for the views and components (compiled
  with `slint-build`), Rust code for state and command calls. The `Backend` trait,
  config handling and the app shell keep their roles; `moneykeep-app` creates the
  Slint window instead of an eframe window.
- **Style:** Slint's `fluent` style, following the operating system's light/dark
  setting, with MoneyKeep's accent colour (the existing theme's accent) and the
  existing number formatting. The visual rules of `app-desktop.md` (layout rules,
  focus ring, amounts right-aligned, no clipping at the supported text sizes) apply.
- **Text size and fonts** (revision 7): text size maps to the window scale factor
  (saved per user as before); interface and number fonts chosen from installed fonts
  map to Slint's default font family and a number-font property.
- **Icons:** the painted icons become SVG documents (MoneyKeep's own drawings, same
  shapes) shown with Slint `Image`; the app icon stays generated in code.
- **Charts:** drawn with Slint `Path` elements or rendered by Rust into images; same
  data and labels as now.
- **Window state** (size, position, panel widths) persists as before.
- **Accessibility:** every interactive element sets `accessible-role`,
  `accessible-label` (the same names the egui version used, so the specs' accessible
  names hold), and value/checked/selected where relevant.
- **Performance:** registers use virtualised lists (`ListView`) so 100,000 rows scroll
  smoothly (revision 2c requirement).

## Phone app

- `moneykeep-capture` is rebuilt on Slint's web (wasm) target with the same screens
  (Pair, Home tiles, form, Outbox, Sent, About), offline outbox, IndexedDB storage,
  file inputs for camera and photos (through web-sys, as now), PWA manifest, service
  worker and CSP (revisions 2–5). The CSP must still need no `unsafe-eval` beyond
  `wasm-unsafe-eval`.

## Tests

- UI acceptance tests are ported from the egui test harness to Slint's testing
  backend (pinned exact version): find elements by accessible label, invoke actions,
  check values. Every existing UI acceptance test keeps an equivalent (same AT number)
  unless the test only checked an egui implementation detail — those are listed in the
  implementer's report with the reason.
- Layout checks that measured rectangles (text sizes, no clipping) use element
  geometry from the testing backend; screenshot-based checks, where needed, use
  Slint's software renderer.
- `cargo xtask ci` stays the gate; the wasm build step remains (skipped with a clear
  message where the target can't be installed).

## Delivery

All at once (owner decision): the work happens on a branch; the desktop and phone
apps switch together in one update, and the egui code and dependencies are removed in
that same update. `egui`, `eframe`, `egui_kittest` and their licence exceptions (the
egui default fonts) are removed from `deny.toml` when no longer used.

## Acceptance tests (new)

1. `cargo deny` passes with the Slint exception limited to the Slint crates.
2. The About dialog shows name, tag line, version, licence and the AboutSlint widget,
   and is reachable from the top bar and the start screen.
3. The app follows light/dark from the operating system and uses the Fluent style.
4. No egui crate remains in `Cargo.lock`.
5. The phone app builds for wasm32 (where the target is available) and its logic
   tests pass natively.
6. Every previously numbered UI acceptance test has a Slint counterpart or a listed
   reason.
