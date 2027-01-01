# Spec: Recurring invoices

- **Area / module:** `recurring-invoices` (requires `invoicing`); extends schedules (`core`)
- **Spec writer:** Claude session 2027-01-01 (spec-writer role; no target or prior-art source read)
- **Date:** 2027-01-01
- **Status:** reviewed — choices R1–R5 accepted as recommended by the owner, 2027-01-01

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Owner | Request, 2027-01-01 | Write the recurring invoices spec |
| 2 | Spec | `scheduled-transactions.md` | Recurrence, occurrences, enter, skip, `run_due`; used unchanged unless said here |
| 3 | Spec | `subscriptions.md` revision 2 | Schedules that create a bill: the pattern followed here |
| 4 | Spec | `business-sales.md` | Invoices, terms, items, sales tax, numbering, posting |
| 5 | Spec | `business-dimensions.md`, `projects.md` | Class, location, fund, project; document templates; billable costs |
| 6 | Spec | `release-0.1.12.md` Part C | Planned and available modules |
| 7 | Spec | `app-desktop.md` revision 14, `history-page.md`, `mcp-server.md` | Sales screens, History titles, AI access |
| 8 | Textbook | OpenStax, *Principles of Accounting, Volume 1*, ch. 3–4 | A sale on account is recorded when the invoice is issued |
| 9 | Existing code | MoneyKeep 0.1.12 (`6f0f11d`) | How schedules and invoices are stored |

No target product was observed. Every name, number and amount below is invented.

## Purpose

A business that bills the same customer on a pattern (monthly hosting, quarterly
bookkeeping, yearly dues) writes the invoice once. MoneyKeep then reminds the user, or
prepares the invoice, each time it is due.

## Owner choices

The spec is written with the recommended answer to each.

| # | Question | Recommended |
|---|---|---|
| R1 | What happens when an invoice is due? | The user chooses for each one: **Remind me** (default), **Create a draft**, or **Create and finalise** |
| R2 | If the book wasn't opened for a long time, are all the missed invoices created? | Only those dated in the last 31 days. Older ones wait for the user |
| R3 | When an item's price changes, do later invoices change? | A price typed on the line stays. A line with its rate left empty uses the item's price on the day the invoice is created |
| R4 | If an automatically created invoice is deleted, is it created again? | No. That date is marked skipped |
| R5 | Can text change by itself, such as the month's name? | Yes, with a few placeholders such as `{month}` |

## Behaviour

### A recurring invoice is a schedule

A schedule may have `creates: "invoice"` with an `invoice` in place of splits. Recurrence,
start, end, weekend rule, reminder days, pause, skip and the no-drift date rules are those
of `scheduled-transactions.md`. An occurrence's due date, after the weekend rule, is the
**invoice date**. This spec says "invoice date" so it isn't confused with the date the
customer must pay by.

The `invoice`:

| Field | Rules |
|---|---|
| `customer` | A customer; stored by id |
| `terms` | Optional; empty means the customer's terms when the invoice is created |
| `lines` | 1–500 lines as for `invoice.create`, including subtotal and discount lines. No `billable_items` |
| `tax_rate` | Optional, as for `invoice.create`: empty follows the customer, "" is no tax |
| `memo`, `message` | As for `invoice.create`. An absent message uses the default message when the invoice is created; "" means none |
| `class`, `location`, `fund`, `project` | Optional, as for invoices |
| `template` | Optional document template |
| `create_as` | `remind` (default), `draft` or `open` |

- There is no number, invoice date or pay-by date in it. Each invoice gets them when created.
- The name defaults to the customer's name. Two schedules may have the same name.
- The whole invoice is checked when the schedule is saved, by the rules of
  `invoice.preview`. A total below zero is refused; zero is allowed.
- `auto_enter` stays false for these schedules and giving it is refused: "Use create_as."
  `amount_kind` is `fixed`. `bill`, `investment` and splits are refused.
- What a schedule creates can't be changed later.
- Definition files may not carry `creates: "invoice"` in this version.

### What is fixed and what is current

When an invoice is created, MoneyKeep builds it by the normal `invoice.create` rules, so it
uses what is true **then**:

| From the schedule | Looked up when created |
|---|---|
| Customer, items or accounts, quantities, typed rates and amounts, typed descriptions, tags | Customer's name, address and tax-exempt status; tax rates' percentages; empty terms, rate, description and tax |
| | The next invoice number |

Changing a schedule never changes invoices already created.

### Placeholders

In line descriptions, the message and the memo:

| Placeholder | For the occurrence of 2027-02-01 |
|---|---|
| `{month}` | February 2027 |
| `{previous_month}` | January 2027 |
| `{next_month}` | March 2027 |
| `{year}` | 2027 |
| `{date}` | the invoice date, in the style invoice PDFs use |

- Months and the year come from the **nominal** date, so a weekend move never changes the
  month an invoice is for. `{date}` is the invoice date.
- Anything else in braces is left as typed.
- They are replaced once, when the invoice is created or its editor opens. Text that came
  from an item's description is not searched.
- If a text is too long after replacement, creating the invoice fails with the normal error.

### Creating the invoice

`schedule.enter` on such a schedule creates the invoice, dated the invoice date, and links
it to the occurrence.

- It is a draft for `remind` and `draft`, and open (posted) for `open`. An optional
  `create_as` of `draft` or `open` overrides this once.
- `entry_date` sets another invoice date; `memo` replaces the memo. `splits`, `payee` and
  `number` are refused.
- To change anything else first, use `invoice.create` with `from_schedule` {`schedule`,
  `date`}. The occurrence is marked entered by the invoice created, whatever was changed.
- An inactive customer is refused: "Acme LLC is inactive."
- Everything is one command, one audit entry and one undo, which also puts back the next
  invoice number.

An occurrence can be created before its date. An invoice already created or a skipped date
gives `conflict`, as for other schedules.

### Created by MoneyKeep

`schedule.run_due`, which the app calls when a book is opened, also handles active schedules
with `create_as` `draft` or `open`:

- It creates each pending occurrence whose invoice date is from 31 days before `today` up to
  `today`, oldest first, with actor `schedule`.
- **Older ones are not created.** They stay pending and overdue, and are returned in
  `held`, so nobody is sent six months of invoices without being asked.
- One that fails is reported and stays pending; the rest continue.
- Rows in `entered` carry `invoice`, `number` and `status`. A second run the same day
  creates nothing.
- MoneyKeep doesn't create invoices while the book is closed. The form says: "MoneyKeep
  creates them when you open this book."

### Afterwards

| The user | The occurrence |
|---|---|
| Voids the invoice | Stays entered |
| Deletes it, schedule on `remind` | Pending again |
| Deletes it, schedule on `draft` or `open` | Skipped, so it isn't created again when the book is next opened |
| Deletes the schedule | Invoices stay and lose the link |

`invoice.get` gives `schedule` {`id`, `name`} and `occurrence` for a linked invoice. This
works for drafts, which have no transaction.

A customer, item or tax rate used by a schedule can't be deleted, with the message used for
documents. The same check covers vendors, items and tax rates of bill schedules, which
0.1.12 misses.

### Turning the feature off

With `recurring-invoices` or `invoicing` off, these schedules are left out of
`schedule.list`, `schedule.upcoming` and `schedule.run_due`, and their commands are refused.
Nothing is deleted, and they return when it is turned on. Occurrences that passed in
between are then pending, under the 31-day rule.

The module becomes **available** (`planned` → available), which removes its Planned badge.

## Screens

### Sales → Recurring

A tab after **Invoices**, while the module is on.

- **New recurring invoice…** and a table: Name, Customer, Total, Repeats (the schedule's
  `summary`), Next invoice, When due (Remind me / Draft / Finalise), Status (Active, Paused,
  Ended), and **Create** and **Skip** for the next occurrence. Overdue dates are marked in
  words as well as colour.
- Pressing a row opens it for editing. With none, the tab says: "Nothing repeats yet.
  Create one here, or open an invoice and choose Make recurring…."
- When a total can't be worked out (an item was made unusable, say), the row shows the
  reason in place of the total.

### The form

The invoice editor's own layout, titled "Recurring invoice", without Number, Date, Due date
and the invoice buttons. Above the lines, a **Repeats** card has:

- **Name**, the recurrence controls of the Scheduled form, **First invoice**, **Ends**,
  and **If it falls on a weekend**;
- **When it's due**: **Remind me**, **Create a draft for me to check**, or **Create and
  finalise it**. The last says under it: "Posts to Accounts Receivable without asking.
  MoneyKeep doesn't send it to the customer.";
- **Remind me** days before;
- "Next invoices: Feb 1, Mar 1 and Apr 1, 2027", from `schedule.preview`.

Under the lines, one line of help names the placeholders, and the next invoice's text is
shown with them filled in when any is used. An empty rate shows the item's price as its hint,
with "current price when created". Buttons: **Save**, **Pause** or **Resume**, **Delete…**,
which asks first and says the invoices already created stay.

### Elsewhere

- **Invoice editor:** **Make recurring…** on a saved invoice opens the form filled in from
  it, with the first invoice one month after its date. An invoice made by a schedule shows
  "From recurring invoice Acme hosting, February 1, 2027", which opens it.
- **Create**, in Recurring, Scheduled or Home, opens the invoice editor filled in
  for that date, with placeholders replaced. Nothing is saved until **Save draft** or **Save
  and finalise**. It works the same for all three `create_as` values.
- **Scheduled:** these rows have the badge **Invoice**; the button says **Create**; Edit
  opens the form above. Account is Accounts Receivable, and the amount is the total.
- **Home:** overdue and due-soon counts include them. When opening a book created some, the
  message says "Created 2 invoice drafts" or "Created 2 invoices" with **Show**, opening
  Sales → Invoices. Failures are listed as for other schedules. Held ones add: "3 recurring
  invoices are more than 31 days old and were not created", which opens Recurring.
- **History:** titles "Added, Changed, Deleted, Paused, Resumed recurring invoice"; details
  of a run list the invoices with their numbers.

## Ledger effect

A schedule posts nothing. Creating a draft posts nothing. Creating an open invoice posts the
transaction of `business-sales.md` Part E, dated the invoice date.

`schedule.forecast` leaves these out: an invoice isn't money received, and the day the
customer pays isn't known.

## Settings

No new settings. It reads the `invoicing.*` and `sales-tax.*` settings that invoices use.

## Commands

| Command | Mutates | Change |
|---|---|---|
| `schedule.create`, `schedule.update` | yes | `creates: "invoice"`, `invoice` |
| `schedule.from_invoice` | yes | New: {`invoice`, `recurrence`, and the optional fields of `schedule.from_txn` except `amount_kind` and `auto_enter`, plus `create_as`}. Copies what `invoice.duplicate` copies, and the template. First date: the invoice's date plus one period |
| `schedule.invoice_args` | no | New: {`schedule`, `date`}. The arguments for `invoice.create` for that occurrence, placeholders replaced, with `from_schedule`. The editor uses it |
| `schedule.get`, `schedule.list`, `schedule.upcoming` | no | Customer, total and `create_as`; `list` gains a `creates` filter |
| `schedule.enter` | yes | `create_as`; creates an invoice |
| `schedule.run_due` | yes | As above; `held` |
| `invoice.create` | yes | `from_schedule` |
| `invoice.get`, `invoice.delete` | no, yes | Link; occurrence handling |

AI access treats them by the existing rules. Creating an open invoice needs what
`invoice.create` needs.

## Storage

**No migration.** The schedule record gains the optional `invoice`, and the occurrence
record the optional `invoice` id. The book's format version doesn't change, so other
programs that read MoneyKeep books keep working.

Older MoneyKeep versions open such a book, but don't know these schedules. They show one as
a scheduled transaction without an amount, and can't create anything from it. **Pausing or
resuming it there loses the invoice details**, because they write back only the fields they
know. So:

- a schedule with `creates: "invoice"` and no `invoice` must load without error. It is shown
  with "Its invoice details are missing. Edit it to enter them again.", and never creates
  anything;
- the release notes say not to change recurring invoices in an older version.

## Edge cases

- Day 31 monthly: Jan 31, Feb 28, Mar 31, as for every schedule.
- An invoice date in the closed period: creating fails with the normal error; it stays
  pending.
- Undoing a run removes its invoices and returns the dates to pending, so the next opening
  creates them again. To stop them, pause or skip.
- Two books' schedules are independent. The next number skips numbers already used.
- Sales tax turned off: invoices are created without tax, as for any invoice.
- Items turned off while lines name items: creating fails with the normal error.
- An invoice created early and then edited to another date stays linked to its occurrence.
- A paused schedule resumed after months: older dates are held; the user skips or creates
  them one by one.

## Acceptance tests

Setup: that of `business-sales.md` (Consulting 125.00 not taxable; Widget 19.99 taxable;
County tax 6.00 % + 1.25 %; Acme LLC, Net 30), with recurring-invoices on and the next number
1001. Schedule **A**: Acme LLC, Consulting × 10 and Widget × 3 with empty rates, monthly on
day 1 from 2027-01-01.

RI1. Saving A posts nothing and creates no invoice; its total is 1,314.32 and its summary
     "Monthly on the 1st". With the module off, creating it is refused.
RI2. `schedule.enter` on A for 2027-01-01: draft INV-1001 dated 2027-01-01, pay by
     2027-01-31, total 1,314.32, no transaction. The next occurrence is 2027-02-01. Again for
     the same date: `conflict`. One undo removes the invoice, the occurrence is pending and
     the next number is 1001.
RI3. A with `create_as` `open`: the invoice is open, and its transaction equals that of
     `business-sales.md` AT2, dated 2027-01-01.
RI4. `run_due`, today 2027-02-10, A on `draft`, nothing created yet: 2027-02-01 is created;
     2027-01-01 (40 days) is in `held` and pending. The same with today 2027-02-01: both are
     created, as INV-1001 and INV-1002 in date order. Actor `schedule`, one audit entry; a
     second run creates nothing and writes no entry.
RI5. `run_due` with A on `remind` creates nothing.
RI6. Widget's price becomes 24.99 before February: February's invoice uses 24.99, January's
     keeps 19.99. With 19.99 typed on the line, February's uses 19.99.
RI7. State tax becomes 6.50 % before February: February uses it. Acme becomes tax-exempt
     before March: March has tax 0.00.
RI8. Description "Hosting for {month}, billed {date}; {other}" for 2027-02-01 gives "Hosting
     for February 2027, billed (that date); {other}". `{previous_month}` for 2027-01-01 is
     December 2026. An item description containing `{month}` is unchanged.
RI9. Weekend `after`, day 1: the 2027-05-01 occurrence (a Saturday) makes an invoice dated
     2027-05-03 whose `{month}` is May 2027. Weekend `before`, for 2027-08-01 (a Sunday): dated
     2027-07-30, `{month}` August 2027.
RI10. `invoice.create` with `from_schedule` and a changed quantity marks the occurrence
      entered and links both ways; the schedule keeps its quantity.
RI11. Deleting a created draft: pending again on `remind`; skipped on `draft`, and `run_due`
      doesn't create it again. Voiding an open one leaves it entered.
RI12. Deleting the schedule keeps its invoices, without a link.
RI13. Deleting Acme, Widget or the County rate while only A uses them is refused. The same for
      the vendor and item of a bill schedule.
RI14. Refused when saving: splits with `invoice`; `auto_enter`; `billable_items`; a vendor who
      isn't a customer; a total below zero; changing `creates`.
RI15. Acme made inactive: `run_due` reports "Acme LLC is inactive." for A, still creates
      another customer's invoice, and A stays pending.
RI16. `schedule.from_invoice` on INV-1001 dated 2027-01-15, monthly: first date 2027-02-15,
      same lines, terms, tax, tags, message and template, without billable costs.
RI17. With the module off, `list`, `upcoming` and `run_due` leave A out; on again, A is
      unchanged.
RI18. End after 3, with one skipped: two invoices, then "Ended".
RI19. A forecast of Checking is the same with and without A.
RI20. A book with A has the schema version of 0.1.12. A record for A without `invoice` loads,
      shows the missing-details message, and `run_due` leaves it alone; other schedules work.
RI21. Screens: create A in the form and see its total and next dates; **Create** opens the
      editor filled in, and leaving it saves nothing; Save draft links it. **Make recurring…**
      fills the form. Scheduled shows the Invoice badge. Opening the book with one due on
      `draft` says "Created 1 invoice draft", and **Show** opens Invoices.
RI22. Settings → Features shows Recurring invoices without the Planned badge and with a
      working switch; the other four stay Planned.
RI23. `schedule.enter`, `run_due` and the history titles for ordinary and bill schedules are
      unchanged: their existing tests pass unedited.

`cargo xtask ci` passes, including `standalone`. The Recurring tab and the form pass the
text-size, narrow-window, keyboard and accessibility checks of the other Sales screens, with
screenshots in light and dark.

## Notes for the implementer

- Build in this order: schedule and commands; `run_due` and deletion rules; screens; docs.
- Keep `auto_enter` false in the stored record. An older version would otherwise try to enter
  these schedules on opening a book.
- Invoices must be built by the one function `invoice.create` uses. Don't copy its rules.
- Tests from `release-0.1.12.md` (TF15, TF16) list five planned modules; now four.
- Docs: release notes for the next version, `parity-checklist.md` (Recurring invoices: done),
  `known-limits.md`, and a revision note in `scheduled-transactions.md`,
  `business-sales.md` and `app-desktop.md`.

## Not in this version

- Sending invoices by email, or collecting payment.
- Creating invoices while the book is closed, or when the date changes while it stays open.
- Part-period amounts, price increases on a date, and billing recorded time or project costs.
- Recurring estimates, bills (already in Scheduled) and credit memos.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
