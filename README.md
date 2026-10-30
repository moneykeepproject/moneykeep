# MoneyKeep

**Apps for Financial Management**

Personal and small-business accounting in pure Rust: registers, budgets and
investments for households, and invoices, bills, AR/AP and sales tax for small
businesses, on one double-entry ledger.

**Status:** Phases 0–1 done; Phase 2 in progress (import, rules, reconciliation and
the desktop app are in). Not yet ready for real books: back up anything you try it on.

MoneyKeep is an independent project and is not affiliated with or endorsed by any
other software vendor. See [NOTICE](NOTICE).

## Build

```sh
cargo run -p moneykeep-cli -- --help
cargo run -p moneykeep-cli -- init my.moneykeep
cargo run -p moneykeep-cli -- commands
cargo xtask ci
```

## Run the desktop app

```sh
cargo run --release -p moneykeep-app
```

The start screen creates a new book or opens an existing one. Drop a bank file
(`.ofx`, `.qfx`, `.qbo`, `.qif`, `.csv`) on the window, or use **Import…**, to review
and add transactions. Windows, macOS and Linux are supported; on Linux the app needs
a desktop session (X11 or Wayland) with OpenGL, and file dialogs use the XDG desktop
portal. Per-user settings (recent books, theme, density) are stored in the platform's
config directory, never inside a book.

## Import and export

Bank and broker files (`.ofx`, `.qfx`, `.qbo`, `.qif`, `.csv`, `.json`, `.xml`) are
always staged for review first; nothing reaches the books until you choose **Add to
books**, and every import can be undone. Imported text is cleaned on the way in:
control characters, bidirectional overrides and invisible characters are removed and
the row is marked "cleaned".

Definition files (`.mkdef`, TOML) share import layouts, rules, categories and
securities. They contain data only — nothing in them is ever run — and every install
is reviewed, audited and undoable.

Reports export as CSV. A text cell that starts with `=`, `+`, `-`, `@`, a tab or a
carriage return is written with a leading apostrophe (`'`) so spreadsheets show it as
text instead of running it as a formula; numbers and dates are written as they are
(a negative amount stays `-12.50`).

## Coming from the earlier name

The project was renamed MoneyKeep (see `docs/specs/branding.md`). Nothing has to be
converted by hand:

- Books keep their file format. Files with the earlier extension still open, and the
  start screen's tile menu offers **Rename file to .moneykeep**; new books are
  `.moneykeep`.
- On first start the app copies its settings (window, display, recent books, book
  icons) from the earlier settings folder, and moves saved connection secrets to the
  `MoneyKeep` entry of the operating system's credential store.
- Definition files with the earlier extension and format key still install; exports
  are `.mkdef`.
- Environment variables are now `MONEYKEEP_*`; the earlier names are still read when
  the new one is not set, with a deprecation note.
- Phone capture: the status light says "The capture server uses the old name — press
  Update server" until **Update server** moves the service, its install folder and
  its data folder to the new names. Cloudflare settings are unchanged, and the phone
  stays paired.
- **MCP and control-channel clients** configured with the earlier program name must
  be updated to run `moneykeep mcp <book>` (the CLI program is now `moneykeep`, from
  the `moneykeep-cli` package); the earlier program no longer exists.

## Contributing

Humans and AI agents: start with [`AGENTS.md`](AGENTS.md). The clean-room protocol in
[`docs/clean-room.md`](docs/clean-room.md) is mandatory.

## Licence

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state otherwise, any
contribution intentionally submitted for inclusion in the work by you, as defined in
the Apache-2.0 license, shall be dual licensed as above, without any additional terms
or conditions.
