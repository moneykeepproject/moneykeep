# Spec: History that says what happened

- **Area / module:** ledger core (`core`) and the desktop app
- **Spec writer:** Claude session 2026-12-29 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-12-29
- **Status:** draft

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Owner request | 2026-12-29: can History show more of what actually happened, and can it show details? "The information is very non descriptive and really useless." | |
| 2 | Specs | `ledger-audit-undo.md`, `app-desktop.md` (History; revisions 20, 25, 33, 45), `input-safety.md` R6 and R7, `mcp-server.md` revision 3 | |
| 3 | Existing code | MoneyKeep's own audit log, History view and command registry | |
| 4 | Standard | WCAG 2.2 SC 1.4.1, 2.1.1, 2.4.3, 4.1.2 | |

No target product was observed. Every name, number and amount below is invented.

## Purpose

Someone looking at History wants to know which transaction, account or setting changed,
what it was before, and what it is now.

What is wrong today, from MoneyKeep's own code:

- A row says only the kind of change ("transaction edit"). The audit entry already holds
  full copies of every record from before and after the change, and none of it is shown.
- 106 of the 275 changing commands have no plain name, so History shows the internal
  one (`inv.buy`, `opening.inv_apply`).
- The time shown is UTC, not the computer's local time.
- Only the newest 200 entries can be reached, and the AI filter looks only among those.
- The page reads those 200 entries, with every copy they hold, each time it is drawn.

Everything needed is already in the book, so this works for **changes already made**. No
migration, and nothing new is written to the audit log.

## Behaviour

### The list

Columns:

| Column | Shows |
|---|---|
| **When** | Local date in the chosen date style, and time as HH:MM |
| **What** | The title of the change ("Changed transaction") |
| **Details** | One line saying what it was about and what changed |
| **Who** | Where the change came from |

- **Local time** uses the computer's time zone rules for that moment, so a July entry
  read in December shows July's time. When the zone can't be read, the time is shown as
  UTC with "UTC" after it.
- **Who:** `app` is "MoneyKeep app", `cli` "Command line", `watch` "Watched folder",
  `schedule` "Schedule", and `mcp:<name>` "AI assistant: <name>". Any other actor is shown
  as it is. The app also syncs feeds by itself, so its entries never say "You".
- **Details** takes the remaining width and is cut with "…"; the whole line is in the
  details window. It is plain text from the book: never markup, never a link.
- **Pointing at a row** (owner report, 2026-12-29: a tooltip covered the rows below and
  the highlight went out, so the pointer seemed to be on the wrong record):
  - No cell in the list has a tooltip.
  - The whole row under the pointer is highlighted, wherever in the row the pointer is,
    over text or between texts, and no other row is.
  - A last column, without a heading, has the word "Details" in the link colour in every
    row. It is part of the row: the same click, no Tab stop of its own, and not in the
    row's accessible name.
  - The mouse pointer is an arrow over the row and a hand over that word.
  - A click anywhere in the row opens that row's details window.
- **Undone** entries have an "Undone" badge after the title, and their Details are
  dimmed. The badge carries the meaning, not the dimming.
- Newest first, 100 at a time. **Show older** under the table adds the next 100, and is
  not there when nothing older is left. After a change to the book, as many rows as were
  shown are shown again.
- An empty list says "Nothing has been changed yet." With the AI filter on: "No changes
  by AI assistants."
- **Undo** and **Redo** stay. They get the tooltips of the top bar's buttons, and are
  disabled when there is nothing to undo or redo.
- **Changes by AI assistants** stays, and now looks through the whole log.

### Small steps

Some entries are steps on the way to a change that has its own entry. They are left out
unless the toggle **Show small steps** is on (off each time the book opens). The toggle's
tooltip: "Ticks while reconciling, import choices, layout changes and syncs that found
nothing". The small steps are:

- `reconcile.select`, `reconcile.unselect`;
- `import.refresh`, `import.set_row`, `import.set_inv_row`, `import.map_account`,
  `import.map_name`, `import.set_security`, `import.add_holding_row`;
- `dashboard.move_blocks`, `dashboard.update_block`, `dashboard.reorder`;
- `connect.dismiss`, `inv.dismiss_kind_hint`, `project.dismiss_alert`,
  `subscription.dismiss_alert`;
- `connect.sync` and `capture.collect` when they succeeded and brought nothing new;
- an undo or redo of one of these.

The 100 rows of a page are counted after leaving these out. Leaving them out changes
only the list: undo and redo work exactly as before, and their tooltips still name the
change they would reverse.

### Titles

A title is a past-tense phrase in plain words. No internal command name is ever shown.

**Pattern.** For `create`, `update`, `delete`, `void`, `duplicate`: "Added", "Changed",
"Deleted", "Voided", "Copied", and the noun. `set_active` is "Made <noun> active" or
"Made <noun> inactive". `apply` is "Applied <noun>" and `unapply` "Removed applied
<noun>".

| Command prefix | Noun |
|---|---|
| `account` | account |
| `txn` | transaction |
| `party` | customer, or vendor when that is its only role |
| `item` | item |
| `tax_rate` | sales tax rate |
| `invoice`, `estimate`, `payment`, `deposit` | invoice, estimate, customer payment, deposit |
| `credit_memo`, `vendor_credit` | credit memo, vendor credit |
| `bill`, `bill_payment`, `po` | bill, bill payment, purchase order |
| `class`, `location`, `fund` | class, location, fund |
| `template` | document template |
| `expense`, `receipt` | expense, receipt |
| `vehicle`, `trip`, `saved_trip`, `mileage_rate` | vehicle, trip, saved trip, mileage rate |
| `subscription` | subscription, or recurring bill |
| `project`, `budget`, `dashboard` | project, budget, dashboard |
| `schedule` | scheduled transaction |
| `rule` | import rule |
| `security` | security |

**Other titles.**

| Command | Title |
|---|---|
| `txn.unvoid` | Restored transaction |
| `txn.reverse` | Reversed transaction |
| `txn.set_reconcile` | Marked cleared / Marked uncleared / Marked reconciled; Changed cleared status when mixed |
| `txn.set_project` | Set project on transactions |
| `txn.set_vendor` | Linked transaction to vendor |
| `account.move` | Moved account |
| `account.archive`, `account.unarchive` | Archived account, Unarchived account |
| `chart.add` | Added accounts from a chart |
| `opening.apply` | Set opening balance |
| `opening.inv_apply` | Set opening holdings |
| `opening.set_basis` | Set cost basis of opening holding |
| `opening.started_from_zero` | Marked account as started from zero / Removed started from zero |
| `import.stage` | Read file for import |
| `import.commit` | Added import to books |
| `import.discard` | Closed import without adding it |
| `import.refresh` | Checked import again |
| `import.set_row`, `import.set_inv_row` | Changed a row in an import |
| `import.map_account` | Chose account for import |
| `import.map_name` | Matched a name in an import |
| `import.set_security` | Chose security for import |
| `import.add_holding_row` | Added a holdings row to an import |
| `import.create_lists` | Added lists from an import |
| `csv.profile_save`, `csv.profile_import`, `csv.profile_delete` | Saved, Imported, Deleted CSV import profile |
| `inv_profile.save`, `inv_profile.delete` | Saved, Deleted investment import profile |
| `definition.install`, `definition.uninstall` | Installed, Removed definition file |
| `rule.reorder` | Changed order of import rules |
| `reconcile.start` | Started reconciling |
| `reconcile.select`, `reconcile.unselect` | Ticked, Unticked while reconciling |
| `reconcile.finish` | Finished reconciling |
| `reconcile.cancel` | Cancelled reconciling |
| `reconcile.undo_last` | Undid last reconciliation |
| `inv.buy`, `inv.bond_buy` | Bought investment |
| `inv.sell`, `inv.bond_sell` | Sold investment |
| `inv.dividend`, `inv.interest`, `inv.fee` | Recorded dividend, Recorded interest, Recorded investment fee |
| `inv.reinvest` | Reinvested dividend |
| `inv.return_of_capital` | Recorded return of capital |
| `inv.shares_in`, `inv.shares_out` | Moved shares in, Moved shares out |
| `inv.transfer_lots` | Moved holdings between accounts |
| `inv.split`, `inv.merger`, `inv.spinoff` | Recorded stock split, Recorded merger, Recorded spin-off |
| `inv.symbol_change` | Changed symbol |
| `inv.cash_in_lieu` | Recorded cash for a fractional share |
| `inv.bond_interest`, `inv.bond_redeem` | Recorded bond interest, Recorded redemption |
| `inv.bond_reminders` | Added interest reminders |
| `inv.option_buy`, `inv.option_sell` | Bought options, Sold options |
| `inv.option_write`, `inv.option_cover` | Wrote options, Bought back written options |
| `inv.option_exercise`, `inv.option_assigned`, `inv.option_expire` | Exercised options, Recorded assigned options, Recorded expired options |
| `inv.crypto_swap`, `inv.crypto_reward`, `inv.crypto_fee` | Swapped coins, Recorded coin reward, Recorded coin fee |
| `inv.update` | Changed investment transaction |
| `inv.record_row` | Recorded brokerage activity |
| `inv.link_row` | Linked brokerage activity to a transaction |
| `inv.ignore_row` | Ignored brokerage activity / Brought back brokerage activity |
| `inv.dismiss_kind_hint` | Dismissed a notice |
| `security.link_wash_group`, `security.unlink_wash_group` | Linked, Unlinked similar securities |
| `price.set`, `price.import` | Set price, Imported prices |
| `invoice.finalize` | Opened invoice |
| `estimate.convert` | Turned estimate into invoice |
| `estimate.set_status` | Marked estimate <status> |
| `payment.receive` | Received customer payment |
| `customer.refund` | Refunded customer |
| `late_fee.assess` | Charged late fees |
| `sales_tax.pay` | Paid sales tax |
| `bill.pay`, `bill.pay_many` | Paid bill (Paid bills for several) |
| `vendor.refund_received` | Received vendor refund |
| `po.receive` | Received purchase order |
| `po.set_status` | Opened, Closed or Cancelled purchase order |
| `fund.release`, `fund.transfer` | Released restricted funds, Moved money between funds |
| `template.set_logo`, `template.clear_logo` | Set, Removed template logo |
| `budget.set_line`, `budget.set_month`, `budget.remove_line`, `budget.apply_suggestion` | Changed budget |
| `schedule.enter` | Entered scheduled transaction |
| `schedule.run_due` | Entered scheduled transactions |
| `schedule.skip` | Skipped scheduled transaction |
| `schedule.pause`, `schedule.resume` | Paused, Resumed scheduled transaction |
| `schedule.from_txn` | Added scheduled transaction |
| `expense.post`, `expense.mark_reported` | Posted expense, Marked expenses as reported |
| `expense.record_reimbursement` | Recorded reimbursement |
| `receipt.add`, `receipt.link`, `receipt.unlink` | Added, Attached, Detached receipt |
| `vehicle.set_odometer`, `mileage_rate.set` | Set odometer readings, Set mileage rate |
| `mileage.reapply_rates` | Applied mileage rates again |
| `trip.post` | Posted trip |
| `subscription.answer`, `subscription.restore_suggestion` | Answered a suggestion, Brought back a suggestion |
| `subscription.set_status` | Marked subscription <status> |
| `subscription.still_active` | Confirmed subscription is active |
| `subscription.add_charge`, `subscription.remove_charge` | Added, Removed subscription charge |
| `subscription.set_reason` | Noted reason for a price change |
| `subscription.review_answer` | Reviewed subscription |
| `subscription.make_bill` | Made a bill from a subscription |
| `subscription.dismiss_alert`, `project.dismiss_alert` | Dismissed an alert |
| `project.set_status` | Marked project <status> |
| `project.set_fund_on_tagged` | Set fund on project transactions |
| `project.billable_lines` | Prepared billable costs |
| `connect.add` | Added connection |
| `connect.add_manual_account` | Added account to connection |
| `connect.link_account` | Linked bank account (Ignored bank account when ignored) |
| `connect.sync`, `connect.answer_challenge` | Synced bank feed |
| `connect.set_label`, `connect.set_ofx_profile` | Renamed connection, Changed connection settings |
| `connect.enable`, `connect.disable` | Turned connection on, Turned connection off |
| `connect.disconnect`, `connect.resume` | Disconnected, Finished setting up connection |
| `connect.delete_credential`, `connect.dismiss` | Deleted unused sign-in, Dismissed a notice |
| `processor.set` | Changed payment processor settings |
| `capture.collect` | Collected from phones |
| other `capture.` commands | Changed phone capture setup |
| `dashboard.reorder`, `dashboard.move_blocks`, `dashboard.set_startup` | Changed dashboard order, Changed dashboard layout, Set startup dashboard |
| `dashboard.reset_home` | Reset Home |
| `dashboard.add_block`, `dashboard.update_block`, `dashboard.remove_block` | Added, Changed, Removed dashboard block |
| `module.enable`, `module.disable` | Turned feature on, Turned feature off |
| `setting.set`, `module.set_setting` | Changed setting |
| `book.create` | Created book |
| `book.set_closing_date` | Set closing date / Removed closing date |
| `book.update_profile` | Changed book name or look |
| `book.set_icon_image`, `book.set_picture`, `book.clear_icon_image` | Set, Set, Removed book picture |
| `book.encrypted`, `book.password_changed`, `book.recovery_key_changed`, `book.decrypted` | Protected book with a password, Changed password, Changed recovery key, Removed password protection |
| `book.ai_access_changed`, `ai.session_allowed` | Changed AI assistant access, Allowed AI assistant |
| any `migration.` record | Updated book for a new version of MoneyKeep |
| `history.undo`, `history.redo` | Undid: <title of the entry>, Redid: <title of the entry> |

A command with neither (one added later, or removed since) is "Other change"; a test
keeps every changing command in the registry out of that case.

### The Details line

Parts are joined with " · ". A part with nothing to show is left out.

| Entry | Parts |
|---|---|
| Transaction added, deleted, voided, restored or reversed | payee (else memo, else "No payee") · amount · "from <account> to <account>" · transaction date |
| Transaction changed | payee · up to two changes, "<field> <old> → <new>" · "and N more changes" |
| Several transactions | "N transactions" · total when all are in one currency · date range |
| Account added or deleted | number and full name · kind |
| Account changed | full name · changes as above |
| Investment entry | symbol · quantity and price ("25 at 41.20") · amount · account · date |
| Opening balance | account · amount · date |
| Opening holdings | account · "N holdings" · cash amount · start date |
| Invoice, bill, credit, order, estimate | number · customer or vendor · total · date |
| Payment, deposit, refund | customer, vendor or bank account · amount · date |
| Expense, trip | merchant or route · amount or miles · date |
| Schedule, subscription | name · amount · next or entered date |
| Import read or added | file name or connection's name · "N added, N matched, N skipped" as they apply |
| Bank feed sync | connection's name · "N new to review" / "N added" / "Nothing new" / "Failed" |
| Reconciling started, finished, cancelled, undone | account · statement date · statement balance · for a finish, "N transactions" and any adjustment |
| Ticks | account · "N transactions" |
| Price | symbol · price · date; for an import "N prices" |
| Budget | budget's name · account · changes, or "N lines" |
| Feature, setting | feature's or setting's name as Settings shows it · "<old> → <new>" |
| Closing date | "<old> → <new>", "none" for no date |
| Any other record with a name | name · changes as above |
| Undo, redo | the Details of the entry it undid or redid |
| Changed nothing | "No change" |
| No copies kept and nothing usable in the entry | "No details were kept" |

- **Amount** of a transaction: the sum of its debit lines, without a sign, grouped, in
  its currency's decimals. The currency code follows when it isn't the book's currency.
- **From and to.** "From" is the credited account and "to" the debited one, so a purchase
  reads "from Everyday Checking to Groceries" and pay reads "from Salary to Everyday
  Checking". More than one account on a side reads "3 accounts".
- **Account names** on this line are the account's own name (Groceries), or its full name
  when another account has the same own name. The full name is used where the table says
  so, and in the details window.
- **Any other record that was changed** (an invoice, bill, payment, expense, schedule,
  investment entry and so on) shows who or what it is, then changes as for a transaction:
  "INV-1001 · Acme LLC · total 250.00 → 300.00".
- **An import that was only read** says "3 new, 2 skipped": nothing is added yet.
- **Changes** are the fields that differ, in the order of the field list below. An empty
  side is "none". Text longer than 40 characters is cut with "…". When a two-line
  transaction's amount changes, that is one change ("amount 45.20 → 52.40"), not two.
- **Failed** entries are not in the log: a refused command writes nothing. A sync that
  failed at the bank does write one, and that is what "Failed" means.

### Names

Audit copies hold record ids, so names are looked up:

1. a record copied in the entry itself uses the name it had then (a renamed account
   shows "name Dining → Restaurants");
2. any other record uses its name now;
3. a record that has since been deleted uses its name when it was deleted, from the log;
4. otherwise "(no longer in the book)".

So an old entry can show an account's newer name. The details window doesn't hide this:
see its last line below.

### The details window

Every row can be clicked, and pressed with Enter or Space. It opens a dialog 720 px wide
with the title of the change as its title. Escape or **Close** closes it and returns
focus to the row. Its parts:

1. **When** (with seconds and zone), **Who**, and the **Details** line in full, wrapped.
2. **State**, only when it applies: "Undone on <date and time>", "Undid the change made on
   <date and time>", or "Redid the change made on <date and time>".
3. For an import or a definition file: **File**, and its **SHA-256** in full, selectable.
4. **What changed**: one block per record, headed with what it is ("Transaction: Corner
   Market"):
   - changed: a table **Field / Before / After** with the fields that differ, then
     **Show unchanged fields**, off at first;
   - added: **Field / Value**;
   - deleted: **Field / Value**, under the line "This was deleted. It held:".
   - Fields without a value are left out of added and deleted records.
   - A transaction's lines are a table: **Account / Memo / Amount**, in display sign as in
     the register, plus Class, Location, Fund and Project when a line has one. For a
     changed transaction whose lines differ, "Lines before" and "Lines after" both show.
5. "Names shown are the ones used now, except where this change renamed something." Only
   when a name came from rule 2 or 3.

- At most 50 records show, with "and N more" and **Show 50 more**. Records a person would
  recognise come first: transactions and investments, then accounts, documents, people,
  then settings. Rows of an import file, links between records and similar bookkeeping
  records (also a next-number counter moved by a command that isn't about settings) aren't
  listed; one line counts them: "N supporting records were also updated."
- **Open in register** on a transaction that still exists opens the register of its first
  bank, cash or card account (else its first account) with that transaction selected. A
  deleted one has no button. **Open account** does the same for an account.
- The window changes nothing. Undo stays newest first, as `ledger-audit-undo.md` says.

### Fields shown

Only fields listed here are ever shown, under these names. When something else differs,
one line says "Other details changed." So a field added to MoneyKeep later can't reach
the screen by accident.

| Record | Fields, in order |
|---|---|
| Transaction | Date, Payee, Number, Amount, lines, Memo, Status (Posted, Void), Void reason, Cleared status |
| Account | Name, Number, Kind, Under (parent), Description, Tax line, Currency, Heading, Archived, Retirement account, Started from zero |
| Investment entry | Date, Action, Security, Quantity, Price, Commission, Amount, Account, Cash account, Lots (count), Cost basis method, Dividend kind, Ratio |
| Security | Symbol, Name, Kind, Cost basis method, CUSIP, Maturity, Rate, Face value |
| Price | Security, Date, Price |
| Invoice, estimate, credit memo | Number, Customer, Date, Due date, Expires, Status, lines (item, quantity, price, amount), Tax, Total, Memo, Message |
| Bill, vendor credit, purchase order | Number, Vendor, Date, Due date, Expected date, Status, lines, Total, Memo |
| Customer payment, bill payment, refund, deposit | Date, Customer or Vendor, Amount, Method, Reference or check number, Account, Applied to (numbers and amounts), Memo |
| Customer, vendor | Name, Company, Contact, Email, Phone, Billing address, Shipping address, Terms, Tax exempt, Notes, Active |
| Item, tax rate | Name, Description, Price or Rate, Account, Taxable, Active |
| Class, location, fund, project | Name, Status or Active, Customer, Start, End, Budget, Fund, Billable, Markup |
| Expense | Date, Merchant, Amount, Category, Paid with, Purpose, Status, Reported |
| Receipt | File name, Size, Attached to |
| Trip, saved trip, vehicle, mileage rate | Date, Vehicle, Name, Plate, Purpose, From, To, Miles, Round trip, Rate, Amount, Category, Active |
| Schedule | Name, Payee, Amount, Accounts, Repeats, Start, Ends, Enter automatically, Remind days before, Status |
| Subscription | Name, Account, Repeats, Price, Next charge, Status |
| Budget | Name, Start month, Default, changed lines (account, month, amount) |
| Import rule | Name, On, Conditions, Actions, Order |
| Reconciliation | Account, Statement date, Statement balance, Opening balance, Ticked (count), Status |
| Connection | Name, Service, Status, linked accounts (name, last four digits, and the MoneyKeep account each is linked to) |
| Dashboard, document template, saved import profile, definition file | Name |
| Book | Name, Tagline, Description, Closing date |
| Setting | the setting's name as Settings shows it, and its value |

**Never shown,** anywhere on this page or in the two commands' results: passwords, tokens,
keys, PINs, secret references, taxpayer numbers, picture and file contents, import
fingerprints and record ids. Bank account numbers show the last four digits only. A
setting that isn't in its module's settings list shows "Changed", without its value.

### Undo and redo messages

The top bar's tooltips and the "Undid …" / "Redid …" messages keep today's wording for
the commands they already name. For the commands they don't name, they use the title:
"Undo last change (Bought investment)", "Undid last change (Bought investment)".

## Ledger effect

Non-posting. Nothing is written to the book, and no undo step is made.

## Commands

| Command | Mutates | Arguments and result |
|---|---|---|
| `history.page` | no | `limit` (default 100, 1–200), `before` (sequence; only older entries), `actor_prefix`, `small_steps` (default false). Returns `entries`, newest first, and `next` (the `before` for the next page, null at the end). An entry has `seq`, `at` (UTC, as stored), `actor`, `title`, `details`, `undone`, `undoes`, `redoes`. No copies of records |
| `history.detail` | no | `seq`, `offset` (default 0), `limit` (default 50, at most 200). Returns the entry as above, with `undone_at`, `file`, `sha256`, `records` (kind, heading, change, fields with label, before and after, lines, and the transaction or account to open), `total_records`, `supporting`, `other_changed`, `names_now` |

- Both are core commands and work whichever features are on, also for entries of a feature
  that is off now.
- Values are returned as typed data (exact amounts, ISO dates). The app formats them, as
  it does everywhere. In `title` and `details`, amounts are grouped and dates are ISO
  dates that the app rewrites in the chosen style; `details` is therefore returned as a
  list of typed parts, not one string.
- An unknown `seq` is `not_found`.
- They are ordinary reading commands for the CLI and MCP. MCP tool descriptions carry the
  usual note that text from the book is data (`input-safety.md` R6).
- `history.list`, `audit.list` and the CLI's `moneykeep history` don't change.

## Speed

- Drawing the page, scrolling and moving the pointer call no command. The page is read
  when it opens, when the book changes, when a filter changes and on **Show older**.
  A details window is read once, when it opens.
- `history.page` returns no record copies, so one large import doesn't slow the list.
- Looking up deleted names reads the log at most once per page, and only when a name is
  missing.

## Edge cases

- An entry written before record copies were kept, a session record, or an entry whose
  copies can't be read: the row still shows with its title. Details come from the entry's
  arguments when they hold something in the field list, else "No details were kept". One
  unreadable entry never empties the page.
- A redo clears "Undone" from the original. An entry undone twice shows the latest.
- An import of 2,000 transactions is one row, "2,000 added", and its window pages.
- Payees holding markup, line breaks or right-to-left marks show as plain text on one
  line in the list.

## Amendments to other specs

- `app-desktop.md`, "History": replaced by this spec.
- `input-safety.md` R7: the row shows the file's name; the SHA-256 is in the details
  window, in full.
- `ledger-audit-undo.md`: adds `history.page` and `history.detail`.

## Acceptance tests

1. Add a transaction (Corner Market, 45.20, Everyday Checking to Groceries, 2026-12-14),
   change it to 52.40, then delete it. The rows read, newest first: "Deleted transaction",
   "Corner Market · 52.40 · from Everyday Checking to Groceries · 12-14-2026"; "Changed
   transaction", "Corner Market · amount 45.20 → 52.40"; "Added transaction", "Corner
   Market · 45.20 · from Everyday Checking to Groceries · 12-14-2026" (dates in the chosen
   style).
2. The window of the change shows Amount 45.20 and 52.40, and lines before and after.
   "Show unchanged fields" adds Date and Payee. The window of the delete shows every field
   the transaction held, and no **Open in register**.
3. A change of payee, memo, date and category shows two changes and "and 2 more changes";
   the window shows all four.
4. Pay of 2,000.00 reads "from Salary to Everyday Checking"; a four-line transaction reads
   "to 3 accounts".
5. Undo the delete: a new row "Undid: Deleted transaction" with the transaction's details,
   and "Undone" on the delete. Redo: the badge goes, and a "Redid: …" row is added.
6. Rename account Dining to Restaurants: "name Dining → Restaurants". An older transaction
   to it now reads "to Restaurants", and its window has the names line. Undo the only
   transaction ever made to another account, then delete that account: the undone entry
   still shows its name.
7. An entry stored at 2026-07-02T01:30:00Z shows 07-01-2026 21:30 in the America/New_York
   zone, and one at 2026-12-02T01:30:00Z shows 12-01-2026 20:30.
8. For every changing command in the registry, the title is not "Other change" and does
   not contain the command's name; the same for every session and migration record.
9. Buying 25 of XMPL at 41.20 reads "Bought investment", "XMPL · 25 at 41.20 · 1,030.00 ·
   Sample Brokerage · <date>". Setting opening holdings reads "Set opening holdings" with
   the number of holdings.
10. Importing a file of 3 new and 2 known transactions reads "Added import to books",
    "sample.ofx · 3 added, 2 skipped"; the window has the whole SHA-256, the 3
    transactions and one line for supporting records.
11. Reconciling with 5 ticks shows only the start and the finish; with **Show small steps**
    the ticks show too. A page still has 100 rows when small steps were left out of it.
12. With 250 entries, the page shows 100, then 200, then 250, and then **Show older** is
    gone. With the AI filter on, an assistant's entry older than the newest 200 is found.
13. In a book with a connection, a picture, phone capture and a 1099 recipient, neither
    command's result holds a token, secret reference, picture data, PIN, whole bank
    account number or taxpayer number.
14. A record with a changed field that isn't in the field list says "Other details
    changed." and doesn't name it.
15. After the page has been drawn once, ten more draws and opening the filter's tooltip
    call no command. Opening a window calls `history.detail` once.
16. An entry with no copies, and one with damaged copies, show as rows; the others are
    not affected.
17. Row, Enter, Escape: the window opens and closes from the keyboard, and focus returns
    to the row. A row's accessible name is its time, title, details and who, with "undone"
    when it is.
18. **Open in register** selects the transaction in Everyday Checking.
19. The existing undo and redo tests pass unchanged.
20. Screenshots light and dark: `history`, `history-detail-changed`,
    `history-detail-import`.
21. With the pointer at the top, middle and bottom of a row, over a text and between two
    texts, for rows at the top, middle and bottom of the page, and again after scrolling:
    that row alone is highlighted, no tooltip shows even after the pointer rests there,
    and a click opens that row's details. The mouse pointer is a hand only over the word
    "Details" at the row's end.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
