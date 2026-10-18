# MoneyKeep

Personal and small-business accounting in pure Rust: registers, budgets and
investments for households, and invoices, bills, AR/AP and sales tax for small
businesses, on one double-entry ledger.

**Status:** Phase 0 (scaffold). Nothing here is usable for real books yet.

MoneyKeep is an independent clean-room project. It is not affiliated with Intuit,
Quicken Inc. or the the template project Team. See [NOTICE](NOTICE).

## Build

```sh
cargo run -p moneykeep-cli -- --help
cargo run -p moneykeep-cli -- init my.moneykeep
cargo run -p moneykeep-cli -- commands
cargo xtask ci
```

## Contributing

Humans and AI agents: start with [`AGENTS.md`](AGENTS.md). The clean-room protocol in
[`docs/clean-room.md`](docs/clean-room.md) is mandatory.

## Licence

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state otherwise, any
contribution intentionally submitted for inclusion in the work by you, as defined in
the Apache-2.0 license, shall be dual licensed as above, without any additional terms
or conditions.
