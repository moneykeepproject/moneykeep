# Spec: MoneyKeep 0.1.12 — 2027 tax figures, 1099 corrections and honest feature switches

- **Area / module:** `mileage`, `1099`, module framework (`core`), docs
- **Spec writer:** Claude session 2026-12-31 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-12-31
- **Status:** reviewed — owner decisions O1–O4 recorded 2026-12-31 (below)

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Government | IRS Notice 2027-2 (https://www.irs.gov/pub/irs-drop/n-27-02.pdf) and news release IR-2026-155, 2026-12-28 | From 2027-01-01: business 76.5¢, medical and moving 22.5¢, charitable 14¢ per mile |
| 2 | Government | IRS Rev. Proc. 2026-35, §3.52 (https://www.irs.gov/pub/irs-drop/rp-26-35.pdf) | The section 6041(a) reporting threshold is $2,100 for payments made in 2027 |
| 3 | Government | IRS Instructions for Forms 1099-MISC and 1099-NEC, Rev. December 2026 (https://www.irs.gov/instructions/i1099mec) | For 2026 payments: $2,000 for MISC boxes 1, 3 and 6 and for NEC; $10 for royalties (box 2); **$600 for gross proceeds paid to an attorney (box 10)**. Nonemployee compensation is NEC **box 1a**. Not to be used for earlier years |
| 4 | Government | IRS Instructions for Forms 1099-MISC and 1099-NEC, Rev. April 2025 (https://www.irs.gov/pub/irs-prior/i1099mec--2025.pdf) | For 2025 payments: $600, including box 10; nonemployee compensation is NEC box 1 |
| 5 | Spec | `mileage.md`, `business-purchases.md`, `business-sales.md` Part A, `mobile-capture.md`, `ledger-audit-undo.md`, `upgrade-resilience-1.md` | Behaviour being changed |
| 6 | Existing code | MoneyKeep 0.1.11 (`d96180f`) | What is wrong today, below |
| 7 | Owner | Request, 2026-12-31 | A 0.1.12 with the mileage rates, the 1099 check, the feature switches and the doc fixes |
| 8 | Owner | Decisions, 2026-12-31 | O1–O4 below |

No target product was observed. Every name and amount in the tests is invented.

## Purpose

Keep the tax figures right as the year changes, and stop offering features that aren't
there. What is wrong in 0.1.11:

- **Mileage:** the newest built-in rates start 2026-07-01, so a 2027 trip is valued at the
  2026 rate with no warning.
- **1099, box 10:** the built-in threshold for gross proceeds paid to an attorney is
  2,000.00 for 2026. It is 600.00. An attorney paid from 600.00 to 1,999.99 is not flagged,
  so a form due in early 2027 could be missed.
- **1099, 2027:** the 2027 threshold is 2,000.00 instead of 2,100.00.
- **1099-NEC box:** the report says box 1; for 2026 payments the form calls it 1a.
- **Features:** Settings offers five features with nothing behind them.

## Scope and order of work

| Part | What | Why this order |
|---|---|---|
| A | 1099 thresholds and box | Affects forms due in early 2027 |
| B | 2027 mileage rates | Applies to trips from 2027-01-01 |
| C | Planned features marked as planned | |
| D | Docs, version and release notes | |

Parts are independent and can be committed one at a time.

**No migration, and no change to the book's format.** Every published figure is kept in
the program, not written to books. A migration would make older programs that read
MoneyKeep books, such as an installed Form1099Keep, refuse them in the middle of 1099
season. Next year's figures are then one more entry in each table.

## Owner decisions (2026-12-31)

| # | Question | Decision |
|---|---|---|
| O1 | Do new IRS rates apply by themselves, or after a click? | By themselves. A row the user made for the same kind and date always wins |
| O2 | Are saved trips re-valued by themselves? | No. MoneyKeep says how many differ and offers Re-apply rates, as `mileage.md` requires |
| O3 | Does a threshold the user edited for 2026 carry into 2027? | No, once MoneyKeep has a published 2027 figure. Until now it carried forward |
| O4 | How are unbuilt features shown? | They stay in the Features list, marked **Planned** |

## Part A — 1099 thresholds and box

### Published amounts

| Form and box | Up to 2025 | 2026 | 2027 |
|---|---|---|---|
| NEC; MISC boxes 1, 3 and 6 | 600.00 | 2,000.00 | 2,100.00 |
| MISC box 2 (royalties) | 10.00 | 10.00 | 10.00 |
| MISC box 10 (gross proceeds to an attorney) | 600.00 | **600.00** | 600.00 |

A year after the last published one uses the last published amounts.

Sources 3 and 4 give box 10 for 2025 and 2026. For 2027 it stays at 600.00 because the
2027 increase is to the section 6041(a) amount, and box 10 is reported under section
6045(f). Check it against the 2027 instructions when they are published.

### Which amount applies

For a year and a form or box:

1. The **published year** is the latest year, not after the asked year, in which that box's
   published amount changed: 2027 or 2026 for NEC and boxes 1, 3 and 6. Boxes 2 and 10
   have never changed, so they have none.
2. The user's own amount is used when there is one for the asked year, or for an earlier
   year that is not before the published year. The latest such year wins.
3. Otherwise the published amount is used.

So a rent threshold of 1,500.00 entered for 2026 applies to 2026. For 2027 it is 2,100.00
until the user enters one for 2027, which then carries into 2028 while MoneyKeep has no
published 2028 amount. This replaces the "Later years copy the latest year" rule of
`business-purchases.md`.

### Amounts saved by the old editor

**Save thresholds** in 0.1.11 stores all six amounts, including those the user didn't
touch. A book where any 2026 threshold was edited may therefore hold 2,000.00 for box 10
as if the user had chosen it. MoneyKeep can't tell, so it must not change it silently, and
must not hide it:

- In **Purchases → 1099 → Thresholds**, an amount that differs from the published one
  shows "IRS amount: 600.00" beside it with a **Use IRS amount** button. The button fills
  the field; nothing is stored until **Save thresholds**.
- When any amount in use is **higher** than the published one, a warning stands above the
  vendor list, because forms could be missed: "The threshold for MISC Box 10 Gross proceeds
  to an attorney is 2,000.00; the IRS amount for 2026 is 600.00. Check it below." There is
  one line per box.
- **Save thresholds** stores only amounts that differ from what would apply without that
  year's own row. An empty year is removed. Other years are left as they are.

### The box

`report.1099` gives NEC as box `1a` for 2026 and later, and `1` for 2025 and earlier. The
screen, the Reports table and the CSV show the same value.

### The report

`report.1099` gains:

- `published_thresholds`: the published amounts for the year, with the same keys as
  `thresholds`.
- `published_year`: the year those amounts were published for (2025 for 2025 and earlier).

The note becomes: "MoneyKeep keeps records only; it does not file 1099 forms." When the
year is after the last published one, it continues: "The IRS amounts for 2028 are not in
this version; 2027's are used. Check them before you file."

## Part B — 2027 mileage rates

### Published rates

| From | Business | Medical | Moving | Charity |
|---|---|---|---|---|
| 2027-01-01 | 76.5 | 22.5 | 22.5 | 14.0 |

- These four are **built-in rates**, held in the program. The rates for 2025 and 2026 stay
  as they are: rows stored in each book.
- The **rate table** is the stored rows plus every built-in rate whose kind and start date
  no stored row has. The rule for a trip's rate doesn't change: the row of its kind with
  the latest start on or before the trip's date.
- There is one place that builds this table, and everything that needs a rate uses it: the
  trip form, saving a trip, Re-apply rates, the lists sent to phones, and trips collected
  from phones.
- The first lists sent to phones after the update include the 2027 rates, with no change
  to the book needed. Their format does not change.

### Changing a built-in rate

- `mileage_rate.list` gives each row `built_in` (true or false). Built-in rows have fixed
  ids that can't be mistaken for stored ones.
- In Settings → Mileage → Rates, a built-in row shows "IRS rate" and **Edit**, with no
  **Delete**.
- `mileage_rate.set` for a built-in row's id, or with no id for the same kind and date,
  stores a row with the user's amount. That row replaces the built-in one, and the change
  is audited and undoable. With a built-in id, a different kind or start date is refused:
  "To use another date, add a rate."
- `mileage_rate.delete` of a built-in row is refused: "This rate comes with MoneyKeep.
  Change its amount instead." Deleting the user's row for that kind and date brings the
  built-in rate back.
- The note under the table becomes: "Standard mileage rates are announced by the IRS
  (irs.gov). MoneyKeep includes the rates known when this version was made and does not
  download new ones. If a newer rate is announced, add it with the date it starts."

### Trips already saved for 2027

A trip dated 2027 and saved before the update holds the old rate. Trips keep their stored
rate until the user re-applies.

- New read-only command `mileage.rate_check`: counts trips that are not personal, are dated
  on or after the first built-in rate's start, and whose stored rate differs from the rate
  table. It returns `trips`, `from`, `to` (the first and last such dates, or null) and
  `difference` (what Re-apply rates would report for that period).
- When `trips` is not 0, the Mileage screen shows "3 trips were saved with a different
  standard rate than the one for their date." with **Re-apply rates…**, which opens the
  existing dialog filled in with `from` and `to`. Nothing changes before the user applies.
- Trips dated before 2027-01-01 are never counted, so a user who changed older rates on
  purpose isn't asked about them.

## Part C — Planned features

- Each module in the catalog says whether it is **available**. Not available:
  `progress-invoicing`, `sales-orders`, `recurring-invoices`, `inventory` and `time`.
- `module.list` still returns every module, and gains `available`.
- `module.enable` of an unavailable module that is off is refused: "Inventory is
  planned and not available yet." No setting is written. If it is already on, the command
  does what it did before.
- `module.disable` works for every module.
- **Settings → Features** keeps every module in the list, in the same order. An
  unavailable one shows a **Planned** badge beside its name and its description, and:
  - when it is off, its switch is disabled and can't be turned on. Its accessible name says
    so: "Inventory, planned, not available yet". The badge is text, so the state never
    depends on colour alone.
  - when it is already on in the book, the switch works, with "Not available yet. You can
    turn this off." under it. Once off, the switch is disabled like the others.
- The line at the top of the page gains: "Features marked Planned are not available yet."
- Books are not changed on opening. An unavailable module that is on stays on until the
  user turns it off; so progress invoicing still blocks turning off estimates, and the user
  can see why and clear it.
- Undo and redo restore the earlier state, including for these modules.
- An available module never requires an unavailable one. A test keeps this true.
- `multi-currency` stays available, since it allows accounts and transactions in other
  currencies. Its description becomes "Accounts and transactions in other currencies;
  exchange rates are not available yet".
- The change that builds one of these features marks it available, which removes the badge.

## Part D — Docs, version and release notes

- **Version** 0.1.12 in `Cargo.toml` and `Cargo.lock`, `README.md`, `known-limits.md` and
  the release tests in `xtask/src/release.rs`.
- **`docs/release-notes/0.1.12.md`** leads with the box 10 correction: "If you paid an
  attorney from $600 to $1,999.99 in gross proceeds in 2026, open Purchases → 1099 again:
  MoneyKeep did not flag them before." Then the 2027 figures, the box 1a label and the
  Planned badges. It says "Nothing in your book changes".
- **`parity-checklist.md`**
  - The mileage line: the phone and capture server are done, not pending.
  - The 1099 line names the 2026 and 2027 amounts.
- **`ROADMAP.md`**: phase 3 says 3c is done, except applying wash-sale adjustments to cost
  basis.
- **`mileage.md`**, **`business-purchases.md`** and **`business-sales.md`** (Part A): a dated
  revision note pointing here, with the rate table and threshold text corrected.
- **`dashboards.md`**: check the "not yet built" follow-ups against the code and remove the
  ones that are built; icons appear to be.
- **Spec status:** a spec still marked "draft" whose feature the parity checklist shows as
  done becomes "implemented". `general-ledger.md` changes only after the owner has
  answered the readings in its build report; its Part E stays unbuilt. `TEMPLATE.md` is not
  changed.

## Ledger effect

None. No transaction is posted or changed. Re-apply rates behaves as in `mileage.md`: a
posted reimbursement keeps the amount in the books.

## Settings

| Key | Change |
|---|---|
| `1099.thresholds` | Same format. Which year's amount applies changes (Part A) |

No new settings.

## Commands

| Command | Mutates | Change |
|---|---|---|
| `report.1099` | no | New amounts; `box` is `1a` from 2026; `published_thresholds`, `published_year`; note |
| `mileage_rate.list` | no | Built-in rows; `built_in` |
| `mileage_rate.set` | yes | Accepts a built-in row's id |
| `mileage_rate.delete` | yes | Refuses a built-in row |
| `mileage.rate_check` | no | New |
| `module.list` | no | `available` |
| `module.enable` | yes | Refuses an unavailable module |

They reach the CLI and, where the owner has allowed AI access, `keep-mcp` as before.

## Edge cases

- The user already entered 2027 rates by hand: theirs are used and the built-in ones are
  not listed. If they entered only business, the other three are built in.
- The user has a rate starting 2026-12-15: it applies to 2026-12-31, and the built-in rate
  from 2027-01-01.
- A trip dated 2028 uses the 2027 rate until a newer one exists.
- A reimbursable trip with its own reimbursement rate keeps it.
- A book opened in 0.1.11 after 0.1.12 opens normally and shows the old figures. A row
  stored by editing a built-in rate is an ordinary row there.
- A vendor paid exactly the threshold is flagged ("at least").
- The user's box 10 amount is lower than 600.00: it is used, and there is no warning above
  the list, only the IRS amount beside the field.
- A module is on in the book but unknown to the program: as today.

## Acceptance tests

**1099.** Vendors: Example Law LLP (MISC, box 10), Sample Design (NEC), Sample Realty (MISC,
box 1). Payments by check.

TF1. Published amounts for 2025, 2026, 2027 and 2028 equal the table for all six keys (2028
     as 2027).
TF2. Example Law LLP paid 650.00 in 2026: flagged, box 10, threshold 600.00. Paid 599.99:
     not flagged. Paid 600.00: flagged.
TF3. Sample Design paid 2,050.00: flagged for 2026, not for 2027. Paid 2,100.00 in 2027:
     flagged.
TF4. NEC box is `1` for 2025 and `1a` for 2026 and 2027, in the report and its CSV.
TF5. Rents 1,500.00 entered for 2026: 1,500.00 for 2026 and 2,100.00 for 2027. Then 1,800.00
     entered for 2027: 1,800.00 for 2027 and 2028, and still 1,500.00 for 2026.
     (`at10_misc_rents_below_threshold` expects 1,500.00 for 2027; that line changes.)
TF6. A book holding all six amounts for 2026 with box 10 at 2,000.00: the threshold in use
     is 2,000.00, the warning names box 10 and 600.00, Example Law LLP paid 650.00 is not
     flagged. Use IRS amount alone changes nothing in the book. After Save thresholds the
     stored 2026 row has no box 10 amount, the warning is gone and the vendor is flagged.
     One undo restores the row.
TF7. Changing only rents and saving stores only rents for that year.
TF8. The 2028 report's note says that 2027's amounts are used; the 2027 note doesn't.

**Mileage.** One vehicle.

TF9. A new book lists 16 rates: the 12 stored ones, and four with `built_in` true.
     (`mileage_shipped_rate_table` changes.) A book last opened by 0.1.11 lists the same,
     its schema version is unchanged, and opening it writes no audit entry.
TF10. 100 business miles on 2026-12-31 are 76.00, on 2027-01-01 76.50. 100 medical miles on
      2027-01-01 are 22.50; 100 charity miles 14.00.
TF11. A stored business rate of 80.0 from 2027-01-01 is used and business isn't listed as
      built in; medical, moving and charity are.
TF12. Editing the built-in business rate to 70.0 stores one row; a 2027 trip uses 70.0. Undo
      brings 76.5 back. Deleting that row also does. Deleting a built-in row is refused, and
      so is editing it with another date.
TF13. Two trips of 100 miles on 2027-01-02, business and medical, stored at 76.0 and 23.5
      (inserted as 0.1.11 would have saved them), and one on 2026-08-01 with a changed rate:
      `mileage.rate_check` gives 2 trips, from and to 2027-01-02, difference −0.50. Reading
      it changes nothing. After Re-apply rates for that period it gives 0 and the message is
      gone.
TF14. The lists for phones contain the 2027 rates for a book not changed since 0.1.11. A
      trip from a phone dated 2027-01-01 is saved at 76.5.

**Features.**

TF15. `module.list` marks exactly the five modules unavailable. Enabling each is refused and
      writes no setting and no audit entry.
TF16. Settings → Features in a new book shows all five with the Planned badge and a disabled
      switch; clicking one, or pressing Space on it, changes nothing. No other feature has
      the badge. In a book with progress-invoicing on, its switch works and the message
      shows; turning off estimates is still refused; after turning progress-invoicing off
      its switch is disabled and estimates can be turned off. Undo turns
      progress-invoicing on again.
TF17. No available module requires an unavailable one, and no chart preset turns one on.
TF18. Every enabled module's own commands and settings work as in 0.1.11.

**All.** `cargo xtask ci` passes, including `standalone`. The text-size, narrow-window and
accessibility checks of these screens pass, with screenshots in light and dark of the 1099
page with its warning, the Rates table, and Features.

## Notes for the implementer

- Tests that turn on an unavailable module need another example or a setting written
  directly: in `phase0.rs`, `audit_spec.rs`, `app_desktop.rs` (Progress invoicing) and
  `keep-mcp/tests/mcp_rev2.rs` (`time`, chosen because it changes no tools).
- Keep the published thresholds in one table and the built-in rates in another, each entry
  naming its IRS source, so the yearly update is small.
- MoneyKeep's commands are used by other Keep apps. Check that the standalone build still
  passes, and tell the owner if a copied crate's public items change.

## Not in this release

- Memorised transactions, recurring invoices and the general ledger's saved views: each
  needs its own spec.
- Downloading rates or thresholds from the internet.
- Form1099Keep: its 2026 amounts are already right (600 for box 10, box 1a), but its 2027
  amounts are 2026's with a warning. That is a change in its own repository.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
