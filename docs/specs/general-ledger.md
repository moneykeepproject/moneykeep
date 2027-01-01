# Spec: General ledger, trial balance screen and report drill-through

- **Area / module:** reports (`core`)
- **Spec writer:** Claude session 2026-12-30 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-12-30
- **Status:** implemented (Parts A–D, in 0.1.11); Part E is not built and needs its own revision

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Textbook | OpenStax, *Principles of Accounting, Volume 1* — https://open.umn.edu/opentextbooks/textbooks/principles-of-accounting-volume-1-financial-accounting | General ledger, trial balance, debit and credit columns, closing income and expenses to retained earnings (concepts) |
| 2 | Spec | `ledger-accounts.md`, `ledger-transactions.md`, `ledger-balances.md`, `ledger-register.md` | Sign convention, register order, voided transactions, `report.trial_balance` |
| 3 | Spec | `reports.md`, `business-sales.md` (balance sheet), `business-dimensions.md`, `projects.md` | Common report rules, fiscal year, retained earnings, tags |
| 4 | Spec | `chart-presets.md` | The `retained_earnings` role; PDF export of a report |
| 5 | Spec | `input-safety.md` R6 | CSV formula-injection rule |
| 6 | Owner | Request, 2026-12-30 | A general ledger, with filtered views of it instead of separate custom ledgers |

No target product was observed. Names, layout and wording are MoneyKeep's own.

## Purpose

See every account's activity for a period in one place, with opening and closing
balances; give a bookkeeper, treasurer, reviewer or tax preparer one file that shows
the whole book; and get from any figure on a financial statement to the entries behind
it.

MoneyKeep already keeps a double-entry ledger. This spec adds ways to read it. It adds
no second set of books: nothing here can hold an entry of its own.

## Scope and order of work

| Step | Part | What |
|---|---|---|
| 1 | A | Trial balance on the Reports screen |
| 2 | B, C | `report.general_ledger`, its screen, CSV and PDF |
| 3 | D | Click from Profit and loss, Balance sheet and Trial balance to the general ledger |
| Later | E | Saved views (outline only; needs its own revision before it is built) |

Each step can be shipped alone. No migration is needed for steps 1 to 3.

## Rules for all parts

- The common rules of `reports.md` apply: dates and presets, posted transactions only,
  exact sums, amounts as strings.
- **Amounts are split `value`s** in the book's base currency, as on the balance sheet, so
  a security account counts at cost. Splits of transactions in another currency are left
  out, and their number is returned as `foreign_currency_splits_excluded`, as the balance
  sheet does.
- **Debit and credit.** A positive value is a debit and a negative one a credit, shown
  without its sign. A row has one or the other. A zero value (such as a stock split that
  only changes shares) gives a row with neither.
- **Balances** are display-signed (`ledger-accounts.md`).
- **Fiscal year.** It starts on `book.fiscal_year_start`, worked out as the balance sheet
  does. Below, *year start of D* is the first day of the fiscal year containing D.

## The year-end carry

Income and expense accounts start each fiscal year at zero, and earlier years' net
income belongs to retained earnings. MoneyKeep posts no closing entries, so reports work
this out. The general ledger and trial balance use the balance sheet's rule:

- An income or expense account's balance on day D counts its splits from the year start
  of D through D.
- **Retained earnings** on day D is the net income of all splits in income and expense
  accounts before the year start of D. It is added to the account holding the
  `retained_earnings` role when that is a non-placeholder equity account; otherwise it is
  a computed line named "Retained earnings", with no account, last among equity.
- Closing entries a user has posted by hand need no special case: they already bring the
  accounts to zero, so nothing is left to carry.

## Part A — Trial balance

`report.trial_balance` keeps its arguments and result. It gains one optional argument,
`by_fiscal_year` (default false). Left out or false, the result is exactly today's. When
true, the result also has `fiscal`:

- `fiscal_year_start`; `rows`: `account` (null for a computed line), `code`, `full_name`,
  `type`, `debit`, `credit`, `computed`; `total_debit`, `total_credit`;
  `foreign_currency_splits_excluded`.
- One row per account whose balance on `as_of` is not zero, with the year-end carry
  applied, in the order of `account.list`. A net debit goes in the debit column and a net
  credit in the credit column.
- `total_debit` = `total_credit`. A difference is a defect and is an error, as today.
- `as_of` left out means today when `by_fiscal_year` is true.

**Screen.** Reports gains **Trial balance**, directly after Balance sheet, always listed.
Controls: As of, Export CSV…. Columns: Number (left out when no account has one),
Account, Debit, Credit; a bold totals row. `report.export` accepts `trial_balance` and
exports this fiscal form.

## Part B — `report.general_ledger` (non-mutating)

### Arguments

| Argument | Meaning |
|---|---|
| dates | `from`, `to`, `preset`, `today` as in `reports.md` |
| `accounts` | List of account refs; default every account |
| `include_children` | Default true: each listed account brings its descendants |
| `payee` | Text found anywhere in the payee, ignoring case |
| `class`, `location`, `project` | A record, with those under it, or `unset` for splits without one |
| `fund` | A fund; splits without a fund belong to General, as in Profit and loss |
| `include_inactive` | Default false: leave out accounts with a zero opening balance and no rows |
| `detail` | `summary` (default): no rows. `full`: with rows |
| `offset`, `limit` | For `full`: rows counted across all accounts; limit default 500, max 5000 |

A tag argument whose module is off is refused with the usual module-disabled error.

### Result

- `from`, `to`, `filters` (what was applied), `partial` (true when any filter, `accounts`
  included, is set), `total_rows`, `total_debit`, `total_credit`,
  `foreign_currency_splits_excluded`.
- `accounts`, in the order of `account.list`; accounts with sub-accounts show only their
  own splits. Each has: `account`, `code`, `full_name`, `type`, `computed`,
  `opening_balance`, `total_debit`, `total_credit`, `closing_balance`, `net_change`
  (the period's entries without carry rows, display-signed), `row_count`, and with
  `full`, `rows`.
- Each row:

  | Field | Meaning |
  |---|---|
  | `kind` | `entry` or `carry` |
  | `txn`, `split` | As in `account.register`; null for a carry row |
  | `date`, `number`, `payee`, `memo`, `other` | As in `account.register` |
  | `debit`, `credit` | One set, the other null (both null for a zero value) |
  | `balance` | Balance after the row |
  | `class`, `location`, `fund`, `project` | Names, for modules that are on |

### Rules

- **Opening balance** is the balance on the day before `from`, but with the year start
  taken from `from` itself. So a report starting on the first day of a fiscal year opens
  income and expense accounts at zero and retained earnings with all earlier net income.
- **Rows** are in register order.
- **Carry rows.** For each fiscal year start S with `from` < S ≤ `to`, every income and
  expense account with a balance at that point gets one carry row dated S, before S's
  entries, that brings it to zero. Retained earnings gets one row dated S for the net of
  them all. Carry rows are computed: they are not in the book, can't be opened, and have
  the memo "Year-end carry to retained earnings".
- For every account, opening balance plus the rows' changes equals closing balance.
- With no filter: `total_debit` = `total_credit`, and every closing balance equals the
  balance sheet at `to` (or, for income and expenses, the fiscal year to date). A
  difference in the totals is an error, never hidden.
- **Filters choose splits first;** every rule above then works on the chosen splits only,
  opening balances and carries included. A filtered ledger's totals need not be equal, and
  its balances are those of the matching entries, not of the accounts.
- With `accounts` set, the retained earnings line appears only when the account holding
  the role is among them.
- **Paging:** summary figures always cover the whole period. `summary`
  returns every account; a page of `full` returns only the accounts with rows on it. Each
  row's `balance` is the same whatever the page.

### Speed

In a release build, a book with 100,000 splits answers `summary`, or one 500-row page of
`full`, in under one second on a laptop. The check runs as the register's does, outside
debug CI.

## Part C — General ledger screen and export

**Reports → General ledger**, directly after Trial balance, always listed (`core`).
Default period: Year to date.

- **Controls:** period; **Accounts** (All, or a chosen list); **Payee**; one picker for
  each tag module that is on; **Show accounts with no activity**; **Export CSV…**;
  **Export PDF…**; **Clear filters** (shown when a filter is set).
- **List:** one line per account: number, name, opening balance, debits, credits, closing
  balance. All start closed. Opening an account loads its rows below it, 500 at a time,
  with **Show more**. **Open all** and **Close all** sit above the list; Open all pages
  the same way.
- **Rows:** date, number, payee, memo, other account ("Split (n)" for several), debit,
  credit, balance. Pressing an entry row opens that account's register with the
  transaction selected; Back returns to the report with the same accounts open and the
  same place in the list. Carry rows use the secondary text style and can't be pressed.
- **Filtered:** while `partial`, a line above the list says: "Filtered: balances and
  totals cover only the entries shown."
- **Foreign currency:** when any were left out, a line says "N entries in other
  currencies are not included."
- **No rows:** "No entries for these choices."
- Keyboard, screen-reader, text-size and narrow-window rules are those of the other
  Reports tables. Account lines are buttons that say whether they are open or closed.

### Export

`report.export` accepts `general_ledger` with `csv` and `pdf`. Exports always hold every
row, whatever `detail`, `offset` and `limit` say.

- **CSV columns:** Type, Account number, Account, Date, Number, Payee, Memo, Other
  account, Debit, Credit, Balance, then Class, Location, Fund, Project for modules that
  are on. Type is `Opening`, `Entry`, `Carry` or `Closing`; a spreadsheet user can keep
  only `Entry`. A last row, Type `Total`, has the two totals. The CSV rules of
  `reports.md` and `input-safety.md` R6 apply.
- **PDF:** heading with book name, report name, period and any filters; each account with
  its opening balance, rows, totals and closing balance; the account name repeated at the
  top of a page it continues on; page numbers. The safety rules for invoice PDFs apply
  (`business-sales.md`). More than 10,000 rows is refused: "This ledger has N entries,
  too many for a PDF. Choose a shorter period or fewer accounts, or export CSV."
- File names: `general-ledger-<from>-to-<to>.csv` and `.pdf`.

## Part D — From a statement to its entries

An amount that can be pressed looks and behaves like the rows that already open
transactions on Spending. Pressing opens the General ledger with these choices and the
matching accounts open; Back returns to the statement as it was.

| From | Opens the general ledger with |
|---|---|
| Profit and loss, an account's amount | That account and the report's period; for a month, quarter or year column, that column's dates; for a class, location, fund or project column, that record ("Not set" → `unset`). A record's column doesn't include records under it, so the match is exact |
| Balance sheet, an account's balance | That account with its sub-accounts, from the year start through the as-of date |
| Balance sheet, computed Retained earnings | Every account, from the year start through the as-of date, scrolled to that line |
| Balance sheet, computed Net income | Opens Profit and loss, from the year start through the as-of date |
| Trial balance, an account's row | That account alone, from the year start through the as-of date |

- **The figures must agree.** For Profit and loss, the pressed amount equals the sum of
  `net_change` over the accounts shown. For the others it equals the sum of the closing
  balances (for the computed Retained earnings line, that line's own), shown with the
  statement's sign.
- With Profit and loss at "All levels", a row covers that account alone
  (`include_children` false). At "Top-level only" it covers the account and those under
  it that belong to the same section, so cost-of-goods accounts under an expense heading
  are sent only from the Cost of goods sold section.
- To match a column exactly, `class`, `location` and `project` also accept
  `{id, exact: true}`, which leaves out the records under it.
- Totals and headings can't be pressed. Statements by fund and the nonprofit statements
  are not included in this step: their figures involve releases, not only tagged entries.
- The transaction lists that open from Spending, Income & expenses and Payees stay as
  they are.

## Part E — Saved views (outline, not to be built from this revision)

A saved view is a named set of the General ledger's choices, such as "Building fund
2026". It is stored in the book, audited and undoable, as dashboards are. It holds choices
only, never entries or amounts, so it always shows the current book. This replaces the
idea of a separate custom ledger. The revision that adds it settles: relative and fixed
periods, what happens when an account or tag it names is deleted, dashboard shortcuts,
and sharing through definition files.

## Ledger effect

None. Every command here is read-only and writes no audit entry.

## Commands

| Command | Mutates | Change |
|---|---|---|
| `report.trial_balance` | no | New optional argument `by_fiscal_year` |
| `report.general_ledger` | no | New |
| `report.export` | no | Accepts `trial_balance` (CSV) and `general_ledger` (CSV, PDF) |

They reach the CLI and, where the owner has allowed AI access, `keep-mcp` as the other
report commands do. No new permission group.

## Settings

Reads `book.fiscal_year_start`. Adds none.

## Edge cases

- Empty book: no accounts, zero totals, no error.
- A period in the future or before the first entry: opening and closing balances are
  equal; accounts with a balance are still listed.
- A transaction with two splits in one account gives two rows.
- Archived accounts with a balance or rows are listed. Placeholder accounts hold no
  splits, so are never listed, but may be named in `accounts` to bring their descendants.
- Voided transactions never appear. A reversal appears as its own entry.
- Changing `book.fiscal_year_start` changes past reports, as it does the balance sheet.
- A period covering several fiscal years has carry rows at each year start.

## Acceptance tests

Book (USD, fiscal year from 01-01): 1000 Checking (bank), 2100 Card (credit card), 3200
Retained Earnings (holds the role), 3900 Opening Balances, 4000 Sales (income), 6000
Supplies and 6100 Rent (expense).

| Date | Entry |
|---|---|
| 2025-01-05 | Opening balance: Checking 1,000.00 from Opening Balances |
| 2025-06-10 | Sale 700.00 into Checking |
| 2025-09-15 | Rent 400.00 from Checking |
| 2026-02-03 | Sale 900.00 into Checking |
| 2026-03-10 | Supplies 120.00 on Card |
| 2026-03-20 | Split from Checking 350.00: Rent 300.00, Supplies 50.00 |
| 2026-03-25 | Supplies 999.00 from Checking, **voided** |
| 2026-04-02 | Supplies refund 20.00 to Card |
| 2026-04-15 | Card payment 100.00 from Checking |

GL1. Trial balance by fiscal year at 2026-12-31: debits Checking 1,750.00, Supplies
     150.00, Rent 300.00; credits Retained Earnings 300.00, Opening Balances 1,000.00,
     Sales 900.00; both totals 2,200.00. Card is not listed.
GL2. `report.trial_balance` without the new argument returns the same as before this spec.
GL3. General ledger for 2026:

     | Account | Opening | Debits | Credits | Closing |
     |---|---|---|---|---|
     | Checking | 1,300.00 | 900.00 | 450.00 | 1,750.00 |
     | Card | 0.00 | 120.00 | 120.00 | 0.00 |
     | Retained Earnings | 300.00 | 0.00 | 0.00 | 300.00 |
     | Opening Balances | 1,000.00 | 0.00 | 0.00 | 1,000.00 |
     | Sales | 0.00 | 0.00 | 900.00 | 900.00 |
     | Supplies | 0.00 | 170.00 | 20.00 | 150.00 |
     | Rent | 0.00 | 300.00 | 0.00 | 300.00 |

     Both totals are 1,490.00. The voided entry is absent.
GL4. General ledger 2025-07-01 to 2026-03-31: Sales opens at 700.00, has a carry row dated
     2026-01-01 with debit 700.00, and closes at 900.00; Rent opens at 0.00, has debit
     400.00, carry credit 400.00, debit 300.00, and closes at 300.00; Retained Earnings has
     one carry row, credit 300.00, and closes at 300.00; Checking opens at 1,700.00 and
     closes at 1,850.00. Both totals are 2,470.00.
GL5. As GL3 in a book with no account holding the role: a computed line "Retained
     earnings", 300.00, last among equity, replaces the account; totals are unchanged.
GL6. As GL4 with hand-posted closing entries dated 2025-12-31 (Sales debit 700.00, Rent
     credit 400.00, Retained Earnings credit 300.00): no carry rows, and the same closing
     balances.
GL7. With a fiscal year from 07-01, the ledger for 2026-01-01 to 2026-03-31 opens Rent at
     400.00, Sales at 0.00 and Retained Earnings at 700.00.
GL8. Supplies split of 2026-03-10 tagged class Shop; class Shop for 2026: only Supplies,
     debit 120.00, credit 0.00, closing 120.00; `partial` is true; no error.
GL9. `accounts` a placeholder brings its descendants; with `include_children` false it
     brings nothing. A tag argument with its module off is refused.
GL10. The Supplies rows for 2026 have balances 120.00, 170.00, 150.00; `full` with
      `offset` and `limit` returns any one of them with the same balance.
GL11. Property test: for random valid books, fiscal year starts and periods, the unfiltered
      ledger's totals are equal, each account's opening balance plus changes equals its
      closing balance, and closing balances equal the balance sheet's at `to`.
GL12. CSV of GL3: header as above; Checking has one Opening row, three Entry rows
      in register order and one Closing row; a payee of `=1+1` is written `'=1+1`; the
      Total row has 1490.00 twice; lines end in CRLF.
GL13. The PDF of GL3 passes the invoice PDF safety test and contains "Retained Earnings"
      and "1,490.00". A ledger of 10,001 rows is refused as a PDF and exported as CSV.
GL14. Profit and loss 2026 by month, pressing Supplies in March: the general ledger opens on
      Supplies for 2026-03-01 to 2026-03-31 with two entries and `net_change` 170.00.
GL15. Balance sheet 2026-12-31, pressing Checking: the ledger opens 2026-01-01 to
      2026-12-31 with closing balance 1,750.00; Back returns to the balance sheet with its
      date unchanged.
GL16. Profit and loss at "Top-level only", with a cost-of-goods account under an expense
      heading: the amounts pressed in the two sections open ledgers that each match.
GL17. Pressing an entry row opens the register with that transaction selected; Back returns
      with the same accounts open. A carry row does nothing.
GL18. Text-size, narrow-window and accessibility checks of the other Reports tables pass for
      both new screens.
GL19. The speed rule of Part B holds for a generated book with 100,000 splits.

## Notes for the implementer

- Update when each step ships: `docs/parity-checklist.md` (the "P&L, balance sheet, trial
  balance, general ledger" line), `ROADMAP.md`, the release notes and `known-limits.md`.
- The balance sheet, trial balance and general ledger must share one implementation of the
  year-end carry, so they can't disagree.

## Revision 2 (2027-01-01) — owner approval

The owner approved the implementer's readings of 2026-12-30:

- `accounts` chooses which accounts show; payee and tags choose the splits. So Retained
  Earnings shown alone still has its full balance, as Part D needs.
- The trial balance CSV always has an "Account number" column.
- Opening and Closing rows in the CSV have only a balance, so Debit and Credit add up to the
  Total row.
- Splits without a fund show "General".
- The computed retained earnings line isn't shown when accounts are chosen.
- Zero amounts on Profit and loss can't be pressed.
- In a narrow window the ledger table scrolls sideways.
- The release notes for this work are in 0.1.11.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
