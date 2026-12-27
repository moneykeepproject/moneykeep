# Spec: Certificates of deposit, and bonds and CDs from SnapTrade

- **Area / module:** `investments`, brokerage feeds
- **Spec writer:** Claude session 2026-12-26 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-12-26
- **Status:** draft
- **Amends:** `investments-core.md` (valuation), `investments-options-bonds-crypto.md` (bond
  terms, actions, Attention), `import-investments.md` (revisions 2 and 4),
  `connectivity-brokerage.md` (SnapTrade mapping), `opening-balances.md` (holdings step).
  Where they differ, this spec wins.
- **Build after:** `retirement-accounts.md`

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Vendor doc | SnapTrade, "List all account positions" — https://docs.snaptrade.com/reference/Account%20Information/AccountInformation_getAllAccountPositions (read 2026-12-26) | Instrument kind `bond` or `other` for "bonds and other mapped security positions"; `symbol`, `raw_symbol`, `description`, `figi_instrument`. `price`: "Last known market price per share"; `cost_basis`: "Book price or average purchase price for the position". **No field for maturity, rate, face value or CUSIP, and no statement of how bonds are counted or priced** |
| 2 | Vendor doc | SnapTrade, "List account activities" — https://docs.snaptrade.com/reference/Account%20Information/AccountInformation_getAccountActivities (read 2026-12-26) | `units`, `price`, `amount`, `type`. No type for maturity or redemption; nothing about bond units |
| 3 | Government | IRS Publication 550 — https://www.irs.gov/publications/p550 | Interest paid at intervals of a year or less is taxable when received or available; interest deferred for more than a year follows the original issue discount rules |
| 4 | Spec | The specs amended above; `scheduled-transactions.md`; `retirement-accounts.md` | |
| 5 | Observation | Owner's broker file, recorded in `import-investments.md` revision 2 | CD symbol is its CUSIP; quantity is face, price per 100; description such as `HARBOR BANK 4.35%27CD FDIC INS DUE 04/15/27US` |
| 6 | Owner | Decision 2026-12-26: rate, maturity and reminder for CDs; hold a CD at cost or face value even when SnapTrade sends a price; SnapTrade bonds and CDs no longer proposed as Stock. Decision 2026-11-06: premium and discount are not amortised | |
| 7 | Observation | MoneyKeep's own code, 2026-12-26 | Every SnapTrade security is proposed as `stock`; positions of kind `other` are skipped; bond terms can be given only when the security is created |

No target product was observed.

**Not known:** how SnapTrade reports a broker's CDs. The rules in part C therefore work
from the numbers received and ask when they can't tell.

## Purpose

Hold a CD to maturity without its value moving with market prices, know what it pays and
when it matures, and have bonds and CDs arrive from SnapTrade with the right kind,
quantity and value.

## Behaviour

### A. CD details

A CD's quantity stays its **face amount in dollars** and its price stays **per 100 of
face**. A `cd` security gains these fields, all optional:

| Field | Rules |
|---|---|
| `coupon_rate` | Yearly rate in percent, 0 or more, up to 4 decimals (same argument as bonds) |
| `maturity` | Date |
| `payments_per_year` | 1, 2, 4, 12, or 0 = all interest at maturity. No default: not given means not known |
| `issued` | Date, on or before `maturity` |
| `first_payment` | Date, on or before `maturity` |
| `hold_at` | `cost`, `face` or `market` (part B) |

- `face_per_unit` and `tax` are refused for CDs. CD interest goes to the `Interest`
  account.
- **`security.update` accepts these fields**, and an empty value clears one (except
  `hold_at`). For bonds it accepts `coupon_rate`, `maturity`, `payments_per_year`,
  `first_payment` and `tax`; `maturity` can't be cleared.
- A bond that has no terms and has been used already counts its quantity in dollars of
  face. Adding terms to it must not change any value: its face per unit is 1, and
  another `face_per_unit` is refused. `face_per_unit` can't change once a bond with terms
  has been used.
- Changing the kind to `cd` keeps the quantity and the stored prices. Changing a used bond
  whose face per unit is not 1 to `cd` is refused ("its quantity counts bonds, not
  dollars"). Changing a CD to `bond` keeps rate and maturity (face per unit 1) when
  maturity is set and `payments_per_year` is not 0; otherwise the bond has no terms.

**Actions.** `inv.bond_buy`, `inv.bond_sell`, `inv.bond_interest` and `inv.bond_redeem` accept
CDs, with or without details; `units` is the face amount (up to 2 decimals). For
`inv.bond_redeem`, units default to all held, price to 100 and date to the maturity
(required when none is set). The core actions keep working for CDs.

**Interest reminders.** `inv.bond_reminders` accepts a CD with a rate above 0, a maturity
and known payments:

- Payments 1, 2, 4 or 12: as for bonds, amount = face × rate ÷ 100 ÷ payments. No reminder
  is dated on or before `issued` (without it, the acquired date of the earliest open lot),
  because a new CD pays nothing on its first day. As for bonds, none is dated before
  today.
- Payments 0: one reminder on the maturity date, amount = face × rate ÷ 100 × days ÷ 365,
  days counted from `issued`, else from the acquired date of the earliest open lot.
- Amounts round to cents. They are estimates (banks may count days differently), so the
  form says "Check the amount against your statement", and the amount can be changed when
  entering it.
- Anything missing is refused, naming what to add.

**Maturity reminder.** From its maturity date, a CD still held shows in Home → Attention:
"<name> matured — record the redemption", opening the redemption form as for bonds. It goes
away when nothing is held. One line per account holding it.

### B. What a CD is worth in the books

`hold_at` decides the CD's **carried value** on every date:

| `hold_at` | Carried value |
|---|---|
| `cost` | Remaining cost basis of the open lots |
| `face` | Quantity × 100 ÷ 100, i.e. the face amount |
| `market` | Quantity × latest price ÷ 100; with no price, face value (today's behaviour) |

- **Default:** `cost` for a CD created from now on, and for a security whose kind is
  changed to `cd`, unless the call names another. A CD already in the book without the
  field is `market`, so no figure changes on update.
- The choice belongs to the security, applies to every account and every date, and is an
  ordinary undoable change.
- Carried value is used **wherever a holding's value is used**: holdings, weights, account
  and overall totals, unrealised gain, `inv.lots`, net worth, the accounts list,
  dashboards, and performance (including securities moved in or out). A CD at cost or
  face is not "unpriced", "no price" or "valued at cost" in those reports' notes.
- `report.balance_sheet` does not change: it adds up ledger values, so it shows every
  security, CDs included, at cost basis whatever `hold_at` says.
- Prices from feeds, files and typing are **still stored**. When a price exists on or
  before the date, a holding at cost or face also returns `quoted_value` (quantity × price
  ÷ 100) and `quoted_date`. These are for information and enter no total.
- A holding row returns `hold_at`, and `price_note` "at cost" or "at face value".
- Realised gains don't depend on `hold_at`. Withdrawals of holdings in
  `retirement-accounts.md` §3 keep using the latest price, else basis.
- The opening balance wizard compares its total with the broker's, so its Check step uses
  the quoted value when there is one.

**Opening balances.** The wizard's holdings step offers kind CD with rate and maturity.
Where it would record a holding at market value for lack of a cost basis (retirement
accounts, "I don't know yet"), a CD is recorded at **face value** instead, so it matures
without an artificial gain. The "Basis needed" flag works as before.

**Below or above face.** A CD's row shows "Bought above (below) face by X" as bonds do. At
redemption the difference is recorded as a gain or loss (source 6). When it isn't zero, the
redemption form adds: "Your tax form may report this as interest. Compare it with your
1099."

### C. Bonds and CDs from SnapTrade

#### C1. Which kind

SnapTrade's instrument kind is kept. For each SnapTrade security, the first rule that
applies gives the proposed kind:

1. It resolves to a security in the book: that security's kind (see C4).
2. It **looks like a CD:** the instrument kind is `bond`, `other` or not given, and the
   description contains `CD` or `CDS` with no letter directly before or after it
   (`4.35%27CD FDIC` matches, `CDW CORP` does not), or "certificate of deposit" in any
   case → `cd`.
3. The instrument kind is `bond`, or the activity's symbol type code is `bnd` → `bond`.
4. No kind is given and the symbol is a CUSIP (nine letters or digits, at least one digit,
   correct check digit) → `bond`, needs review.
5. Otherwise as today.

- Activities carry no instrument kind, so an activity uses the kind of the position with
  the same identity in the same sync.
- A position of kind `other` that rule 2 accepts is imported. Other positions of kind
  `other` stay in the "not imported" note.
- When the symbol is a CUSIP it is also stored as the security's `cusip`. Matching to the
  book then follows the usual order.
- The review shows the proposed kind and lets the user change it, as today.

#### C2. Quantity and price

MoneyKeep needs the face amount and a price per 100. For a security of kind `bond` or `cd`,
each activity with units, price and amount is read in the first way below whose expected
amount is within 10 % of |amount|, after taking off the fee:

| Way | Expected amount | Face amount | Price per 100 |
|---|---|---|---|
| Face, per 100 | units × price ÷ 100 | units | price |
| 1,000-dollar bonds, per 100 | units × price × 10 | units × 1,000 | price |
| Face, per 1 (price up to 2) | units × price | units | price × 100 |
| 1,000-dollar bonds, in dollars (price 500 or more) | units × price | units × 1,000 | price ÷ 10 |
| 100-dollar units (price between 2 and 500) | units × price | units × 100 | price |

- **The amount is always used as given**, so cash matches the broker. If it differs from
  the expected amount and fee by more than 0.05, the row is needs review with "The amount
  differs from quantity × price by X. It may include accrued interest."
- A sale or redemption without a price: price = amount × 100 ÷ face amount, using the way
  already known for the security.
- No way fits, or the units, or a needed way, are missing: needs review with "MoneyKeep
  can't tell how this bond or CD is counted", showing the units, price and amount
  received. The review accepts a face amount and a price per 100.
- The way found (or worked out from the user's correction) is remembered per connection
  and security, and used for that security's positions, transfers and later activities.
  If a later activity clearly fits another way, that activity uses the new one, needs
  review, and the memory changes only when it is committed.

**Positions** have no amount, so their way is found in this order:

1. The remembered one, or the one an activity in the same sync just gave.
2. The one that makes the position equal the book's quantity in that account.
3. From the price alone: up to 2 → face, per 1; 500 or more → 1,000-dollar bonds in
   dollars; between 2 and 500 with units of at least 1,000 → face, per 100.
4. Otherwise unknown: no price is stored, and the holdings check shows the holding as "Can't
   compare: SnapTrade reports <units> at <price>", not as a difference.

The holdings check, stored prices and cash-equivalent values use the converted figures. A
book bond with a face per unit compares face amounts, not units, and its rows are converted
to units; a face amount that isn't a whole number of units needs review.

**Cost of shares transferred in.** `cost_basis` is documented as an average price, but
users of such feeds report totals. For a bond or CD: if it is between one fifth and five
times `price`, it is a price in the same way as `price`; else if it is between one fifth and
five times the position's converted market value, it is the total cost; else (or when it is
0) the row needs review and asks for the cost.

#### C3. Rate and maturity from the description

When proposing a new CD or bond, from any feed or file, MoneyKeep reads the description:

- **Rate:** a number of up to 4 decimals directly before `%`, between 0 and 25.
- **Maturity:** a date `MM/DD/YY` or `MM/DD/YYYY` after `DUE`, `MAT` or `MATURES`; two-digit
  years are 20YY.

Each is filled in only when exactly one value is found. The review shows both as editable
fields marked "from the description". How often it pays is never guessed. A bond gets
terms only when both are present, with face per unit 1; its payments default to 2, as
today, and are shown for checking.

#### C4. Securities already recorded as Stock

When SnapTrade reports a bond or CD (rules 2 and 3 of C1) and the matching security in the
book is `stock` or `other`:

- Nothing is changed by itself. Its price is not stored in that sync.
- Home → Attention shows "<name> looks like a CD (bond) but is recorded as Stock", which opens
  Edit security with the kind and any C3 details filled in, to check and save. The line can
  be dismissed for that security.
- Saving changes the kind and value at once. Transactions keep their quantities and
  amounts. If the book's quantity isn't the face amount SnapTrade's figures give, the form
  says so ("MoneyKeep has 25; SnapTrade's figures suggest a face amount of 25,000. Correct
  the purchase first.") and Save stays available.

#### C5. Maturity

SnapTrade documents no type for a maturity. A `SELL` of a CD or bond is an ordinary sale. A
type MoneyKeep doesn't know stays in **Not recorded** (`connectivity-brokerage.md`
revision 4), from which it can be recorded as `bond_redeem`; for a CD or bond past its
maturity that is the action offered first.

### D. Desktop

- **New and Edit security**, kind CD: Rate %, Maturity, Interest paid (Monthly, Every 3
  months, Twice a year, Once a year, At maturity, Not sure), Issued, and **Value it at**
  (What I paid / Face value / Market price) with the hint "Market price moves with interest
  rates. The other two stay steady until it matures." Edit security shows a bond's rate,
  maturity, payments and tax as well.
- **Holdings:** Details shows "4.35% · face 25,000.00 · 04/15/2027". For a CD at cost or
  face with a quoted value, the value cell's second line (or tooltip in narrow windows)
  shows "Market 24,625.00 on 12/24/2026".
- The register's action group **Bond…** becomes **Bond or CD…**. For a CD, the quantity is
  labelled "Face amount", and the buy form offers the interest reminders as for bonds.
- All dates use the user's date format.

## Ledger effect

None from details, `hold_at` or a kind change. Actions post as already specified.

## Settings

None. Security fields as above; the way of counting is kept with the connection.

## Edge cases

- A callable CD redeemed early: `inv.bond_redeem` with its date and price.
- A partly redeemed CD keeps the rest at its remaining basis, or face.
- With `hold_at` `cost`, a CD whose basis is flagged Basis needed is carried at that
  placeholder and keeps the flag.
- Bonds always use market prices; `hold_at` is refused for them.
- A CD with deferred interest running more than a year may be taxed yearly before it is
  paid (source 3). MoneyKeep records interest when paid; the "At maturity" choice shows
  "Your bank may report interest each year on Form 1099-OID."
- A CD bought by an account in another currency stays unsupported, as today.

## Acceptance tests

CD details and actions. **Test CD:** 25,000 face bought at 99.20 (24,800.00) on 2026-10-15,
rate 4.35, maturity 2027-04-15, payments 2.

CD1. Creating it returns the fields and `hold_at` `cost`; `face_per_unit`, `tax`, an
     issue date after maturity and 5 decimals in the rate are refused.
CD2. `security.update` on a used CD without details adds rate and maturity; basis,
     quantity and transactions are unchanged; undo removes them.
CD3. Reminders from 2026-10-16: one, on 2027-04-15, for 543.75. A 10,000.00 CD at 4 %
     paying at maturity, issued 184 days before it: 201.64. With payments not known:
     refused, naming them. The Test CD bought and issued on 2026-10-15, with reminders added
     that day, also gets only the one on 2027-04-15.
CD4. On 2027-04-14 there is no Attention line; on 2027-04-15 there is one.
     `inv.bond_redeem` with only account and security posts 25,000.00 cash on 2027-04-15,
     gain 200.00, and the line goes.
CD5. A used bond without terms, 10,000 at 98 (9,800.00): adding a rate and maturity leaves
     its value 9,800.00; `face_per_unit` 1,000 is refused.
CD6. A Stock with 25,000 units bought for 25,000.00 and price 100 shows 2,500,000.00;
     changed to `cd` it shows 25,000.00, `hold_at` `cost`.

Value:

CD7. Test CD with a SnapTrade price of 98.50 on 2026-12-24: carried 24,800.00 at `cost`,
     25,000.00 at `face`, 24,625.00 at `market`; unrealised gain 0.00, 200.00, −175.00.
     `quoted_value` is 24,625.00 with its date for the first two.
CD8. Net worth, account total and performance end value use the same figure as holdings for
     each of the three; none lists the CD as unpriced. The balance sheet shows 24,800.00
     for all three and still balances.
CD9. A CD stored before this change (no `hold_at`) values as before: market with a price,
     face without. (`import-investments.md` tests 13, 23 and 24 hold for `market`.)
CD10. Opening wizard, retirement account, CD of 10,000 face with price 98: basis
     10,000.00; redemption at 100 gives gain 0.00.

SnapTrade (fake server):

CD11. A position of kind `bond`, "HARBOR BANK 4.35%27CD FDIC INS DUE 04/15/27US": proposed as
     `cd`, rate 4.35, maturity 2027-04-15, payments empty. "US TREASURY 4.35% DUE 05/15/35"
     of kind `bond`: proposed as `bond`. "CDW CORP" of kind `stock`: `stock`.
CD12. The same CD with kind `other` is imported; another `other` position is in the "not
     imported" note.
CD13. A BUY activity of that CD, with no kind of its own, is proposed as `cd` through the
     position.
CD14. BUY amounts of −24,800.00 sent as (25,000 at 99.20), (25 at 99.20), (25,000 at 0.992),
     (25 at 992) and (250 at 99.20) each stage face 25,000 at 99.20, cost 24,800.00,
     without review.
CD15. 25,000 at 99.20 with amount −24,950.00: cost 24,950.00, needs review, difference
     150.00. 25,000 at 99.20 with amount −1.00: "can't tell".
CD16. After (25 at 99.20) is committed, a position of 25 at 98.50 agrees with the book's
     25,000 and stores price 98.50. On a new connection, with nothing in the book, a
     position of 25 at 98.50 is "Can't compare" and stores no price.
CD17. Transfer in of 25,000 face, price 98.50: `cost_basis` 99.20 → basis 24,800.00;
     24,800 → 24,800.00; 0 → needs review.
CD18. The CD is in the book as Stock: the sync stores no price and changes nothing;
     Attention offers the fix; saving it gives kind `cd` with rate and maturity; the next
     sync stores the price and shows no line.
CD19. A SELL of 25,000 on the maturity date, amount 25,000.00, no price: sale at 100, gain
     200.00. An unknown type for the matured CD is in Not recorded, and
     `inv.record_row` with `bond_redeem` closes it; the next sync classes it duplicate.
CD20. Stocks, ETFs, funds and options from SnapTrade stage exactly as before.

Desktop:

CD21. Edit security on a CD shows its details; changing Value it at to Face value updates
     Holdings, with the market line shown; Undo restores it.
CD22. The Attention line of CD4 opens the redemption form with face 25,000, price 100 and
     the maturity date, and shows the note about the 200.00 difference.

Taxes (with `retirement-accounts.md`):

CD23. The same CD in a retirement account and in a taxable one, each paid 543.75 and
     redeemed: the Tax summary counts 543.75 interest and 200.00 gain once, and lists the
     other pair as left out.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
