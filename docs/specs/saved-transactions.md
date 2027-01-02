# Spec: Saved transactions

- **Area / module:** ledger and register (`core`)
- **Spec writer:** Claude session 2027-01-01 (spec-writer role; no target or prior-art source read)
- **Date:** 2027-01-01
- **Status:** reviewed — choices S1–S5 accepted as recommended by the owner, 2027-01-01

This is the "memorised transactions" line of `parity-checklist.md`. MoneyKeep calls them
**saved transactions**, like the saved trips of `mileage.md`.

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Owner | Request, 2027-01-01 | The next item after recurring invoices |
| 2 | Spec | `ledger-transactions.md` | Splits, balancing, refusals |
| 3 | Spec | `ledger-register.md` | `payee.suggest` |
| 4 | Spec | `app-desktop.md`: the New transaction pop-up, split editor, tag pickers | Where a saved transaction is used |
| 5 | Spec | `import-rules.md` | Percent splits and where the rounding cent goes |
| 6 | Spec | `dashboards.md` | Records kept in the book's own settings, so no migration |
| 7 | Spec | `scheduled-transactions.md`, `history-page.md`, `business-dimensions.md`, `projects.md` | Scheduled screen, History titles, tags |
| 8 | Textbook | OpenStax, *Principles of Accounting, Volume 1* | Compound entries |
| 9 | Existing code | MoneyKeep 0.1.13 | What exists today, below |

No target product was observed. Every name and amount below is invented.

## Purpose

Some transactions are long to type and come back again and again, but not on fixed dates: a
mortgage payment split three ways, a paycheck with its deductions, a phone bill shared
between home and office. The user saves one once and then fills in a new transaction from it.

Today, choosing a payee fills in the category and amount of its last use, but only when that
transaction had a single category. For a split, nothing is filled in.

How it differs from its neighbours:

| | Starts by | Date |
|---|---|---|
| Saved transaction | The user picks it | Whenever they like |
| Scheduled transaction | Its date comes | Repeats |
| Categorisation rule | A downloaded row matches | The row's |

## Owner choices

The spec is written with the recommended answer to each.

| # | Question | Recommended |
|---|---|---|
| S1 | What are they called? | **Saved transactions** |
| S2 | Does typing a payee fill one in by itself? | No. It is offered first in the payee list, and fills in only when picked |
| S3 | How are amounts kept? | The user chooses: the same each time, or type the total and MoneyKeep divides it by percent |
| S4 | Should picking an ordinary payee copy its last split too? | No. That stays as today; the user saves the ones worth keeping |
| S5 | Where is the list? | A third tab, **Saved**, on the Scheduled screen, and a **Saved…** button in each register |

## Behaviour

### A saved transaction

| Field | Rules |
|---|---|
| `id` | Typed id |
| `name` | 1–60 characters, unique without regard to case. Defaults to the payee |
| `payee`, `memo` | Optional, with the limits of a transaction |
| `account` | Optional money account (asset or liability). Empty means any account |
| `direction` | `out` (default) or `in`, as seen from the money account |
| `amounts` | `fixed` or `percent` |
| `total` | `percent` only, optional: the usual total, above zero |
| `lines` | 1–100 lines |
| `suggest` | Offer it when its payee is typed. Default true |

Each line has an `account`, an optional `memo`, optional `class`, `location`, `fund`,
`project` and `billable`, and:

- **`fixed`**: an `amount`, not zero. Amounts count in the saved transaction's direction, and
  a line may be negative: a paycheck is Salary 3,200.00 and Federal tax −480.00, `in`. The
  total is their sum and must be above zero.
- **`percent`**: a `percent` above 0, adding up to exactly 100. One line of 100 with no total
  is a saved payee and category whose amount is typed each time.

Rules for saving:

- A line's account may be any account that can take a split, so transfers work. It can't be
  the money account, a placeholder or archived account, a security, Accounts Receivable or
  Accounts Payable; those last two belong to invoices and bills.
- All accounts share one currency: the money account's, or the book's base currency when
  there is none.
- Accounts and tags are stored by id. Names may be given.
- At most 500 in a book.
- Saving posts nothing. Date, number, cleared status and receipts aren't saved.

### Filling in

`saved_txn.fill` works out the transaction without saving it. Given the saved transaction
and, optionally, `account`, `amount`, `date`, `number` and `memo`:

1. The money account is the given one or the saved one; with neither, it is refused: "Choose
   the account." A saved transaction with its own account can't be used in another.
2. The total is:
   - `fixed`: the saved total. With one line, `amount` replaces it. With more, a different
     `amount` is refused: "Its amounts are fixed and add up to 1,450.00."
   - `percent`: `amount`, or the saved total. With neither, it is refused: "Enter the total."
3. Percent lines are rounded to the currency's minor unit, and any remainder goes to the first
   line, as in `import-rules.md`.
4. The money account's split is minus the total for `out`, plus the total for `in`. Each line
   is its amount with the opposite sign.

The result is the arguments of `txn.create`, which then applies every normal check, such as
the closed period and required tags. Nothing is created when something is wrong:

- a line's account is gone: "Line 2: its category no longer exists."
- archived: "Line 2: Phone is archived."
- a tag that is gone or inactive, or whose module is off, is left out and named in `warnings`.

Changing a saved transaction never changes transactions already entered, and a transaction
keeps no link to the saved one it came from.

### Saving one from a transaction

`saved_txn.from_txn` takes a transaction and the money account it is seen from.

- Payee, memo, line accounts, line memos and tags are copied; `amounts` is `fixed`; direction
  comes from the money account's split. The saved transaction belongs to that account.
- Several splits in the money account are added together.
- Refused: void, opening, foreign-currency and investment transactions, those with a split in
  Accounts Receivable or Payable, and those whose money account nets to zero.
- If the name is taken, " (2)", " (3)" and so on is added.

### In the payee list

`payee.suggest` gains `saved` (default false). With it, matching saved transactions come
first, at most 3, inside `limit`:

- It matches when `suggest` is on, its account is empty or the given `account`, and the
  payee or the name matches the typed text by the rule payees use.
- Each such row has `saved`: {`id`, `name`, `lines`, `total`, `amounts`, `direction`}.
- Ordinary suggestions follow, unchanged, including one for the same payee.

Callers that don't ask get exactly what they get today. Only the New transaction pop-up asks.

### Accounts and tags in use

- An account used only by saved transactions can still be deleted or archived. The saved
  transaction stays and is marked **Needs attention**.
- Deleting a class, location, fund or project named by a saved transaction is refused, with
  the "in use" message used for schedules.

## Screens

### Scheduled → Saved

Third tab. Its button is **New saved transaction…**, in place of New schedule….

- Table: Name, Payee, Account ("Any account" when empty), Category ("Split (3)" for several),
  Amount ("Asks for the total" when there is none), and **Use**, **Edit** and **Delete**.
  Sorted by name, with a filter field from 10 rows up.
- One with a problem shows **Needs attention** in words and the reason in its tip.
- **Use** opens the register of its account with the pop-up filled in. With no account it
  first asks for one, starting with the last register used.
- **Delete** asks first and says that transactions already entered stay.
- Empty: "Nothing saved yet. Save one here, or choose Save for reuse… on a transaction."

### The form

Name, Payee, Account (with "Any account"), **Money out** or **Money in**, **Amounts** ("The
same each time" or "Type the total, then divide it"), Memo, the lines, and "Offer this when I
type the payee".

- Lines have Category, Memo, Amount or Percent, and the tag pickers of modules that are on.
- Below them: the total for amounts, or "Left to assign 40 %" for percents, with Usual total.
- Changing from amounts to percents works out percents to two decimals, with the difference
  on the first line; when a line is negative the change isn't offered, and a note says why.
- **Save** is enabled when it is complete. Errors appear at their fields.

### In a register

- **Row menu:** **Save for reuse…**, after Repeat this…, opens the form filled in. Nothing is
  saved before Save. It is left out for transactions that `from_txn` refuses.
- **Saved…**, beside **+ New**, while the book has any: a list with a filter, those for this
  account and for any account first, then the others with their account's name. Picking one of
  another account opens that register.
- **New transaction pop-up:** the payee list shows a saved one as "Hometown Mortgage — saved,
  3 lines, 1,450.00". Editing an existing transaction doesn't offer them.

### What picking one does in the pop-up

- Fills in Payee, Category or "Split (3)", the amount, and tags. The date and number stay as
  they are, and a memo already typed is kept.
- The amount is selected, as for an ordinary suggestion.
- **Percent lines follow the total** while it is being typed, until the user changes a line in
  the split editor. From then on they are ordinary lines.
- Fixed lines don't follow. If the total is changed, the split editor's "Left to assign" rule
  applies, as for any split. With one line, the amount can simply be changed.
- Line tags are kept and saved with the transaction. The split editor shows them as a short
  text on their line; changing a line's category drops that line's tags, and the text goes.
- Warnings from filling in are shown under the title.
- One that can't be filled in shows its reason in the pop-up and changes no field.
- Nothing is saved until **Save**.

## Ledger effect

None by itself. Saving the pop-up, or `saved_txn.enter`, posts one ordinary transaction
through `txn.create`.

## Settings

No new settings.

## Commands

| Command | Mutates | |
|---|---|---|
| `saved_txn.create`, `saved_txn.update`, `saved_txn.delete` | yes | Audited and undoable |
| `saved_txn.from_txn` | yes | {`txn`, `account`, optional `name`}. With `preview: true` it saves nothing and returns what it would save, for the form |
| `saved_txn.list`, `saved_txn.get` | no | Names of accounts and tags, `total`, and `problems` |
| `saved_txn.fill` | no | The arguments for `txn.create`, and `warnings` |
| `saved_txn.enter` | yes | Fills in and creates in one step, one audit entry; `date` defaults to today |
| `payee.suggest` | no | `saved` |

A saved transaction is named by id or name. `from_txn` with `preview` must write no audit
entry; if the registry can't do that for a mutating command, make the preview its own
non-mutating command, `saved_txn.preview_from_txn`, and say so in the report.

History titles: "Added, Changed, Deleted saved transaction". `enter` is titled as an ordinary
new transaction. AI access follows the existing rules; `saved_txn.delete` is in the delete
group.

## Storage

**No migration.** Each is one record in the book's own settings, as dashboards are, under
`saved_txn.<id>`. The book's format version doesn't change, so other programs that read
MoneyKeep books keep working, and an older MoneyKeep opens the book and ignores them.

An older version can delete a class or project a saved transaction names. That is covered by
the warning when filling in.

A record that can't be read is listed as "Can't be read" with only Delete. It never stops the
others, a register or the book from opening. Fields this version doesn't know are kept when
the record is changed.

## Edge cases

- A liability account as money account: `out` is a charge on a card, `in` a payment to it.
- Percent 33.33 / 33.33 / 33.34 is allowed. A total so small that a line rounds to zero: that
  line is left out. When only the first line is left, it takes the whole total.
- Two saved transactions may have the same payee with different names; both are offered.
- A payee typed in full with a saved one matching: Enter takes the highlighted suggestion, as
  today; Esc closes the list and keeps the typed payee.
- Undoing the save of a saved transaction doesn't touch transactions entered from it.
- Zero-decimal currencies round to whole units.

## Acceptance tests

Accounts: Checking, Visa (card), Mortgage Loan (liability), Escrow (asset), Mortgage Interest,
Phone, Office Phone, Federal Tax, Health Insurance, Retirement Plan (asset), Salary (income).

- **M** "Mortgage": payee Hometown Mortgage, Checking, out, fixed: Mortgage Interest 900.00,
  Mortgage Loan 350.00, Escrow 200.00.
- **P** "Paycheck": payee Sample Employer, Checking, in, fixed: Salary 3,200.00, Federal Tax
  −480.00, Health Insurance −120.00, Retirement Plan −200.00.
- **T** "Phone bill": payee Example Telecom, any account, out, percent: Office Phone 60,
  Phone 40, no total.

ST1. Saving M, P and T posts nothing. Totals: 1,450.00, 2,400.00, none.
ST2. Entering M gives Checking −1,450.00, Mortgage Interest +900.00, Mortgage Loan +350.00,
     Escrow +200.00, one audit entry. One undo removes it and leaves M.
ST3. Entering P gives Checking +2,400.00, Salary −3,200.00, Federal Tax +480.00, Health
     Insurance +120.00, Retirement Plan +200.00.
ST4. T in Checking for 85.25: Checking −85.25, Office Phone +51.15, Phone +34.10. In Visa the
     same with Visa −85.25, and Visa shows a charge.
ST5. T without an amount: "Enter the total." Without an account: "Choose the account." M with
     amount 1,500.00, or in Visa, is refused.
ST6. Two lines of 50 for 10.01 give 5.01 and 5.00. For 0.01 there is one line of 0.01.
ST7. Refused when saving: percents adding up to 99.99; a fixed total of zero or less; the money
     account as a line; a placeholder; Accounts Receivable; a duplicate name in other case; no
     lines; the 501st.
ST8. `from_txn` on ST2's transaction, seen from Checking, saves the same lines, direction and
     total as M, named "Hometown Mortgage"; doing it again names it "Hometown Mortgage (2)".
     Line memos and tags are copied. Void, opening, security and Accounts Payable transactions
     are refused. The preview saves nothing and writes no audit entry.
ST9. `payee.suggest` "home" with `saved` in Checking gives M first and then the ordinary
     Hometown Mortgage row; in Visa M isn't there. Without `saved` the answer is that of 0.1.13,
     byte for byte. With M's `suggest` off it isn't offered.
ST10. Phone archived: `list` shows a problem for T, `fill` is refused naming line 2, and other
      saved transactions work.
ST11. A class on a line: filled in and saved on that split. With classes off: a warning, no
      class. Deleting the class is refused while only a saved transaction uses it; the same for
      a project.
ST12. With the closing date at 2026-12-31, entering M dated 2026-12-15 is refused as
      `txn.create` refuses it.
ST13. Changing M's interest to 890.00 leaves ST2's transaction unchanged.
ST14. The schema version is that of 0.1.13. A record with unreadable contents is listed as such,
      can be deleted, and M still works. An unknown field survives `update`.
ST15. Pop-up: type "home", pick the saved row: Split (3) and 1,450.00 are filled in, the date
      is unchanged, nothing is posted. Save posts ST2's splits.
ST16. Pop-up with T: typing 85.25 gives lines 51.15 and 34.10; changing it to 100.00 gives 60.00
      and 40.00. After a line is edited, changing the total leaves the lines alone.
ST17. A memo typed first is kept. In "Edit transaction" no saved row is offered.
ST18. A saved line tag is shown in the split editor and saved; changing that line's category
      drops it. With classes required, a line without one is refused as today.
ST19. Scheduled → Saved: create T in the form, Use it, pick Visa: the Visa register opens with
      the pop-up. Row menu **Save for reuse…** fills the form and saves only on Save.
ST20. History shows the titles above with the name; undo and redo work.
ST21. The existing tests of `payee.suggest`, the pop-up, the split editor and Scheduled pass
      unedited.

`cargo xtask ci` passes, including `standalone`. The Saved tab, the form, the Saved… list and
the payee list pass the text-size, narrow-window, keyboard and accessibility checks, with
screenshots in light and dark.

## Notes for the implementer

- Build in this order: records and `fill`; `from_txn`, `enter`, suggestions; the Saved tab and
  form; the register and pop-up; docs.
- The pop-up must use `saved_txn.fill` for the numbers, including while a percent total is
  typed. Don't work out lines in the UI.
- Create transactions only through the function `txn.create` uses.
- Docs: release notes for the next version, `parity-checklist.md` (rules and memorised
  transactions: done), `ROADMAP.md`, `known-limits.md` (take it off "Not in yet"), and revision
  notes in `ledger-register.md` and `app-desktop.md`.

## Not in this version

- Reading saved transactions from QIF files (`import-qif.md` still ignores that block).
- Starting a schedule or a rule from a saved one; the row menu's Repeat this… already makes
  schedules from transactions.
- Saved invoices, bills, expenses and investment actions.
- Foreign currencies, which wait for exchange rates.
- Phones.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
