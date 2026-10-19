# Spec: Desktop app (Phase 2c)

- **Area / module:** front end (`core`)
- **Spec writer:** Claude session 2026-10-18 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-10-18
- **Status:** draft

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Library docs | egui / eframe — https://docs.rs/egui , https://docs.rs/eframe | Immediate-mode GUI used by the the template project template |
| 2 | Library docs | egui_kittest — https://docs.rs/egui_kittest ; kittest — https://docs.rs/kittest | Headless UI tests driven through the accessibility tree |
| 3 | Design | MoneyKeep plan ("thin, swappable egui UI", "keyboard-first register"), AGENTS.md (front ends only call registry commands) | |
| 4 | Specs | `ledger-*.md`, `ledger-register.md`, `import-*.md`, `reconciliation.md`, `mcp-server.md` | Every screen action maps to an existing command |

The layout, visual design and wording below are MoneyKeep's own. No target product's
screens, screenshots, icons or terminology lists were consulted, and none may be.

## Purpose

A native desktop app (Windows, macOS, Linux) for everyday use: see balances, enter and
edit transactions quickly from the keyboard, review imports, and reconcile.

## Architecture

- New crate `crates/mc-ui`: egui widgets and view logic. Depends on `mc-core` and
  `mc-commands` only. No file or network IO.
- New crate `crates/mc-watch`: the watched-folder loop moved out of the CLI so the app
  and CLI share it. File IO allowed; no UI. The CLI's `watch` command uses it with
  unchanged behaviour.
- New app `apps/moneykeep-app`: the `eframe` binary `moneykeep-app`. Owns file
  dialogs, drag-and-drop, the per-user config file and threads. On Windows release
  builds it opens no console window.
- **Every change to a book goes through `Registry::invoke`** with actor `app`. The UI
  never writes SQLite, never computes balances, and never validates business rules
  itself: it shows what commands return. Undo/redo are `history.undo`/`history.redo`.
- Commands that may take long (`import.stage`, `import.commit`, registers over 5,000
  rows) run on a worker thread; the UI shows progress and stays responsive. Only one
  command runs against the book at a time.
- Per-user app config (recent books, window size, theme, density) lives in the
  platform config directory as JSON, never inside the book and never containing
  financial data.
- Layering rules in `xtask` are extended for the new crates; `rusqlite` stays in
  `mc-store` only.

## Visual design

- **Character:** calm, quiet, dense where it matters. Neutral warm-grey surfaces, one
  accent colour (deep teal, used only for focus, selection and primary buttons), and
  no gradients, stripes or decorative icons.
- **Numbers:** right-aligned in a monospaced face so digits line up; thousands
  separators; amounts that lower a displayed balance shown with a leading minus in a
  muted red; others in the normal text colour. Never colour alone: the sign is always
  shown.
- **Themes:** follows the system light/dark setting by default; user can force light
  or dark. Both meet WCAG AA contrast for text.
- **Density:** comfortable (default, 28 px register rows) or compact (22 px).
- **Fonts:** egui's built-in fonts (no extra font assets in Phase 2c).
- **Wording:** plain, short labels. Column and button names are MoneyKeep's own (see
  screens below).

## Screens

### Start screen (no book open)

"Create a new book" (name, base currency with USD default, save location via file
dialog), "Open a book…", and a list of recent books with their paths. A book that
fails to open shows the error and stays in the list with a "Remove from list" action.

### Main window

- **Top bar:** book name; Undo and Redo buttons (tooltips name the change, from
  `history.list`); "Import…" button; "Reconcile…" when a register is open.
- **Sidebar:** accounts grouped as *Cash & bank* (bank, cash), *Credit cards*,
  *Investments* (brokerage, security), *Other assets*, *Loans & other debts*, then a
  collapsed *Categories* group (income and expense), each account with its display
  balance. Groups show their total. Placeholder accounts show as headings; archived
  accounts are hidden unless "Show archived" is ticked.
- **Main area:** one of the views below. Navigation keeps a back/forward history.

### Home

Net worth (assets minus liabilities, display sign, base currency), a short list of
account balances by group, and an **Attention** list: staged import batches waiting
for review, open reconciliation sessions, and imported rows marked `needs_review`.
Each item opens the relevant view.

### Register (one account)

Columns: **Date**, **No.**, **Payee**, **Category** (the other account's full name,
"Split (n)" for split transactions, "Transfer: <account>" for asset/liability
counterparts), **Memo**, **Status** (blank, `c`, `r` shown as an empty circle,
half-filled circle and filled circle with an accessible label "uncleared",
"cleared", "reconciled"), **Decrease**, **Increase**, **Balance**. Column titles for
Decrease/Increase adapt to the account kind: bank and cash "Spent"/"Received";
credit card "Charge"/"Payment"; other kinds "Decrease"/"Increase".

- Data comes from `account.register` in pages; scrolling is virtualised so 100,000
  rows scroll smoothly.
- Voided rows are shown struck through and dimmed, with "Void" in the status column.
- Imported rows show a small "imported" marker with a tooltip.
- A filter field (Ctrl+F) narrows rows by payee/memo/category text, and a date-range
  picker narrows by date (both just change `account.register` arguments or filter the
  returned page; balances always come from the command).
- Footer: closing balance, cleared balance, reconciled balance.

**Entry row** (always last, or first in newest-first order):

| Field | Behaviour |
|---|---|
| Date | Defaults to the last date entered in this session, else today. `+`/`-` change by a day while focused. |
| No. | Free text |
| Payee | Autocomplete from `payee.suggest`; choosing a suggestion pre-fills Category and the amount from its last use (amount stays selected so typing replaces it) |
| Category | Autocomplete from `account.suggest`; "Split…" opens the split editor |
| Memo | Free text |
| Decrease / Increase | One of the two; typing in one clears the other |

Keys: Tab / Shift+Tab move between fields; **Enter** saves (`txn.create` or
`txn.update`); **Esc** cancels the edit; **Ctrl+N** focuses a new entry row; Up/Down
move the selection when not editing; **Enter** on a selected row edits it; **Space** on
a selected row toggles uncleared↔cleared (`txn.set_reconcile`; reconciled rows are not
toggled, a message explains why); **Delete** asks to confirm, then `txn.delete`.
**Ctrl+Z** / **Ctrl+Shift+Z** (and Ctrl+Y) undo/redo.

Errors returned by a command appear under the entry row in plain words (the command's
message), with the field it concerns highlighted when known. The row keeps its values.

**Row menu** (right-click or the "…" button): Edit, Split…, Mark cleared / uncleared,
Void / Unvoid, Reverse…, Delete, Copy as text, Open other account.

**Split editor:** a modal list of lines (category, memo, amount); shows "Left to
assign" live; "Save" is enabled only when the remainder is exactly zero; saving calls
`txn.create`/`txn.update` with all splits.

### Import review

Opened by "Import…" (file dialog filtered to `.ofx .qfx .qbo .qif .csv`), by dropping
a file on the window, or from Home's Attention list. The app reads the file and calls
`import.stage` with `content_base64` and the file name.

- Each section shows the bank's account description (e.g. "REVIEWBANK CHECKING ending
  6789"), an account picker, and "Remember for future files" (default on), calling
  `import.map_account`.
- Rows table: Date, Payee, Memo, Amount, **What will happen** (chip: *New*, *Matches
  existing*, *Already imported*, *Bank correction*, *Needs review*), Category (picker,
  shows "by rule: <name>" when a rule chose it), Skip toggle. Changing a category
  offers "Always use this for <payee>" (`make_rule`).
- A match row shows the existing transaction it matched; the user can choose a
  different candidate or "Add as new" (`import.set_row`).
- Footer: counts per chip; **Add to books** (`import.commit`, disabled while any
  section is unresolved) and **Discard** (`import.discard`). After commit, the view
  offers "Reconcile now" if a statement balance was captured.
- CSV without a profile: the profile editor opens with the suggested profile filled in
  and a live preview of the first five parsed rows; saving calls `csv.profile_save`
  and re-stages.

### Reconcile

- Start dialog: account, statement date, statement balance; or pick a captured
  statement (`reconcile.start`).
- Two lists side by side (narrow windows: stacked): money out and money in, each
  candidate with a checkbox (`reconcile.select`/`unselect`), cleared items pre-ticked.
- A footer that stays visible: statement balance, starting balance, ticked total,
  **Difference** (large; zero shown as "Balanced").
- **Finish** enabled only when balanced (`reconcile.finish`). "Finish with an
  adjustment…" asks for the adjustment account and confirms the amount. "Cancel
  reconciliation" discards the session.
- Reconciliation history per account with "Undo last reconciliation".

### Accounts

A tree of all accounts with create, edit, move (drag or "Move to…"), archive,
unarchive and delete actions (`account.*`). The new-account dialog asks for name,
kind (a friendly list mapping to type + subtype), parent, and an optional **opening
balance and date**, which creates a transaction against the Opening Balances account.
Errors from commands are shown in the dialog.

### Settings

- **Features**: every module from `module.list` with its description and an on/off
  switch (`module.enable`/`module.disable`); refusals (e.g. a required module) are
  shown next to the switch. Turning a module off says it hides features without
  deleting data.
- **Import**: match window (days), auto-commit, watched folder (folder picker) and
  "Watch while MoneyKeep is open" (runs `mc-watch` on a background thread with actor
  `watch`; the Attention list updates when files arrive).
- **Display** (per user, stored in app config): theme (system/light/dark), density.

### History

`history.list` as a readable list (time, who, what), with Undo and Redo buttons.

## Accessibility and keyboard

- Every interactive element has an accessible name (AccessKit via egui), which the UI
  tests also use.
- Everything in the register, import review and reconcile views is reachable without a
  mouse.
- Focus is always visible.

## Out of scope for 2c

Budgets, reports beyond balances, scheduled transactions, investments, business
modules' screens, encryption, the web (wasm) build, and the the template project-style JSON
control channel (MCP already gives agents full control).

## Acceptance tests

Automated with `egui_kittest` against the real views and an in-memory or temporary
book, finding widgets by accessible name. Screenshot snapshots, if added, are optional
and not required in CI.

1. Start screen: create a book with name and currency; the main window shows the book
   name and the Opening Balances account.
2. New account dialog with opening balance 1,000.00 creates the account and the
   opening transaction; the sidebar shows 1,000.00.
3. Register entry from the keyboard only: type date, payee, category (via
   autocomplete), amount in Spent, press Enter; the row appears with balance 950.00 and
   the entry row is ready for the next one.
4. Payee autocomplete pre-fills category and amount from the last use.
5. An invalid entry (unknown category) shows the command's error under the row and
   keeps the typed values.
6. Space toggles a selected row's status uncleared→cleared and back; a reconciled row
   is not toggled and a message explains why.
7. Split editor: Save stays disabled until "Left to assign" is 0.00; saving creates a
   three-split transaction shown as "Split (2)".
8. Ctrl+Z undoes the last entry and the balance returns; Ctrl+Shift+Z redoes it.
9. Void shows the row struck through with an unchanged running balance.
10. Import review: staging `examples/fixtures/ofx/checking-v1.ofx` shows the account
    description, the account picker, chips for each row and counts; mapping the account
    and pressing "Add to books" commits; re-importing shows every row as "Already
    imported".
11. Changing a row's category during review with "Always use this" creates a rule
    (visible through `rule.list`).
12. Reconcile: ticking items updates Difference live; Finish is disabled until
    Balanced; finishing marks the splits reconciled (filled circles in the register).
13. Settings: switching Estimates on then off works; switching off Estimates while
    Progress invoicing is on shows the refusal message.
14. The sidebar groups accounts correctly and shows group totals; Home's net worth
    equals assets minus liabilities.
15. A busy book (another writer holds it) shows a clear "book is busy" message rather
    than failing silently.
16. The app never calls SQLite directly: a layering test confirms `moneykeep-app` and
    `mc-ui` do not depend on `rusqlite` (already enforced by xtask; add the rule).
17. `moneykeep watch` (CLI) still passes its existing tests after moving to `mc-watch`.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above

## Revision 2 — review findings (2026-10-19)

The spec writer ran the release build on a virtual display (Xvfb, software OpenGL)
against a demo book and found layout problems the behaviour tests did not catch. These
rules are added; where they differ from the text above, this section wins.

### Layout rules

1. **Everything fits.** At every window size from 1000×700 logical pixels up, the
   register's Balance column, the entry row's save button and every import-review
   column are fully inside the window without horizontal scrolling. Payee, Category and
   Memo columns shrink first and truncate with an ellipsis; the full text is in a
   tooltip and in the row's accessible name. Date, No., Status and the amount columns
   never shrink below their content.
2. **Alignment.** Text cells are left-aligned, amounts and balances right-aligned,
   status centred. Each column header is aligned the same way as its cells and spans
   exactly its column (one shared column layout for header, rows and entry row).
3. **Readable sizes.** No text smaller than 12 logical points anywhere (chips, setting
   descriptions, sidebar subtotals included).
4. **One focus ring.** Exactly one widget shows keyboard focus at a time.
5. **Navigation highlight.** The top bar highlights the current view (Register,
   Reconcile, Import review, Accounts, History, Settings, Home); views not in the top
   bar highlight nothing.

### Screen changes

- **Start screen:** a centred column (max 560 px wide): the app name, "Create a new
  book", "Open a book…", then recent books shown as book name (from the file name,
  without extension) with the folder in smaller text beneath, not the raw full path.
- **Sidebar:** remove the second, smaller "… total" line under each group heading (the
  heading already shows the total). The *Categories* group shows **no** total (adding
  income and expenses together is meaningless); it lists *Income* and *Expenses*
  sub-headings, each with its own total.
- **Register entry, payee suggestions:** suggestions appear as a dropdown list directly
  under the Payee field (up to 8). Down/Up move the highlight, Enter or Tab accepts the
  highlighted suggestion (the first one by default), Esc closes the list. Same pattern
  for Category suggestions.
- **Import review:**
  - One table with columns Date, Payee, Memo, Amount, **What will happen**,
    **Category**, **Skip**. Every row is one line high.
  - A *Matches existing* row shows, in the Category column, "Matches <date> <payee>
    <amount>" (truncated as needed) and a small "Add as new instead" link. Nothing is
    stacked.
  - The Category cell is a single searchable account picker; the separate "Use"
    button is removed. Choosing a category is applied immediately (`import.set_row`)
    and offers "Always use this for <payee>" as a small checkbox next to it.
  - Before the section's account is chosen, rows show "Choose an account first" in
    *What will happen*, and the Skip boxes are shown unticked and disabled.
  - Chips use the normal text size with a subtle background, one colour per kind.
- **Reconcile start:** statement date defaults to today; fields show their format as
  hint text ("YYYY-MM-DD", "e.g. 1,234.56"); if captured statements exist for the
  account, a "Use statement from <file> (<date>, <balance>)" choice appears above the
  fields.

### Additional acceptance tests

18. At 1000×700 and 1200×800, the register's "Balance" header, the entry row's save
    button and the import review's "Skip" header have bounding boxes fully inside the
    window (kittest node bounds).
19. For each register and import-review column, the header's horizontal span overlaps
    its first data cell's span, and amount cells are right-aligned within their column.
20. The sidebar has no "… total" sub-line, the Categories group has no total, and it
    shows Income and Expenses sub-totals.
21. Typing "Co" in the entry payee shows a suggestion list; Down then Enter fills
    "Costco"; Tab on a fresh "Co" accepts the first suggestion.
22. A matched import row is the same height as other rows and offers "Add as new
    instead".
23. After saving an entry, exactly one widget has focus.
24. With Reconcile open, the top bar's Reconcile item (or no item) is highlighted, not
    Home.
25. No rendered text in any view is smaller than 12 points (walk all text shapes in a
    frame for each view).
26. Optional, not in CI: a screenshot of each main view at 1200×800 in light and dark
    themes, stored as test artefacts for human review.

## Revision 3 — second review (2026-10-19)

The spec writer re-ran the release build (Xvfb, 1200×800, demo book) after revision 2.
Start screen, register layout, sidebar and payee suggestions now meet revision 2. The
items below remain. Where they differ from the text above, this section wins.

- **Import review, Category column.** The cell's contents must fit its column: today
  the "Always use this" checkbox label is clipped ("Alway") and runs under the Skip
  column, and a *Matches existing* row's "Add as new instead" link is pushed out of
  view by the match text. Give the column a fixed share of the table width; inside it,
  the picker shrinks first, the checkbox label reads "Always" with the full "Always use
  this for <payee>" as tooltip and accessible name, and the match text truncates so
  the link is always fully visible.
- **Reconcile start.** Show "Or enter the statement's closing date and balance:" only
  when a captured-statement choice is shown above it; otherwise the fields stand alone
  under the heading. Label/field pairs are laid out in a grid so the fields share one
  left edge.
- **Accounts view.** A tree grouped like the sidebar (Cash & bank, Credit cards, …,
  Income, Expenses), indented by parent. Each row: name (left), friendly kind label
  ("Bank", "Credit card", "Opening balances" — never the internal type slug), balance
  (right-aligned, currency scale), and the "…" actions button in one aligned column.
- **Unresolvable start view.** If `MONEYKEEP_VIEW` (or any navigation) names a view
  that needs an account and none is given or it does not resolve, open that view with
  an account picker, or show a plain-words message ("Choose an account to reconcile");
  never a raw command error such as `not found: … ""`.
- **Category suggestions after pre-fill.** When choosing a payee pre-fills the Category,
  do not reopen the Category suggestion list until the user types in that field.

### Additional acceptance tests

27. Import review at 1000×700 and 1200×800: for every row, each widget in the Category
    cell has a bounding box inside the Category column, and a matched row's "Add as new
    instead" link is fully visible.
28. Reconcile start for an account with no captured statements contains no text
    beginning "Or ".
29. The Accounts view shows no internal type slug (`credit-card`, `opening-balances`,
    …) and each account's balance cell is right-aligned.
30. Starting with `MONEYKEEP_VIEW=reconcile` shows no error banner.
31. Typing "Co" in the entry payee, Enter, then Tab leaves exactly one widget focused,
    and a pre-filled Category shows no open suggestion list.
