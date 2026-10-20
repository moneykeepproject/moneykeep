# Spec: Investment import (Phase 3b)

- **Area / module:** import + `investments`
- **Spec writer:** Claude session 2026-10-20 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-10-20
- **Status:** draft

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Standard | OFX 2.2 Specification (FDX, 2017), ch. 13 "Investments": §13.8 securities (`SECID`, `SECLIST`, `SECINFO`), §13.9.1 sign conventions, §13.9.2.2 `INVSTMTRS`, §13.9.2.3 `INVBANKTRAN`, §13.9.2.4 transactions (`INVTRAN`, `INVBUY`, `INVSELL`, the transaction aggregates, `REVERSALFITID`), §13.9.2.6 positions (`INVPOS`), §13.9.2.7 balances | Owner-supplied PDF |
| 2 | Standard | RFC 8259 (JSON), W3C XML 1.0, RFC 4180 (CSV) | Generic file syntax |
| 3 | Spec | `import-pipeline.md`, `import-ofx.md`, `import-csv.md`, `investments-core.md` | Batches, sections, fingerprints, review, CSV profiles, investment actions |
| 4 | Owner | Owner's broker offers CSV, JSON and XML downloads (2026-10-20); samples to follow | Built-in profiles for that broker are added in a later revision of this spec once samples arrive |

No target product was observed. Names and wording are MoneyKeep's own.

## Purpose

Bring a broker's transaction downloads into investment accounts through the same
stage → review → commit pipeline as bank files: no duplicates, securities recognised,
cost basis built by the normal investment actions, and a check that the book's
holdings agree with the broker's.

## Behaviour

Requires the `investments` module for investment sections; with it off, investment
sections are reported as skipped (as `import-ofx.md` does today) and nothing else
changes.

### Statement model additions

`import-pipeline.md`'s statement gains a section kind `investment` with:

- account identity (source key), currency, period, as-of date;
- **securities** found in the file: source security key (CUSIP or other id + id
  type, or ticker, or name), ticker, name, kind, optional price and price date;
- **investment rows**, each with: `external_id`, `date`, `action` (one of the
  `investments-core.md` actions: `buy`, `sell`, `dividend`, `reinvest`, `interest`,
  `fee`, `shares_in`, `shares_out`, `split`, `return_of_capital`, plus `cash` for
  plain cash movements and `reverse` / `unsupported`), source security key,
  `quantity`, `price`, `commission` (all transaction costs combined), `amount`
  (absolute cash total), dividend `kind`, split ratio, transfer basis and acquired
  date, `memo`, the original `raw` record, and a `notes` list;
- **positions** (security key, quantity, price, market value, as-of date) and
  **cash balance**, when the file has them.

### Staging, security resolution and classification

- **Section → account:** as for bank files, through `import_account_map`; the account
  must be a brokerage account.
- **Security resolution**, per source security key, in order: a stored mapping
  (`import_security_map`, saved on commit); an existing security with the same CUSIP;
  the same ticker (symbol); otherwise the security is **proposed as new** with the
  file's ticker (or a symbol derived from the name, flagged for review), name and kind
  (stock / mutual fund / bond / other from the file, else `stock`). The user can
  accept, edit, or map it to an existing security before commit.
- **Fingerprint:** `ext:` + account + `external_id` when present; otherwise `hash:` +
  account + SHA-256 of `date | action | security key | quantity | amount |
  occurrence`.
- **Classification:**
  1. *Duplicate* — the fingerprint is already on a transaction in the account.
  2. *Match* — an existing investment transaction in the account with no fingerprint,
     the same action and security, the same quantity and amount, and a date within
     the match window. Commit attaches the fingerprint.
  3. *Reverse* — a row whose source names a transaction being reversed (OFX
     `REVERSALFITID`): proposed as **void** the original (found by fingerprint); if
     the original is not in the book the row is skipped with a note.
  4. *Unsupported* — actions outside `investments-core.md` (options, short sales,
     sub-account journals, foreign currency): skipped, with the reason shown.
  5. *New* — everything else; flagged `needs_review` when a note says so (e.g. income
     type MISC, missing transfer basis).
- **Commit** runs the actions in date order (then file order) through the same rules
  as the `inv.*` commands, in **one command**: securities created, mappings saved,
  transactions created or matched or voided, lots replayed once. Undo reverses the
  whole commit. Rows created from a download start cleared (`c`), as bank rows do.
- **Prices:** security prices found in the file (security list or positions) are
  stored with their dates when the setting `import.store_prices` is on (default on);
  an existing price for the same day is not overwritten.
- **Positions check:** after staging, and again after commit, the statement's
  positions and cash are compared with `inv.holdings` for the account as of the
  statement's as-of date. Differences (security, book quantity, statement quantity;
  cash) are listed in the batch result; agreement says "Holdings agree with the
  statement". This is informational and never blocks commit.

### OFX investment statements (`INVSTMTRS`)

Parsing extends `import-ofx.md` (same SGML/XML handling, charset, date and amount
rules). `INVSTMTRS` sections are no longer skipped when the module is on.

- **Account:** `INVACCTFROM` (`BROKERID` + `ACCTID`), hashed into the source key; only
  the last four digits are shown, as for bank accounts.
- **Securities:** `SECLIST` entries (`STOCKINFO`, `MFINFO`, `DEBTINFO`, `OTHERINFO`;
  `OPTINFO` → unsupported) give `SECID` (`UNIQUEID` + `UNIQUEIDTYPE`, e.g. CUSIP),
  `TICKER`, `SECNAME`, `UNITPRICE` + `DTASOF`. The source security key is
  `UNIQUEIDTYPE:UNIQUEID`.
- **Signs (§13.9.1):** in buys `UNITS` is positive and `TOTAL` negative; in sells
  `UNITS` negative and `TOTAL` positive; prices, commissions, fees, loads and taxes are
  always positive. MoneyKeep uses absolute values for quantity and amount.
- **Date:** `DTTRADE` (for splits, the day of record). `FITID` → `external_id`.
  `MEMO` → memo.
- **Transaction mapping:**

| OFX aggregate | MoneyKeep row |
|---|---|
| `BUYSTOCK`, `BUYMF`, `BUYOTHER`, `BUYDEBT` | `buy`: quantity `UNITS`, price `UNITPRICE`, commission = `COMMISSION`+`FEES`+`TAXES`+`LOAD`, amount = \|`TOTAL`\|. `BUYDEBT` notes that accrued interest (`ACCRDINT`) is not included. `BUYTYPE` BUYTOCOVER → unsupported |
| `SELLSTOCK`, `SELLMF`, `SELLOTHER`, `SELLDEBT` | `sell`: quantity \|`UNITS`\|, price, commission as above (plus `WITHHOLDING`, `PENALTY`), amount = `TOTAL`. `SELLTYPE` SELLSHORT → unsupported. The file's `GAIN` is ignored (MoneyKeep computes gains) |
| `INCOME` | `INCOMETYPE` DIV → `dividend` kind `ordinary` (setting `import.ofx_div_kind`, default `ordinary`); CGLONG → `capital_gain_long`; CGSHORT → `capital_gain_short`; INTEREST → `interest`; MISC → `dividend` `ordinary`, needs review. `TAXEXEMPT` Y → kind `tax_exempt`. A negative `TOTAL` (an adjustment) → needs review |
| `REINVEST` | `reinvest`: kind from `INCOMETYPE` as above, quantity `UNITS`, price `UNITPRICE`, amount \|`TOTAL`\|; a non-zero commission/fee → needs review (reinvest carries no commission in 3a) |
| `INVEXPENSE` | `fee` with the security |
| `MARGININTEREST` | `fee` to the expense account `Margin Interest` (created on first use) |
| `RETOFCAP` | `return_of_capital`, amount `TOTAL` |
| `SPLIT` | `split`: ratio `NUMERATOR`:`DENOMINATOR` (else `NEWUNITS`:`OLDUNITS`). `FRACCASH` > 0 adds a note: cash in lieu of fractional shares needs a manual sale entry |
| `TRANSFER` | `TFERACTION` IN → `shares_in` (one lot: quantity `UNITS`, basis `AVGCOSTBASIS`, acquired `DTPURCHASE` else trade date; missing basis → needs review, the review asks for it); OUT → `shares_out`. `POSTYPE` SHORT → unsupported |
| `INVBANKTRAN` / `STMTTRN` | `cash`: a plain cash row in the brokerage account, categorised exactly like a bank row (rules, transfer matching, uncategorised accounts) |
| `JRNLFUND`, `JRNLSEC`, `CLOSUREOPT`, `BUYOPT`, `SELLOPT` | unsupported |
| Any aggregate with `REVERSALFITID` | `reverse` (see classification) |
| `CURRENCY`/`ORIGCURRENCY` different from the base currency | unsupported (foreign currency) |

- **Positions:** `INVPOSLIST` `POSSTOCK`/`POSMF`/`POSDEBT`/`POSOTHER` → `INVPOS`
  `SECID`, `UNITS`, `UNITPRICE`, `MKTVAL`, `DTPRICEASOF` (19900101 means unknown: no
  price stored). **Cash:** `INVBAL` `AVAILCASH`.
- **401(k)** sub-account and loan fields are ignored with one note per file.

### CSV, JSON and XML broker files — layout profiles

Broker files in these formats have no common standard, so MoneyKeep reads them with
a saved **investment profile**, much like bank CSV profiles (`import-csv.md`).

**Profile fields:**

| Field | Meaning |
|---|---|
| `name` | e.g. "My broker — CSV" |
| `format` | `csv`, `json` or `xml` |
| `signature` | How a file is recognised: CSV header names; JSON key names present; XML root and record element names. Matching files use the profile automatically |
| `records` | Where the records are: CSV — all data rows (with `skip_rows` before the header); JSON — a path to the array (e.g. `data.transactions`, `[*]` for a top-level array); XML — the path of the repeating record element (e.g. `Statement/Transactions/Transaction`) |
| `fields` | For each neutral field (`date`, `action`, `symbol`, `cusip`, `security_name`, `quantity`, `price`, `commission`, `fees`, `amount`, `description`, `external_id`, `account`): the CSV column, JSON key path (dot notation, relative to the record) or XML child element / `@attribute` path. Unused fields are blank |
| `date_format` | One of the formats accepted by `import-csv.md` |
| `number_format` | Decimal point `.` or `,`; thousands separator; parentheses mean negative (yes/no) |
| `actions` | An ordered list of rules mapping the broker's action text to a MoneyKeep action (and dividend kind): match type `equals` / `starts_with` / `contains` (case-insensitive) on the action field, or on the description field when the profile has no action field. First match wins; no match → row `unsupported` with "Unknown action: <text>" |
| `signs` | Whether `quantity` and `amount` carry the cash direction (MoneyKeep takes absolute values and relies on the action) — always true; recorded so the editor can explain it |
| `account_key` | Optional field whose value identifies the account (files covering several accounts become several sections) |
| `positions` | Optional: a second records path and field set for holdings, if the file includes them |

**Commands:** `inv_profile.save`, `inv_profile.list`, `inv_profile.get`,
`inv_profile.delete`, `inv_profile.suggest` (given a file: detects the format, the
record path, likely field mappings from common names — e.g. date / trade date,
symbol / ticker, quantity / shares, price, commission, amount / net amount, action /
activity / type — and the distinct action texts found, so the user only has to map
them), and `inv_profile.preview` (a profile + a file → the first 20 neutral rows with
any errors). `import.stage` accepts `.csv`, `.json` and `.xml` for investment
sections when a profile matches, or names a profile explicitly.

**Parsing rules:** JSON per RFC 8259 (UTF-8, BOM ignored); numbers may be JSON numbers
or strings. XML per XML 1.0 with external entities and DTDs **disabled** (no
network or file access); namespaces ignored by local name. CSV per `import-csv.md`.
A file larger than the import size limit is rejected as for other formats.

**Built-in profiles** for the owner's broker will be added (a later revision of this
spec, from the owner's anonymised samples) and are recognised automatically.

## Ledger effect

As `investments-core.md` actions and `import-pipeline.md` commits.

## Settings

| Key | Type | Default |
|---|---|---|
| `import.store_prices` | bool | true |
| `import.ofx_div_kind` | `ordinary` / `qualified` | `ordinary` |

## Edge cases

- A file listing the same security under two ids (CUSIP and ticker) resolves both to
  one security once the user maps them; the mapping is remembered.
- A sell in the file for shares bought before the book's history began: commit fails
  that row with `insufficient_shares`; the review offers to add a **Move shares in**
  first (with basis and acquired date to be entered).
- Re-importing an overlapping file: rows already committed are duplicates.
- A positions-only file (no transactions): stages no rows but reports the positions
  check and stores prices.

## Acceptance tests

OFX fixture `examples/fixtures/ofx/investment-v2.ofx` (written by the implementer from
§13.9, synthetic data) with: `SECLIST` VTI (CUSIP 922908769, price 125.00 as of
2026-10-16) and a mutual fund; `BUYSTOCK` 10 VTI @ 200.00, commission 5.00, `TOTAL`
−2005.00; `SELLSTOCK` −12 units, `TOTAL` 2995.00; `INCOME` DIV 15.00; `REINVEST` DIV
22.00, 0.1 units @ 220.00; `INVBANKTRAN` deposit 5,000.00; `SPLIT` 2:1; `TRANSFER` IN
with `AVGCOSTBASIS`; one `BUYOPT`; `INVPOSLIST` and `INVBAL`.

1. Staging gives one investment section; VTI resolves as a new security (ticker VTI,
   name from `SECNAME`, CUSIP kept); the option row is `unsupported` with its reason;
   the deposit is a `cash` row.
2. The buy row: quantity 10, price 200.00, commission 5.00, amount 2,005.00; the sell
   row: quantity 12, amount 2,995.00.
3. Commit creates the transactions through the action rules: lots and gains equal
   those of `investments-core.md` for the same trades; one audit entry; undo removes
   everything including the created security.
4. Re-staging the same file: every committed row is a duplicate.
5. A row with `REVERSALFITID` naming the buy proposes voiding that buy.
6. The price 125.00 for 2026-10-16 is stored; with `import.store_prices` off it is not.
7. The positions check reports agreement for VTI when the book matches, and a
   difference line when one share is missing.
8. `INCOME` with `INCOMETYPE` MISC is flagged needs review; CGLONG becomes a long-term
   capital gain distribution.
9. JSON: a fixture `{"data":{"transactions":[{"tradeDate":"10/01/2026","activity":
   "Bought","symbol":"VTI","shares":"10","price":"200","fees":"5","netAmount":
   "-2005.00","id":"T1"}]}}` with a profile (records `data.transactions`, action rule
   `equals Bought → buy`) stages a buy identical to OFX test 2; `inv_profile.suggest`
   proposes those field mappings and lists `Bought` as an unmapped action text.
10. XML: the same record as `<Statement><Transactions><Transaction id="T1">…` with
    child elements, using a profile with `@id` for `external_id`, stages the same buy.
    A document with a DTD or external entity is rejected without fetching anything.
11. CSV: the same record with headers `Trade Date,Activity,Symbol,Shares,Price,
    Fees,Net Amount,Id` stages the same buy; an action text with no rule is
    `unsupported` with "Unknown action: …".

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
