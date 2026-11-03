# Attribution

Third-party assets bundled in this repository (fonts, icons, images, sample data).
Every entry needs: file path, origin, licence, and the clean-room provenance check.

| Path | Origin | Licence | Provenance checked |
|---|---|---|---|
| `LICENSE-APACHE` | Standard Apache License 2.0 text | Apache-2.0 | n/a (licence text) |

| The Slint crate family (`slint`, `slint-build`, `slint-macros`, `i-slint-*`) | SixtyFPS GmbH, via crates.io | `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`; MoneyKeep uses it under the Slint Royalty-free License 2.0 | n/a (a general-purpose UI toolkit, not from any target product); allowed by a crate-scoped exception in `deny.toml`, owner decision 2026-11-02. Attribution: the AboutSlint widget in About MoneyKeep (licence §2(a)) |
| `crates/mk-views/ui/icons/*.svg` | MoneyKeep's own drawings, made for the project (ui-slint.md revision 2) | MIT OR Apache-2.0 (MoneyKeep's own) | Drawn from scratch in one line style; not taken from any target product or icon set |
| Inter font, embedded by `i-slint-common` in the phone app's wasm build | The Inter project (Rasmus Andersson), shipped inside Slint | SIL Open Font License 1.1 (inside a Slint crate) | n/a (a general-purpose font, not from any target product); listed under Third-party licences in About MoneyKeep |

The font licence allows bundling with software; modified fonts must be renamed.
MoneyKeep does not modify it. The desktop app uses the fonts installed on the
computer and bundles none. Icons are to be drawn in code or made
for the project, never taken from any target product.
