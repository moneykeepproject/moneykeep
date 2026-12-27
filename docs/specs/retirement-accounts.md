# Spec: Retirement accounts in the tax figures

- **Area / module:** reports (`core`) and `investments`
- **Spec writer:** Claude session 2026-12-26 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-12-26
- **Status:** draft
- **Amends:** `chart-presets.md` (`report.tax_summary`, seed), `investments-core.md`
  (`report.realized_gains`, `report.investment_income`), `investments-advanced.md` §2 (wash
  sales), `opening-balances.md` (the `retirement` field). Where they differ, this spec wins.

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Government | IRS Publication 590-B, *Distributions from Individual Retirement Arrangements* — https://www.irs.gov/pub/irs-prior/p590b--2024.pdf | "Generally, amounts in your IRA (including earnings and gains) aren't taxed until distributed." Total distributions go on Form 1040 line 4a and the taxable part on 4b. Rollovers and qualified charitable distributions are among the exceptions. Tax may be withheld from a distribution |
| 2 | Government | IRS Publication 550, *Investment Income and Expenses* — https://www.irs.gov/pub/irs-pdf/p550.pdf | Wash sales, including a replacement bought in an IRA (already used by `investments-advanced.md`) |
| 3 | Spec | `chart-presets.md`, `investments-core.md`, `investments-advanced.md`, `investments-options-bonds-crypto.md`, `opening-balances.md`, `reports.md` | Existing behaviour |
| 4 | Owner | Decision 2026-12-26: fix this first, then the CD changes | |
| 5 | Observation | MoneyKeep's own code, 2026-12-26 | The `retirement` field is read only by the opening balance wizard; no report uses it |

No target product was observed. This is record-keeping, not tax advice.

## Purpose

Interest, dividends and gains inside an IRA or similar account are not taxed as they
are earned; money taken out may be. Today MoneyKeep adds them to the taxable figures.
This spec keeps them out, shows what was left out, and lists money taken out so that a
possibly taxable withdrawal is never missed. Holdings and net worth do not change.

## Terms

- **Retirement account:** an account of subtype `brokerage` with `retirement` on, together
  with its security child accounts. The field has no effect on any other subtype. Its
  current value applies to every period; there is no start date.
- **Taxable investment account:** any other `brokerage` account.
- **Investment income and fee accounts:** the accounts holding the roles
  `inv_dividends`, `inv_interest`, `inv_realized` and `inv_fees`, plus every income or
  expense account that a non-voided investment action in the book has posted to.

## Behaviour

### 1. What is left out

A split in an income or expense account is **left out** of the tax figures when either
rule applies:

1. **Investment actions.** Its transaction was recorded by an investment action for a
   retirement account. All the action's income and expense splits are left out,
   whichever account they post to. For `inv.transfer_lots` the account is the one the
   lots leave. For a corporate action affecting several accounts, each account's part
   follows that account.
2. **Ordinary transactions** (typed in the register, or from a bank-style feed). The
   split is in an investment income or fee account, and every asset, liability and
   equity split of the transaction is in a retirement account.

Everything else counts as before. In particular:

- A paycheck split between Checking and a 401(k) keeps all its wages and taxes in the
  figures: neither rule applies.
- Tax withheld from a withdrawal, posted to an expense account, still counts under that
  account's tax line.
- An ordinary transaction that puts money into a retirement account from an income
  account that is not an investment income account (an employer match, a wage deposit,
  Uncategorized Income) still counts, and is listed under "Still counted" (§2).

Leaving out never changes a transaction. For every income and expense account:
amount shown + amount left out = the account's total for the period.

### 2. `report.tax_summary`

- **Activity** and **Not tagged** amounts exclude left-out splits. An account whose
  activity in the period was entirely left out is not listed there.
- **Balance** (`Sch L`) is unchanged.
- **Investment income** covers taxable investment accounts only.
- A new section, **Retirement accounts**, is returned as `retirement` (null when all
  its parts are empty) and appears after Investment income. It needs no module: it
  works when `investments` is off. None of its amounts are added to any other total.
  Its parts, each only when it has rows:

  1. **Left out of the figures above:** one row per retirement account and income or
     expense account: retirement account, account, its tax line if any, display-signed
     amount. No total (it would mix income and fees).
  2. **Withdrawals:** one row per withdrawal (§3): date, retirement account, payee, where
     the money went (the other accounts' full names), amount; a subtotal per retirement
     account and a total.
  3. **Still counted above:** one row per retirement account and income account for the
     income described in the last bullet of §1, and for investment income that rule 2
     missed only because the transaction also touches a non-retirement account.
  4. **Check these accounts:** each brokerage account that is not marked, has investment
     actions or income in the period, and whose name contains one of these as a whole
     word: `IRA` (capitals only), or in any case `401k`, `401(k)`, `403b`, `403(b)`,
     `457b`, `457(b)`, `Roth`, `TSP`, `Retirement`. MoneyKeep never marks an existing
     account by itself.

- Section notes (final wording may follow the app's style, keeping the meaning):
  - Left out: "Interest, dividends, gains and fees inside retirement accounts are not
    counted above."
  - Withdrawals: "Withdrawals may be taxable and are not added to the figures above.
    Use your Form 1099-R. Rollovers, some Roth withdrawals and qualified charitable
    distributions are usually not taxed. If you also record withdrawals in an income
    account, such as IRA Distributions, that amount is already above."
  - Check: "<account> looks like a retirement account but isn't marked as one, so its
    income is counted above. You can mark it in Edit account."

### 3. Withdrawals

- **Cash.** For each posted transaction in the period, not marked `opening`, with a cash
  split in a retirement account: take the net change of cash and cost basis over **all**
  retirement accounts, subtract the income and add back the expenses that were left
  out. If the result is negative, its absolute value is a withdrawal. So:
  - tax withheld in the same transaction is included (the withdrawal is the gross
    amount);
  - a move between two retirement accounts is not a withdrawal;
  - a fee or a purchase inside the account is not a withdrawal.
  When several retirement accounts fell in one transaction, the amount is assigned to
  them largest fall first, each up to its own fall.
- **Holdings.** `inv.transfer_lots` from a retirement account to a taxable one, and
  `inv.shares_out` from a retirement account not marked `opening`, are withdrawals at
  market value on the date (latest price on or before it, by the security's own value
  rule). With no price, remaining basis is used and the row says "valued at cost". The
  row names the security and quantity. Such a transaction is not also counted by the
  cash rule.
- Money put in is not listed. It is not income, and MoneyKeep can't tell whether it is
  deductible.

### 4. `report.realized_gains`

- `sections`, their subtotals, `total` and "Disallowed (wash sales)" cover taxable
  investment accounts only.
- Sales in retirement accounts are returned separately as `retirement` (null when there
  are none): the same row fields without the wash-sale code and adjustment, and totals
  for proceeds, basis and gain. The title is "Retirement accounts (not in the totals
  above)".
- `accounts` still selects accounts. Selecting a retirement account shows its sales in
  that separate part, never in `sections`.

### 5. Wash sales

- A loss realised in a retirement account is never flagged, and uses up no replacement
  purchases.
- Purchases in a retirement account still count as replacements for a loss in a taxable
  account. The note about a permanently lost deduction appears when the replacement's
  account is marked `retirement`, or when its name contains `IRA` as today.
- `inv.wash_check` accepts an optional `account`; for a retirement account it answers
  that the check does not apply. The Sell form passes the account.

### 6. `report.investment_income`

This report answers what investments earned, so it keeps every account and its totals.
It gains one row after Total, only when non-zero in some period: **Of this, in retirement
accounts** (key `retirement_total`), the part of Total from retirement accounts, per
period and overall.

### 7. What does not change

Holdings, lots, performance, net worth, balance sheet, income and expense, spending,
cash flow, budgets, dashboards, registers and account balances.

### 8. Setting the mark

- `account.create` accepts `retirement` (brokerage only, same refusal as
  `account.update`). The New account dialog shows the switch for brokerage accounts.
- Changing the mark is one undoable command, as today. It rewrites no transaction.
- Under the switch, in New account, Edit account and the opening balance wizard:
  "Interest, dividends and gains stay out of your tax figures. Withdrawals are listed
  in the Tax summary."
- The chart seed gains an optional account field `retirement` (bool, `brokerage` only;
  seed validation refuses it elsewhere). Account 1420 Retirement Account sets it. Books
  that already have the account are not changed; §2 part 4 points it out.

### 9. Desktop and export

- Tax summary shows the section with its parts as titled tables and their notes. Each
  "Check these accounts" row opens that account's Edit account dialog.
- Realized gains shows the retirement part below the totals.
- **Tax summary CSV** keeps its columns. Section is "Retirement accounts: left out",
  "Retirement accounts: withdrawals", "Retirement accounts: still counted" or
  "Retirement accounts: check". Account holds "<retirement account> — <account>"; for a
  withdrawal, "<date> <retirement account> — <where it went>".
- **Tax summary PDF** has the same section and notes.
- **Realized gains CSV** (used for Form 8949) puts the retirement heading, rows and total
  after the "Disallowed" line, with the columns unchanged.
- The help page `docs/help/opening-balances.md` (Investment accounts) says what the mark
  does. The release notes tell users that past years' figures change too.

## Ledger effect

None. Reports only; creating or editing an account posts nothing.

## Settings

None. Uses the existing account field `retirement`.

## Edge cases

- Realised gains post as one net amount, so a sale at a loss in an IRA is left out as a
  negative amount.
- Accrued interest paid on a bond bought in an IRA is left out with the action.
- A withdrawal imported from both sides without being matched as a transfer appears once
  here (from the retirement side). The deposit side may also count as income, which the
  note covers.
- A correction typed against Opening Balances in a retirement account's register appears
  as a withdrawal unless it is marked `opening`. This is deliberate: it stays visible.
- A brokerage account marked `retirement` and later changed to another subtype is
  treated as not marked.
- Health savings and education accounts have their own rules and are not covered. Marking
  one as retirement would leave its income out, but the notes speak of Form 1099-R.
- Bank IRAs (subtype `bank`) can't be marked. Not covered here.

## Acceptance tests

Common book (2026): Checking; taxable **Brokerage**; **Rollover** (brokerage, retirement
on); Interest tagged `1040 L2b`, Dividends `1040 L3b`, Realized Gains `Sch D → 1040 L7a`,
Investment Fees untagged, Tax Withheld (expense) `1040 L25b`. Both accounts opened with
5,000.00 cash marked `opening`.

- Brokerage: interest 100.00; ordinary dividend 40.00; buy 10 AAA @ 100.00 and sell 10 @
  130.00 (gain 300.00, short-term).
- Rollover: interest 250.00; ordinary dividend 60.00; buy 10 BBB @ 100.00 and sell 10 @
  150.00 (gain 500.00, short-term); fee 25.00.
- 2026-06-15, ordinary transaction: Checking +900.00, Tax Withheld +100.00, Rollover
  −1,000.00.

RA1. Tax summary 2026: `1040 L2b` 100.00; `1040 L3b` 40.00; `Sch D → 1040 L7a` 300.00;
     `1040 L25b` 100.00; Investment Fees is not in Not tagged; the Investment income
     section shows realised gains 300.00 and no fees.
RA2. Same report, left out for Rollover: Interest 250.00, Dividends 60.00, Realized Gains
     500.00, Investment Fees 25.00. Withdrawals: one row of 1,000.00, total 1,000.00.
RA3. With Rollover's mark off: `1040 L2b` 350.00, `1040 L3b` 100.00, `Sch D → 1040 L7a`
     800.00, Investment Fees 25.00 in Not tagged, no Retirement section (its name matches
     no word). Undo restores RA1.
RA4. Net worth, holdings, performance and income and expense are identical with the mark
     on and off.
RA5. Realized gains: short-term and Total gain 300.00; `retirement` has the BBB row and gain
     500.00. With `accounts` = [Rollover], Total is 0.00 and `retirement` is the same.
RA6. Investment income: Total 1,225.00; "Of this, in retirement accounts" 785.00.
RA7. Ordinary transaction Rollover +10.00 / Interest 10.00: left out, so Interest left out
     is 260.00 and `1040 L2b` is still 100.00.
RA8. Paycheck: Checking +2,000.00, Rollover +500.00, Taxes +500.00, Salary 3,000.00 (tagged
     `1040 L1a`): `1040 L1a` is 3,000.00; no withdrawal.
RA9. Rollover +200.00 / Employer Match (income) 200.00: Employer Match counts as before and
     is listed under Still counted with 200.00.
RA10. A 300.00 transfer from Rollover to a second retirement account is no withdrawal; the
     cash opening entries are none either.
RA11. `inv.transfer_lots` of 10 CCC (basis 400.00, price 60.00) from Rollover to Brokerage: a
     withdrawal of 600.00; with no price, 400.00 and "valued at cost".
RA12. An AAA loss of 200.00 in Rollover with a rebuy 10 days later: no code W, disallowed
     total 0.00. The same loss in Brokerage with the rebuy in Rollover: code W and the
     permanent-loss note.
RA13. An unmarked brokerage account "Traditional IRA" with interest 5.00: the interest counts
     under `1040 L2b` and the account is under Check these accounts. "Miranda" is not.
RA14. `account.create` with `retirement` on a bank account is refused. A new `personal_1040`
     book has 1420 marked; the seed validator refuses the field on a bank account.
RA15. Tax summary CSV and PDF, and Realized gains CSV, contain the retirement parts, and
     their amounts equal the report's.
RA16. With module `investments` off, RA1's Activity amounts and RA2's section are unchanged.
RA17. Desktop: Tax summary shows the section; the Check row opens Edit account; turning the
     switch on and saving moves the interest from Activity to Left out.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
