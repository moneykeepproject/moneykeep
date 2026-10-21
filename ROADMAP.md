# Roadmap

| Phase | Scope | Status |
|---|---|---|
| 0 | Scaffold: workspace, clean-room setup, CI, layering, SQLite + migrations, command registry, CLI skeleton | Done (2026-10-18) |
| 1 | Ledger core: accounts, transactions, splits, invariants, audit log, reversal undo, MCP server | Done (2026-10-18; specs in `docs/specs/ledger-*.md`, `mcp-server.md`) |
| 2 | Personal parity: register UI (egui), OFX/QFX/QIF/CSV import, rules, reconciliation, scheduled transactions, budgets, reports, watched-folder import, encryption at rest | In progress: 2a (import, rules, reconciliation, watched folder), 2b (scheduled transactions, budgets, reports and their screens), 2c (register commands, desktop app) and 2d (encryption at rest: password-protected books; 2026-10-19) done |
| 2e | Display customisation: saved text size with a Settings control, interface and number fonts from installed system fonts, Settings sections | Done (2026-10-19; spec: `app-desktop.md` revision 7) |
| 3 | Investments: securities, lots, cost basis, corporate actions, gains, performance | Done: 3a done (2026-10-20; securities, prices, actions, lots and cost basis, holdings, realized gains, investment income and their screens; specs `investments-core.md`, `app-desktop.md` revision 10); 3b done (2026-10-20; investment import: OFX `INVSTMTRS`, CSV/JSON/XML broker profiles, built-in Schwab profiles; specs `import-investments.md` revisions 1–2, `app-desktop.md` revision 11); 3c in progress (performance MWR/TWR, wash-sale flags with Form 8949 code W amounts, mergers, spin-offs, symbol changes, cash in lieu; spec `investments-advanced.md`) |
| 3d | MoneyKeep Definition files (`.mcdef`, TOML) for sharing import layouts, rules, categories and securities; input-safety hardening (text cleaning, CSV formula-injection protection, fuzzing, denied-crate check) | Done (2026-10-20; definition files with inspect/install/list/uninstall/export/validate and provenance; input-safety R1–R7: bounded parsers with fuzzing and an adversarial corpus, text cleaning at staging, proposal re-check at commit, CSV formula-injection prefix, CLI filter, MCP data notes, denied-crate check, migration v8; Settings → Definitions screens; specs `definition-files.md`, `input-safety.md`, `app-desktop.md` revision 12) |
| 4 | Business parity: module framework + Settings page, customers, vendors, items, estimates, invoices, bills, AR/AP, sales tax, classes/locations/funds, IIF | In progress: 4a done (module settings, customers, items, sales tax, invoices with PDF, payments, deposits, credit memos, estimates, A/R aging, balance sheet; spec `business-sales.md`); 4b done (vendors, bills, bill payments and checks, vendor credits, A/P aging, purchase orders, 1099 tracking with 2026 thresholds; spec `business-purchases.md`); 4c done (classes, locations, funds with releases, P&L by dimension, nonprofit statements, customer statements and late fees, document templates with safe logos, IIF import/export, migration v11, and their screens; specs `business-dimensions.md`, `app-desktop.md` revision 16) |
| 5 | Connectivity: `mc-connect` provider trait, SimpleFIN, brokerage APIs, optional aggregator plugin, processor payouts | Planned |
| 6 | Multi-user server and web (wasm) build | Planned |
| 7 | Migration importers (ISO 20022 camt.053/052, SWIFT MT940/942 from public descriptions), further fuzzing and hardening | Planned |

Out of scope: browser automation or scraping of bank websites; native QDF/QBW file
reading; payroll tax filing (deferred).

The full plan lives in the project's planning document.
