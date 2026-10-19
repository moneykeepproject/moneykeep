# MoneyKeep

Personal and small-business accounting in pure Rust: registers, budgets and
investments for households, and invoices, bills, AR/AP and sales tax for small
businesses, on one double-entry ledger.

**Status:** Phases 0–1 done; Phase 2 in progress (import, rules, reconciliation and
the desktop app are in). Not yet ready for real books: back up anything you try it on.

MoneyKeep is an independent clean-room project. It is not affiliated with Intuit,
Quicken Inc. or the the template project Team. See [NOTICE](NOTICE).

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

## Contributing

Humans and AI agents: start with [`AGENTS.md`](AGENTS.md). The clean-room protocol in
[`docs/clean-room.md`](docs/clean-room.md) is mandatory.

## Licence

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state otherwise, any
contribution intentionally submitted for inclusion in the work by you, as defined in
the Apache-2.0 license, shall be dual licensed as above, without any additional terms
or conditions.
