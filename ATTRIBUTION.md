# Attribution

Third-party assets bundled in this repository (fonts, icons, images, sample data).
Every entry needs: file path, origin, licence, and the clean-room provenance check.

| Path | Origin | Licence | Provenance checked |
|---|---|---|---|
| `LICENSE-APACHE` | Standard Apache License 2.0 text | Apache-2.0 | n/a (licence text) |

| Fonts bundled by the `epaint_default_fonts` crate (Hack, Ubuntu-Light, Noto Emoji), pulled in by egui | egui project, via crates.io | OFL-1.1 and Ubuntu Font Licence 1.0 (crate: `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0`) | n/a (general-purpose fonts, not from any target product); allowed by a crate-scoped exception in `deny.toml`, owner decision 2026-10-19 |

The font licences allow bundling with software; modified fonts must be renamed.
MoneyKeep does not modify them. Icons are to be drawn in code or made
for the project, never taken from any target product.
