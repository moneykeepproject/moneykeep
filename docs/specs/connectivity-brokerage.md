# Spec: Connectivity, part 3 — OFX Direct Connect and SnapTrade brokerage feeds (Phase 5c)

- **Area / module:** `bank-feeds` (OFX Direct Connect for bank and card accounts),
  `investments` (OFX investment statements, SnapTrade); providers in `mk-connect`
- **Spec writer:** Claude session 2026-10-21 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-10-21
- **Status:** draft

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Standard | OFX 2.2 Specification (FDX, 2017; https://financialdataexchange.org/wp-content/uploads/2025/12/OFX-2.2.pdf) — §2.1 HTTP transport, §2.5.1 signon (`SONRQ` incl. `CLIENTUID`, `USERCRED1/2`, `AUTHTOKEN`, `ACCESSKEY`, `SESSCOOKIE`; status codes §2.5.1.7), §2.5.4 MFA challenge, §7 FI profile (`PROFRQ`, `CLIENTUIDREQ`, `USERCRED1LABEL`), §8.5 account information (`ACCTINFORQ`, `SVCSTATUS`), §11 bank and credit-card statement requests, §13.9.1 investment statement request (`INVSTMTRQ`, `INCTRAN`, `INCOO`, `INCPOS`, `INCBAL`) | Read by the spec writer 2026-10-21 (owner-supplied copy, already used in Phase 2/3b) |
| 2 | Vendor doc | SnapTrade — Personal vs commercial keys (https://docs.snaptrade.com/docs/personal-vs-commercial), Request signatures (https://docs.snaptrade.com/docs/request-signatures), Syncing and data freshness (https://docs.snaptrade.com/docs/syncing), Broker access guide (https://docs.snaptrade.com/docs/broker-access-guide), API reference: list accounts, account positions (all), balances, account activities (https://docs.snaptrade.com/reference/…) | Read 2026-10-21. Personal keys are free, for the user's own accounts; personal users connect brokerages in the SnapTrade dashboard; requests are signed (HMAC-SHA256 over canonical JSON of `content`, `path`, `query`, Base64, `Signature` header) with `clientId` and `timestamp` in the query; activities are paged (`offset`, `limit` ≤ 1000, `startDate`/`endDate`) and refreshed once a day, delayed one day; Schwab, Fidelity, Vanguard, IBKR are read-only |
| 3 | Spec | `connectivity.md` (framework, secrets, scheduling, safety), `import-ofx.md`, `import-investments.md` (investment rows, positions, classification), `investments-core.md`, `definition-files.md`, `input-safety.md` | |

Exact SnapTrade paths, header names and field names are taken by the implementer from
the reference pages above and recorded in code comments with the doc URL. No target
product was observed.

**Deferred to 5d** (not in this phase): Schwab Trader API (its documentation is behind
a developer login the spec writer could not read), Interactive Brokers Flex Web
Service (the report field naming in XML is not in the pages read; SnapTrade covers
IBKR read-only meanwhile), and the optional paid aggregator plugin (Plaid/MX).

## Purpose

Bring bank, card and brokerage data in without downloading files:

- **OFX Direct Connect** talks to an institution's own OFX server with the user's
  online-banking credentials — free, but only some institutions still run one.
- **SnapTrade** (personal keys, free) reads brokerage accounts the user connected in
  SnapTrade's dashboard — transactions and holdings for Schwab, Fidelity, Vanguard,
  IBKR and others.

Both feed the existing import pipeline; nothing posts without review unless the link
is set to auto-commit and no row needs review.

## Behaviour

### A. OFX Direct Connect provider (`ofx`)

#### Institution profiles

An institution profile is {`name`, `url` (https only), `org`, `fid`, `broker_id`
(investment accounts), `ofx_version` (`102`, `103`, `151`, `160`, `200`, `203`,
`211`, `220`; default `103`), `app_id` (≤ 5 chars, default `MCRFT`), `app_ver` (4
digits, default from the MoneyKeep version, e.g. `0100`), `notes`}.

- Profiles come from the user (entered by hand on connect) or from an installed
  definition file: new item kind **`[[ofx_institution]]`** (format version 1 kinds
  list extended; same text rules, limits and provenance as other kinds).
- **Credential-phishing guard:** a profile decides where the user's banking password
  is sent. So:
  - On connect, the dialog shows the profile's **host** in large type with the text
    "Your user id and password will be sent to <host>." The user must tick "I
    recognise this address as my bank's" before Connect is enabled.
  - `definition.inspect` lists every `ofx_institution` item's host and warns "This
    file contains bank connection addresses. Only install it if you trust its
    author."; installing a profile never connects anything by itself.
  - A connection stores its own copy of the profile; a later definition update that
    changes the URL host does **not** change existing connections (the connection
    shows "The installed profile now points to <new host>" and the user can choose to
    switch, with the same tick-box).
- `app_id`/`app_ver` are user-editable per connection. Some servers accept only
  particular application ids; MoneyKeep does not ship values imitating another
  product, and the dialog notes "Use only values your institution allows."

#### Requests

- HTTP POST to the profile URL, `Content-Type: application/x-ofx`, the body an OFX
  request in the profile's version: SGML with the 1.x header for `1xx`, XML with the
  `<?OFX OFXHEADER="200" VERSION="…"?>` header for `2xx`. A response is parsed with the
  existing OFX parser (`import-ofx.md`, `import-investments.md`).
- Every request carries `SONRQ` with `DTCLIENT`, `USERID`, `USERPASS`, `LANGUAGE`
  `ENG`, `FI` (`ORG`, `FID`) when the profile has them, `APPID`, `APPVER`, and
  `CLIENTUID`. The multi-factor elements (`CLIENTUID`, `USERCRED1/2`, `AUTHTOKEN`,
  `MFACHALLENGE…`) exist only in the versions that added multi-factor authentication —
  **103, 203, 211 and 220** (source 1, §1.4); for 102, 151, 160 and 200 they are never
  sent, and a server asking for them gets "Choose OFX version 103 or later for this
  institution". Each transaction wrapper gets a fresh `TRNUID` (a UUID).
- **Client unique id:** one per book and installation (a UUID created on first use,
  kept in the app's per-book state, not in the book file, so a copied book on another
  computer gets its own). The connect dialog shows it with a Copy button, because
  some institutions ask the user to register it.
- **Profile request** (`PROFRQ`) on connect: reads `CLIENTUIDREQ` and
  `USERCRED1LABEL`/`USERCRED2LABEL`; when labels are present the dialog asks for those
  extra credentials (stored with the password).
- **Account discovery:** `ACCTINFORQ` with `DTACCTUP` 19900101; lists bank
  (`BANKACCTINFO`: bank id, account id, type), card (`CCACCTINFO`) and investment
  (`INVACCTINFO`: broker id, account id) accounts with `SVCSTATUS`; only `ACTIVE`
  services are offered for linking (others shown greyed with their status). When the
  server doesn't support account info, the user can add an account by hand (type, bank
  id or broker id, account number).
- **Statements** per linked account, from `sync_from` (first sync:
  `bank-feeds.history_days_first_sync`) to now:
  - bank: `STMTRQ` with `BANKACCTFROM` and `INCTRAN` (`DTSTART`, `INCLUDE` Y);
  - card: `CCSTMTRQ` with `CCACCTFROM` and `INCTRAN`;
  - investment: `INVSTMTRQ` with `INVACCTFROM`, `INCTRAN`, `INCOO` N, `INCPOS`
    (`INCLUDE` Y), `INCBAL` Y.
  One OFX request per sync may carry all of a connection's accounts (one transaction
  wrapper each); if the server rejects multi-account requests (a 2000 general error on
  the second wrapper), MoneyKeep falls back to one request per account and remembers
  that for the connection.
- Later syncs start at the last statement's `DTEND` minus 7 days (overlap removed by
  FITID fingerprints, as for files).

#### Status codes and extra authentication

| Code (§2.5.1.7) | Behaviour |
|---|---|
| 0 | Continue |
| 3000 | Send `MFACHALLENGERQ`; show the questions (text, or the label of a `MFAPHRASEID` the spec lists); the answers go in the next `SONRQ` as `MFACHALLENGEANSWER`. Interactive only: a background sync marks the connection needs attention ("Your bank asks extra questions — open Sync to answer") |
| 3001 | "An answer was not accepted" — ask again |
| 15000 | "Your bank requires a new password" — needs attention; MoneyKeep does not change passwords |
| 15500 | "User id or password not accepted" — needs attention; no retry (avoids lockout) |
| 15502 | "Your bank has locked this sign-in" — needs attention, disabled until the user re-enables |
| 15510 | "Your bank does not accept this client id" + the id to register |
| 15512 / 15513 | Ask for an `AUTHTOKEN` (a one-time code from the bank) |
| 15514 / 15515 | Unsupported ("this bank needs an access token MoneyKeep can't obtain") |
| 13504 | "Institution id (FI) missing or wrong" — check the profile |
| 13505, HTTP 5xx | Retry later with backoff (as other providers) |
| other / HTTP 4xx | Needs attention with the code and the server's message (cleaned, R3) |

- `ACCESSKEY` and `SESSCOOKIE` returned by the server are kept with the secret and sent
  on the next signon, as §2.5.1 describes. `USERKEY` (if returned) is used instead of
  the password until `TSKEYEXPIRE`.

#### Secrets

- The OFX user id, password, extra credentials, access key, session cookie and user key
  are one credential, stored per `connectivity.md` (encrypted book or OS store, never
  plain text).
- Per-connection option **"Ask for my password each time"** (default off): nothing
  but the user id is stored; scheduled syncs skip the connection and Home shows "Sync
  needs your password".
- Requests and responses are never logged; error messages never include the request
  body.

### B. SnapTrade provider (`snaptrade`)

- **Credential:** the user's **personal** client id and consumer key (created in the
  SnapTrade dashboard). Commercial keys are out of scope: MoneyKeep never calls the
  register-user endpoint and never stores a user secret. The connect dialog explains
  the steps: create a personal key in the SnapTrade dashboard, connect brokerages
  there, then paste the two values here.
- **Signing:** every request per source 2 — `clientId` and `timestamp` (Unix seconds)
  appended to the query; the signed string is the canonical JSON (keys sorted at every
  level, no whitespace, UTF-8) of `{"content": <body or null>, "path": <path>,
  "query": <raw query string>}`; HMAC-SHA256 with the consumer key; Base64; sent in the
  signature header the reference names for personal keys. Host: `api.snaptrade.com`
  only. A unit test checks the signature against a vector computed by hand in the test
  (documented in the test).
- **Accounts:** the reference's "list all user accounts" operation; each remote account
  shows institution name, account name, number masked to the last 4, and sync status
  (initial sync completed, last successful sync). Only investment-type accounts link to
  MoneyKeep investment accounts (others are listed, not linkable in this phase).
- **Activities:** `GET …/accounts/{id}/activities` with `startDate`/`endDate`,
  `limit` 1000 and `offset` paging until `offset + returned ≥ pagination.total`.
  First sync: `processors`-style setting `brokerage.history_days_first_sync` (default
  365); later syncs start 10 days before the last synced trade date (data is delayed a
  day).
- **Positions and balances:** the "all positions" operation and the balances operation
  for each linked account, for prices and the holdings check (below).
- **Numbers:** JSON numbers are read into `Decimal` from their text, never through a
  binary float (a test feeds `0.1` and `1e-7` style values).
- **Rate limits:** honour `429` with `Retry-After`; at most one sync per 6 hours per
  connection unless Sync now (data refreshes once a day). MoneyKeep never calls the
  connection-refresh operation (it may be billable).
- **Disabled connections** (SnapTrade reports a brokerage connection broken): the
  affected accounts show "Reconnect this brokerage in the SnapTrade dashboard".

#### Activity mapping (SnapTrade `type` → investment row of `import-investments.md`)

| `type` | Row |
|---|---|
| `BUY` | `buy`: quantity \|`units`\|, price `price`, commission `fee`, amount \|`amount`\| |
| `SELL` | `sell`: as buy |
| `DIVIDEND`, `SUBSTITUTE_DIVIDEND` | `dividend` (kind ordinary; substitute noted in memo) |
| `REI` | paired with a `DIVIDEND` of the same security and date (amounts equal) → one `reinvest`; unpaired → `buy` marked needs review "Reinvestment without a matching dividend" |
| `INTEREST` | `interest` |
| `FEE` | `fee` |
| `TAX` | `cash` row, category from rules (default "Taxes withheld" needs review) |
| `CONTRIBUTION`, `WITHDRAWAL` | `cash` row (transfer matching as bank rows) |
| `TRANSFER` | no security → `cash` row; with a security → `shares_in` / `shares_out` by the sign of `units` |
| `EXTERNAL_ASSET_TRANSFER_IN` / `_OUT` | `shares_in` / `shares_out`; basis for `shares_in` = `average_purchase_price` × units from the position when available, else needs review asking for it |
| `STOCK_DIVIDEND` | `shares_in` with zero basis, needs review ("Check the basis rules for this stock dividend") |
| `SPLIT` | `split`: ratio = (held before + `units`) / held before, from the book's quantity on that date; not computable → needs review |
| `OPTIONEXPIRATION`, `OPTIONASSIGNMENT`, `OPTIONEXERCISE`, any activity with `option_symbol` | `unsupported` ("Options are not supported yet") |
| `ADJUSTMENT`, unknown types | `unsupported` with "Unknown activity: <type>" |

- Security resolution as in 3b: by CUSIP/ISIN if present, then FIGI (stored as a new
  optional security identifier), then symbol (`raw_symbol`), else a new security
  proposed with the name from `description`.
- Activities in a currency other than the base currency → `unsupported` (foreign
  currency), as 3b.
- **Fingerprints:** `ext:` + connection + activity `id`. Because the reference says an
  id can change when the brokerage re-sends a transaction, a row with a new id whose
  3b content hash equals a transaction already imported from the same connection
  within 3 days is classed *duplicate* with the note "Same as an earlier transaction
  (the provider changed its id)".

### C. Holdings check and prices (both providers)

- Positions from OFX `INVPOSLIST` or SnapTrade positions:
  - store a **price** per security (source "OFX — <label>" or "SnapTrade", date = the
    price's as-of date; OFX `DTPRICEASOF` 19900101 → no price);
  - compare the provider's **quantity** with MoneyKeep's quantity for the linked
    account **after** the staged batch would be committed; differences (beyond 0.0001
    units) are listed in the sync result and on the review screen ("Provider holds
    12.5 VTI; MoneyKeep will hold 10 after this import") and Home's Attention shows
    "<account>: N holdings differ from <provider>".
  - Cash: provider cash (OFX `AVAILCASH`, SnapTrade cash balance in the base currency)
    vs MoneyKeep's cash for the account, same treatment.
- MoneyKeep never creates adjusting transactions automatically; the review offers
  "Add a shares-in/out row for the difference" (needs review, basis asked).

### Commands

- `connect.add` gains providers `ofx` (setup input: profile or definition item key,
  user id, password, extra credentials, host acknowledged: true — required) and
  `snaptrade` (client id, consumer key). Not MCP.
- `connect.answer_challenge` {connection, answers or auth_token} — not MCP (answers are
  credentials).
- `connect.ofx_profile` {connection} / `connect.set_ofx_profile` {connection,
  app_id, app_ver, ofx_version, accept_new_host} — MCP yes (no secrets; changing the
  host requires `accept_new_host` and is refused through MCP).
- `connect.client_uid` — MCP yes (the id is not secret).
- `connect.add_manual_account` {connection, kind bank|card|investment, bank_id or
  broker_id, account_number, account_type} — MCP yes.
- `connect.holdings_check` {account} — MCP yes; returns the latest comparison.
- `connect.sync`, `connect.link_account`, `connect.list` work for both providers.

### Settings

| Key | Type | Default |
|---|---|---|
| `brokerage.history_days_first_sync` | int 1–1825 | 365 |
| `brokerage.sync_interval_hours` | int 6–168 | 24 |
| `bank-feeds.ofx_default_version` | OFX version | `103` |

## Ledger effect

None directly; both providers stage import batches (bank/card rows as statement rows,
investment rows as in 3b). Prices are stored as price records (source noted).

## Edge cases

- An institution that answers with an HTML page (moved or retired OFX server): "This
  address did not answer as an OFX server" — needs attention; the body is not shown.
- A server that returns a 1.x SGML response to a 2.x request (or the reverse): parsed
  anyway (the parser detects the header).
- OFX statement with no transactions but a balance: the balance still updates the link
  and the reconcile hint.
- SnapTrade Schwab access may need a broker approval on SnapTrade's side before data
  appears; the accounts list shows SnapTrade's sync status ("initial sync not
  completed") rather than an error.
- Clock skew: a SnapTrade 401 with a timestamp complaint shows "Check your computer's
  clock".
- Redirects: followed only to the same host over https; anything else is an error.
- R2 limits: responses over 25 MB are refused; OFX responses go through the existing
  OFX parser limits.

## Acceptance tests

All against local fake HTTPS servers (OFX server and SnapTrade API) with responses
shaped from the sources; no internet.

1. OFX connect: `PROFRQ` shows `USERCRED1LABEL` "PIN:"; the dialog asks for it; the
   signon of the next request carries `USERID`, `USERPASS`, `USERCRED1`, `CLIENTUID`
   and the profile's `APPID`/`APPVER` (asserted by the fake server).
2. `ACCTINFORQ` lists one checking (`ACTIVE`), one card (`ACTIVE`) and one investment
   account (`PEND`); the pending one is shown greyed and cannot be linked.
3. Sync stages a checking statement (3 transactions), a card statement (2) and,
   after the investment account becomes active, an investment statement with one buy,
   one dividend and positions; re-sync stages all as duplicates.
4. Version 102 requests are SGML with the 1.x header and no `CLIENTUID`; version 220
   requests are XML with the 2.x header; both parse the fake server's responses.
5. (Version 103.) Status 3000 → `MFACHALLENGERQ` is sent, two questions are shown, the answers are
   sent in the next signon and the sync completes; in a background sync the connection
   is marked needs attention instead.
6. Status 15500 marks needs attention and no further request is sent in that sync.
7. A server rejecting the second transaction wrapper with 2000 leads to one request per
   account; the fallback is remembered for the next sync.
8. A definition file with an `[[ofx_institution]]` item: inspect lists its host and the
   warning; connecting without `host acknowledged` is refused; a later version of the
   definition with a new host leaves the connection on the old host with the notice.
9. The OFX password is never written to the book in plain text, logs or audit; with
   "Ask for my password each time", the scheduled sync skips the connection and Home
   shows "Sync needs your password".
10. SnapTrade signing: for a fixed consumer key, path, query and empty body, the
    `Signature` header equals the test's hand-computed HMAC-SHA256 Base64 value.
11. SnapTrade accounts: two accounts listed, numbers masked to the last 4; linking one
    to "Brokerage" and syncing pages activities with `offset` 0 and 1000 when `total`
    is 1,200.
12. Mapping: BUY 10 VTI at 220.00 fee 0 amount −2,200.00 → buy; DIVIDEND 12.34 + REI
    12.34 for VTI on the same date → one reinvest; OPTIONEXPIRATION → unsupported;
    `ADJUSTMENT` → unsupported "Unknown activity: ADJUSTMENT".
13. An activity re-sent with a new id but identical content is a duplicate with the
    "provider changed its id" note.
14. Numbers: `price` 0.1 and `units` 3 give amount 0.30 exactly; `1e-7` parses as
    0.0000001.
15. Holdings check: provider 12.5 VTI vs MoneyKeep 10 after the batch → listed
    difference and a Home Attention entry; provider price 231.17 stored with source
    "SnapTrade".
16. A 429 with `Retry-After: 2` waits and retries; a 401 marks needs attention.
17. MCP lists `connect.ofx_profile`, `connect.set_ofx_profile`, `connect.client_uid`,
    `connect.add_manual_account`, `connect.holdings_check`; never `connect.add` or
    `connect.answer_challenge`; `connect.set_ofx_profile` with a new host via MCP is
    refused.
18. A redirect to another host is refused; an HTML answer gives "did not answer as an
    OFX server".

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above

## Revision 2 (2026-11-08) — SnapTrade positions endpoint retired; one failing call no longer loses everything (owner report)

Report: a new personal SnapTrade key with a broker found the accounts, but every sync ended
with "SnapTrade answered with HTTP 410; MoneyKeep will try again later." No transactions,
no holdings.

Sources (read 2026-11-08): SnapTrade API reference "List account positions"
(`AccountInformation_getUserAccountPositions`, `GET /accounts/{accountId}/positions`) —
marked **deprecated**, pointing to "List all account positions"
(`AccountInformation_getAllAccountPositions`, `GET /accounts/{accountId}/positions/all`,
answer `{results: [...]}` with an `instrument` object per position (`kind`, `symbol`,
`currency`, …), `cash_equivalent`, optional `tax_lots`); SnapTrade's published SDK
README (snaptrade-python-sdk 13.0.13 on PyPI): the deprecated holdings endpoint answers
**410 for customers who signed up after May 11, 2026**; the activities endpoint is not
deprecated, but requests under the legacy `/api/v1` prefix carry a `Deprecation` header;
rate limits 250/minute per customer and possibly 10/minute per account for personal
users (honour `Retry-After` on 429).

Cause: MoneyKeep reads positions from the deprecated per-account endpoint, which SnapTrade
answers with 410 for newer keys. And the sync stops at the first failing call, so the
activities already read (and the balances) were thrown away too.

### Changes

- **Positions** come from `GET /accounts/{accountId}/positions/all`. Each result maps to
  a holding: the instrument's symbol (and description, currency, kind), the quantity, the
  price and average purchase price (field names from the reference). `cash_equivalent`
  positions count toward cash, not securities. Option, future and other non-security
  kinds are listed with their kind and skipped for holdings in this version (a note in
  the sync summary: "2 option positions not imported"). `tax_lots`, when present, are
  ignored in this version.
- **Paths** drop the legacy `/api/v1` prefix where SnapTrade's current reference shows
  paths without it (the signature is computed over the path actually requested). The
  implementer checks each path used (accounts list, positions/all, balances, activities)
  against the current reference; any `Deprecation` header in an answer is logged with the
  path.
- **Independent calls:** for each account, activities, positions and balances are read
  separately. A failure of one does not discard the others: what was read is imported,
  and the connection shows a yellow line naming what failed, e.g. "Holdings couldn't be
  read (SnapTrade answered 410 for positions). Transactions were imported." The red
  line stays only when nothing could be read.
- **410** is reported as "SnapTrade no longer offers this request (<what>). MoneyKeep
  needs an update." (not "will try again later"), since retrying cannot help.
- **429** honours `Retry-After`; calls for one account are spaced to stay under 10 per
  minute.

### Tests (fake SnapTrade server)

19. Positions are read from `/accounts/{id}/positions/all` (`results` with
    `instrument.symbol`); a cash-equivalent position adds to cash; an option position is
    counted in the "not imported" note.
20. Positions answering 410 while activities and balances answer 200: the activities and
    cash are imported; the connection shows the yellow line naming holdings and the 410
    wording; no red line.
21. Every call answering 410: the red line with "SnapTrade no longer offers this request".
22. A 429 with `Retry-After: 2` waits at least 2 seconds (fake clock) before retrying.

## Revision 3 (2026-11-16) — SnapTrade batches without rows do not pile up (owner report)

Owner report: Home → Attention listed three "SnapTrade — <broker> (0 rows)" imports.

Cause: a SnapTrade sync that finds positions or a cash balance but no new activity still
stages a batch (the holdings check, C, is worked out against it). Such a batch has no
rows, nothing in it can be added to the books, and every later sync added another one.

- A batch without rows (no bank rows and no investment rows) matters only while it is
  the batch behind an account's latest holdings check **and** that check does not agree
  (a holding or the cash differs): its review is where the user adds a row for the
  difference.
- After a SnapTrade sync has staged its batch and stored the holdings check, every
  staged batch of that connection without rows is discarded, except one that matters
  as above. This includes batches left by earlier syncs and, when it has no rows and
  its holdings agree, the batch just staged.
- When the batch just staged is discarded, the sync result's `batch` is null; its
  `holdings`, `pages` and `partial` are unchanged. The stored holdings check keeps
  naming the batch it was worked out against.
- Batches with rows are never discarded by a sync, whatever their rows' classes.
- Home's Attention follows app-desktop.md revision 43.

### Tests (fake SnapTrade server)

23. A sync with positions that agree with the book and no activities returns `batch`
    null and leaves no staged batch for the connection; `connect.holdings_check`
    returns the agreeing comparison.
24. A sync with no activities whose positions differ from the book keeps its batch
    staged (revision 1 test 15 unchanged). A following sync, still differing, leaves
    exactly one staged batch without rows for the connection: the newest.
25. A staged batch with rows from an earlier sync is still staged after a later sync
    that brings nothing.

## Revision 4 (2026-12-18) — brokerage activity MoneyKeep could not record (owner request)

Owner request: manage the other brokerage transactions. Today an activity classed
*unsupported* (options, adjustments, unknown types, foreign currency) is skipped with its
batch and is not shown anywhere afterwards.

An *unrecorded* row is an unsupported investment row of a staged or committed batch whose
fingerprint is not on a transaction in its account and which the user has not ignored.
The same fingerprint in several batches is one row.

- **`inv.unrecorded` {account?, ignored?: bool}** (read only): `row`, `batch`, `account`,
  `date`, `symbol`, `quantity`, `price`, `amount`, `reason`, `raw`, newest first. With
  `ignored` true it lists the ignored ones instead.
- **`inv.record_row` {row, action, args}** (changes the book): posts an investment action
  with the arguments and rules of that action's own command, or with `action` `cash` a
  plain cash transaction {date, amount, other_account, payee, memo}. The transaction
  carries the row's fingerprint and starts cleared, so later syncs class the activity as a
  duplicate. The row's account is used; another one is refused. Undo removes the
  transaction and the row is unrecorded again.
- **`inv.link_row` {row, txn}** (changes the book): attaches the fingerprint to a
  transaction already entered by hand in that account. Refused when the transaction
  is voided or already has a fingerprint.
- **`inv.ignore_row` {row, ignored: bool}** (changes the book): hides the row or brings it
  back, for every batch with that fingerprint, including later syncs.

Acceptance tests (fake SnapTrade server):
26. An `ADJUSTMENT` of 12.34 is listed with its reason, before and after its batch is
    committed; a second sync does not list it twice.
27. Recording it as `interest` 12.34 posts it, removes it from the list, and a new sync
    classes it duplicate; undo lists it again.
28. Recording as `cash` to a category changes the account's cash by the amount.
29. Linking to a hand-entered transaction removes it without posting anything.
30. An ignored row stays ignored after the next sync, and can be brought back.

## Revision 5 (2026-12-18) — option trades from SnapTrade (owner request)

Owner report, with a screenshot of MoneyKeep's **Not recorded** list: option trades arrive
from the brokerage and stop there as "Options are not supported yet". They should be
recorded like other trades. The actions exist (`investments-options-bonds-crypto.md`,
"OBC" below); this revision maps SnapTrade's option activities and positions to them.

### Sources (read 2026-12-18)

| Reference | Used for |
|---|---|
| SnapTrade API reference, "List account activities" (https://docs.snaptrade.com/reference/Account%20Information/AccountInformation_getAccountActivities) and the published OpenAPI document (https://docs.snaptrade.com/openapi.yaml), schemas `AccountUniversalActivity`, `OptionsSymbol`, `UnderlyingSymbol`, `SecurityType` | `option_symbol` {`ticker` (OCC symbol), `option_type` CALL/PUT, `strike_price`, `expiration_date`, `is_mini_option` (10 shares instead of 100), `underlying_symbol`}, null when SnapTrade does not recognise the contract; the activity's own `option_type` (`BUY_TO_OPEN`, `BUY_TO_CLOSE`, `SELL_TO_OPEN`, `SELL_TO_CLOSE`) on a `BUY` or `SELL`; `price` is per share of the contract |
| SnapTrade guide "Account Data" (https://docs.snaptrade.com/docs/account-data) | `units` is the effect on the position and `amount` the effect on cash; for `OPTIONEXPIRATION`, `OPTIONASSIGNMENT` and `OPTIONEXERCISE` the contract leaves the account and the activity is not a trade |
| SnapTrade reference, "List all account positions", schemas `AccountPosition`, `OptionInstrument` | Instrument kind `option` with `symbol`, `option_type`, `strike_price`, `expiration_date`, `multiplier`, `underlying`; negative `units` are a short position; `price` and `cost_basis` per share |
| SnapTrade guide "Symbology" (https://docs.snaptrade.com/docs/symbology) | Option tickers are OCC symbols, padded with spaces or not |
| `investments-options-bonds-crypto.md`, `investments-core.md`, `import-investments.md` | Actions, lots, matching, review |
| Owner's screenshot, 2026-12-18 | Two one-contract rows: each amount is 100 × price, give or take a fee of under a dollar. So there `units` counts contracts and `amount` is net of the fee |

**Not stated by the documentation**, so checked on each row instead of assumed: that
`units` always counts contracts; that the share trade of an exercise or assignment always
arrives as its own `BUY` or `SELL`, and on which date; the sign of `units` on the three
option events.

**Endpoint.** The activities reference now marks the operation deprecated in favour of
`/accounts/{accountId}/transactions`, with no planned sunset. This revision stays on
`/activities`. The replacement has no `id` field, only a `transaction_id` that can be
null, so moving changes the fingerprints and needs its own revision.

### 1. Which contract

- An activity is an *option activity* when it has an `option_symbol`, an action
  `option_type`, or one of the types `OPTIONEXPIRATION`, `OPTIONASSIGNMENT`,
  `OPTIONEXERCISE`, `BUY_TO_OPEN`, `BUY_TO_CLOSE`, `SELL_TO_OPEN`, `SELL_TO_CLOSE`.
- The contract is underlying, expiration, right, strike and multiplier (10 when
  `is_mini_option`, else 100; a position gives its own `multiplier`). Its source key is
  `OCC:` + the OCC symbol with spaces removed, the same from an activity and a position.
- **Underlying:** resolved like any other security (import-investments.md), from
  `underlying_symbol`. If new, it is proposed with its ticker, name and FIGI, as `etf` for
  type code `et` (instrument kind `etf`), else `stock`.
- **Option:** an existing option security with the same five terms is used, however it was
  created. Otherwise one is proposed with the symbol and name OBC generates. A remembered
  mapping or the user's own choice comes first; only an option may be chosen.
- Both are created on commit, and only when a committed row or a position needs them.
- **Needs review**, "Check this contract", when the OCC symbol disagrees with the separate
  fields (the fields are used), when its root is not the underlying's ticker (an adjusted
  contract may not deliver 100 shares), or when an option with the same underlying,
  expiration, right and strike but another multiplier exists.
- **Still unsupported**, with these reasons:

| Case | Reason shown |
|---|---|
| No `option_symbol` | "The brokerage did not say which option this is" |
| Underlying is an index, crypto or anything OBC does not allow | "Options on this kind of security are not supported yet" |
| `units` not a whole number | "Part of a contract is not supported" |
| `TRANSFER`, `EXTERNAL_ASSET_TRANSFER_*`, `ADJUSTMENT`, `SPLIT` or another type on a contract | "This option activity is not supported yet (<type>)" |
| Currency other than the book's | as today |

`FEE`, `INTEREST` and `TAX` activities follow their usual mapping even when they name a
contract.

### 2. Trades

| SnapTrade says | Action |
|---|---|
| buy to open | `option_buy` |
| sell to close | `option_sell` |
| sell to open | `option_write` |
| buy to close | `option_cover` |
| `BUY` without opening or closing | `option_cover` when at least that many contracts are written on that date, else `option_buy` |
| `SELL` without opening or closing | `option_sell` when at least that many contracts are held, `option_write` when none is; needs review when fewer are held than sold |

- "Opening or closing" comes from the activity's `option_type`, or from its `type`. If the
  two disagree about buy or sell: needs review.
- "Held" and "written" count the book plus earlier rows of the batch, in the order of
  part 4.
- Quantity \|`units`\|, price `price`, commission `fee`, amount \|`amount`\|. The amount is
  used as given, because it is the cash that moved; without one it is contracts ×
  multiplier × price, plus the fee for a buy and minus it for a sale.
- **Check:** contracts × multiplier × price is compared with the amount. Needs review,
  "The amount does not fit N contracts at this price", when they differ by more than the
  fee plus the larger of 1.00 and 1%. Needs review also when a buy's `amount` is positive
  or a sale's negative.
- A closing trade with price and amount both zero stages as `option_expire` on the trade
  date, needs review: the contract was given up for nothing.
- **Contracts from before the history.** When a closing trade or an option event needs more
  contracts than are held or written, the review offers **Move contracts in first**: for
  held contracts the cost and acquired date, for written ones the premium received and the
  date. It uses `inv.shares_in` (`short` for written ones), like Move shares in first.
- `option_write` while the same contract is held is refused by OBC: the row needs review
  and says so.

### 3. Expiration, exercise and assignment

- **Expiration** → `option_expire` for \|`units`\| contracts, or for all open ones when
  `units` is missing or zero. The sign of `units` does not matter: the book knows whether
  the contracts are held or written. An activity dated up to 7 days after the contract's
  expiration is recorded on the expiration date (OBC: an expired option is sold on that
  date), with the brokerage's date in the memo.
- **Exercise and assignment** → `option_exercise` and `option_assigned`. Each of these posts
  the option side *and* the shares and cash, so the brokerage's separate share trade must
  not be recorded again.

**The share trade** of an event is a `BUY` or `SELL` in the same account:

| Event | Call | Put |
|---|---|---|
| Exercise | `BUY` | `SELL` |
| Assignment | `SELL` | `BUY` |

of the underlying, at exactly the strike, for contracts × multiplier shares, dated within
5 days of the event. The nearest date wins, then the same `external_reference_id`, then the
lowest activity id.

1. **Both in the batch:** they show as one row, "Assigned: 100 sh. XYZ at 50", with both
   raw records. It is dated as the share trade. The commission is what the share trade's
   amount differs from the strike total, so cash matches the brokerage to the cent. If
   that would be negative: needs review.
2. **Split share trades.** One event may pair with several share trades, or several events
   for one contract and date with one share trade, when the totals are equal. One
   transaction is posted per record on the side that has more. Any other combination needs
   review and nothing is paired.
3. **Share trade not there yet:** the event needs review, "The share trade at the strike
   has not arrived yet", so it is never added by itself. A later sync re-reads the last
   days and pairs them. If the user adds the event anyway, the share trade is a *match* for
   it when it arrives.
4. **Share trade already in the books as a plain buy or sell:** the event needs review and
   proposes **Replace the share trade**. Committing replaces it with the exercise or
   assignment in the same command. It is never done without review, and is refused when the
   trade is reconciled or a later sale depends on it, with the reason in plain words.

Every activity behind a transaction is remembered on it, so each is a duplicate in later
syncs. A transaction may be recorded with only one of the two remembered (case 3).

### 4. Order within a day

Activities often carry only a date, and their ids say nothing about order. For the rows
that touch a contract or its underlying, on a day with option activity:

1. Option trades. If no contract is written at the start of the day: buy to open, sell to
   close, sell to open, buy to close. If some are: sell to open, buy to close, buy to open,
   sell to close. Times of day are used instead when every one of that contract's trades
   that day has a different one.
2. Purchases and transfers in of the underlying.
3. Expiration, exercise and assignment.
4. Everything else, in today's order.

Other rows keep today's order. Review, the shares-available check, the holdings check and
commit all use the same order.

### 5. Trades already entered by hand

- The match rule of import-investments.md applies: same account, action, contract, quantity
  and amount, a date within the match window, and no fingerprint yet. `option_buy` and
  `option_cover` count as the same action when the hand-entered one closed written
  contracts.
- An expiration entered by hand (for example from the Attention item) matches on contract
  and quantity, comparing dates after part 3's move to the expiration date.
- An exercise or assignment entered by hand matches the event on contract, quantity and
  kind, and its share trade on shares and strike. If the commission differs, the row needs
  review instead, because the cash would not agree.
- Same action, contract and quantity within the window but **another amount**: the row stays
  new and needs review, "You may have entered this already: <date>, <amount>", with **It's
  already entered…** for that transaction.

### 6. Activity already under Not recorded

The stored rows do not hold the contract, so they cannot be converted; SnapTrade is asked
again.

- The first sync after this revision reads each linked account's activities from the
  earliest date of its unrecorded option rows that are not ignored, if that is earlier than
  the usual start. This happens once per linked account, and again only if that read failed.
- The activities come back with the same ids, so they have the same fingerprints: one
  recorded or linked by hand is a duplicate; an ignored one starts skipped with the note
  "You ignored this earlier".
- `inv.unrecorded` leaves out a fingerprint that a staged batch holds as a row that can be
  recorded. It returns if that row is skipped and the batch committed, with the reason
  "Skipped in the import".
- A batch from this re-read is **never auto-committed**, even when the link is set to
  auto-commit: the user may have allowed for these trades in another way, such as a cash
  adjustment.
- An activity SnapTrade no longer returns stays under Not recorded, where **Record as…**
  works as before.
- The re-sent-id check (Activities, part B) includes the contract for option activities, so
  two contracts traded alike are not taken for one another. For all others it is unchanged.

Later syncs auto-commit option rows under the usual rule: only when no row needs review.

### 7. Holdings check and prices

- Option positions are compared like others, by contract, with negative quantities for
  written ones: "SnapTrade holds −1 AAPL 261218 C200 (written)". Only positions that stay
  unsupported (part 1) count in the "not imported" note.
- The position's `price` is stored as the option's price per share, as OBC expects.
- Quantities and cash "after this import" include the option rows: what trades pay and
  bring in, and for exercise and assignment the shares and the strike total with its
  commission.
- The row offered for a difference is contracts moved in (cost asked), written contracts
  moved in (premium asked), or contracts moved out, according to the side.

### Ledger effect

None new: the transactions are those of OBC and `investments-core.md`.

### Out of scope

Options on indexes and other cash-settled contracts, futures options, option transfers
between brokerages, contracts changed by a stock split or merger, multi-leg orders shown as
one, and the Schwab file profiles' option texts (import-investments.md revision 2, which
stay unsupported).

### Acceptance tests (fake SnapTrade server)

These replace the option parts of two earlier tests: in test 12 an `OPTIONEXPIRATION` is
unsupported only without an `option_symbol`, and in test 19 an option position is counted as
"not imported" only when its contract is unsupported.

Unless stated, the contract is AAPL 2026-12-18 200 call, multiplier 100, and the book has no
AAPL.

31. Buy to open 2 at 5.10, fee 1.30, amount −1,021.30; sell to close 2 at 7.00, fee 1.30,
    amount 1,398.70. Both stage without review; commit creates AAPL and
    `AAPL 261218 C200`; gain 377.40, short-term. The next sync classes both duplicate.
32. An XYZ 50 put: sell to open 1 at 2.00, fee 0.65, amount 199.35; buy to close at 0.50,
    fee 0.65, amount −50.65: gain 148.70, short-term; no contract left.
33. Both trades of test 32 on the same date, with the buy's id sorting first: same result,
    no review.
34. Contracts already held from a hand-created option security with the same terms: no new
    security is proposed. `AAPL  261218C00200000` (activity) and `AAPL261218C00200000`
    (position) are one contract.
35. `SELL` 1 with no opening or closing: `option_sell` when 1 is held, `option_write` when
    none is, needs review for `SELL` 2 when 1 is held.
36. A mini option: 1 contract at 3.00, fee 0, amount −30.00 stages without review with
    multiplier 10. The same activity not marked mini needs review for its amount.
37. Expiration of 1 written contract dated 2026-12-21 posts on 2026-12-18 with the premium
    as a short-term gain, whether `units` is 1, −1 or 0.
38. The put of test 32 is assigned instead: `OPTIONASSIGNMENT` 1 and `BUY` 100 XYZ at 50.00,
    amount −5,000.00, dated the next day. One row; 100 shares with basis 4,800.65; cash
    −5,000.00; both activities are duplicates in the next sync.
39. A held call with strike 100 and basis 300 is exercised: `BUY` 100 at 100.00, amount
    −10,005.00 gives commission 5.00 and basis 10,305.00.
40. The assignment of test 38 without its share trade needs review and is not
    auto-committed. (a) The share trade arrives in the next sync: one paired row. (b) The
    event was added first: the share trade is a match and posts nothing.
41. The share trade of test 38 is already committed as a plain buy: the event proposes
    Replace; after commit there are 100 shares, not 200, with basis 4,800.65, and one undo
    restores the plain buy. With the buy reconciled, Replace is refused.
42. Assignment of 3 written puts at 50 with share trades of 100 and 200: two transactions,
    300 shares, no contracts left. With share trades of 100 and 100: needs review, nothing
    paired.
43. Sell to close 1 with nothing held offers Move contracts in first; with cost 400.00 and a
    sale amount of 650.00 the gain is 250.00.
44. A hand-entered `inv.option_buy` equal to test 31's first activity is a match. With amount
    1,020.00 instead, the row is new and needs review, naming the hand-entered one.
45. A book whose committed batch holds two option activities as unsupported, 60 days old: the
    next sync's request starts at the older one's date; both stage as option trades, leave
    **Not recorded**, and are not auto-committed although the link is. After commit the list
    is empty. The following sync starts at the usual date.
46. As test 45, with one ignored and one recorded by hand: the ignored one does not move the
    start date and, if returned, starts skipped; the other is a duplicate.
47. `option_symbol` null, an index underlying, 0.5 contracts and a `TRANSFER` of a contract
    are each unsupported with their reason and listed by `inv.unrecorded`.
48. Positions: −1 of a contract with 1 written in the book agrees, and its price is stored
    per share; with none in the book the difference offers written contracts moved in.
    After a batch with test 38's row the check expects 100 more XYZ and 5,000.00 less cash.
49. Two different contracts bought on one date with equal units, price and amount are two
    trades; a re-sent activity with a new id is still recognised.

The clean-room check above holds for this revision: vendor documentation, MoneyKeep's own
specs and code, and the owner's screenshot of MoneyKeep only.
