# Spec: Phone capture — capture server, WASM client, Cloudflare Tunnel and Pages (Phase 6b)

- **Area / module:** `expenses` (phone capture); new apps `moneykeep-server` and
  `moneykeep-capture` (WASM); shared crate `mc-capture-api`
- **Spec writer:** Claude session 2026-10-23 (spec-writer role; no target or prior-art source read)
- **Date:** 2026-10-23
- **Status:** draft

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Vendor doc | Cloudflare Tunnel (cloudflared) documentation — public hostnames routed to a local service | The server listens on loopback; `cloudflared` connects outward, so no port is opened on the router |
| 2 | Vendor doc | Cloudflare Access — CORS (https://developers.cloudflare.com/cloudflare-one/access-controls/applications/http-apps/authorization-cookie/cors/) | Browsers send no cookies on preflight, so Access blocks cross-origin preflights; recommended alternative: a Worker on the calling domain's `/api/*` path that forwards with a service token |
| 3 | Vendor doc | Cloudflare Access — Validate JWTs (https://developers.cloudflare.com/cloudflare-one/access-controls/applications/http-apps/authorization-cookie/validating-json/) | Header `Cf-Access-Jwt-Assertion`; certs at `https://<team>.cloudflareaccess.com/cdn-cgi/access/certs`; check `iss` = team domain, `aud` = application AUD tag, expiry; RS256; keys rotate (every 6 weeks by default, old keys valid 7 days) — fetch at runtime, match `kid` |
| 4 | Vendor doc | Cloudflare Pages and Pages Functions (`functions/` directory routing, environment secrets), Access service tokens (`CF-Access-Client-Id`, `CF-Access-Client-Secret` headers) | |
| 5 | Standard | HTML Living Standard — `input type=file`, `accept`, `capture` (`environment` = rear camera on supporting phones; ignored elsewhere, falling back to a file picker), `multiple`; IndexedDB; Fetch; Canvas `toBlob` | |
| 6 | Standard | RFC 9110 (HTTP), RFC 6750 (bearer tokens), RFC 7519 / 7515 (JWT/JWS), RFC 8259 (JSON), CSP Level 3 | |
| 7 | Library docs | eframe/egui web (wasm32) documentation, wasm-bindgen / web-sys documentation, Trunk documentation | |
| 8 | Spec | `expenses.md`, `connectivity.md` (secrets rules), `input-safety.md`, `book-encryption.md` | |
| 9 | Owner request | 2026-10-23: WASM client on Cloudflare Pages via Cloudflare Tunnel; camera and device photos; manual entry on the phone; single submitter; always-on server; OCR later. Owner already runs Cloudflare Tunnel at home | |

No target product was observed.

## Purpose

Let the owner photograph receipts and enter expenses on a phone anywhere; the
expenses wait safely at home until the desktop app collects them into the book.

## Architecture

```
Phone browser ──HTTPS──> Cloudflare Pages site (WASM client + /api/* Function)
                               │  (Access login; Function adds service token)
                               ▼
                    Cloudflare Access ──> Tunnel hostname ──> cloudflared (home)
                                                                  │ loopback
                                                                  ▼
                                                  moneykeep-server (127.0.0.1:8787)
                                                                  ▲  desktop token
                                       MoneyKeep desktop app ────┘  (collects, publishes lists)
```

- **The book never leaves the desktop.** The server holds only an **inbox** of
  submissions (expense fields + receipt images) and a small **lists** document the
  desktop publishes (category names, paid-with choices, recent merchants). The
  server never opens a book and needs no book password.
- Everything the phone sends is a *proposal*: it becomes a draft/ready expense in the
  book only when the desktop collects it, and posts only through `expenses.md` rules.

### Crates and apps

- `crates/mc-capture-api`: the request/response types (serde), limits and validation
  shared by server, desktop and client. No IO. Compiles for wasm32.
- `apps/moneykeep-server`: headless binary. Only crate besides `mc-connect` and the
  apps allowed to do network IO (xtask layering/denied-crate rules extended). It does
  not depend on `mc-store` or `mc-commands`.
- `apps/moneykeep-capture`: eframe web app (wasm32-unknown-unknown) built with Trunk
  into `dist/`, plus `web/functions/api/[[path]].js` (the Pages Function) and
  `web/_headers` (security headers). Depends on `mc-capture-api` only (and egui,
  eframe, wasm-bindgen, web-sys, js-sys).

## Behaviour

### Capture server (`moneykeep-server`)

- **Commands:** `moneykeep-server init --data DIR` (creates the data folder, the
  inbox store, a random **desktop token** printed once, and a config file);
  `moneykeep-server run --data DIR`; `moneykeep-server rotate-desktop-token`;
  `moneykeep-server status`. Runs as a foreground process suitable for a Windows
  service wrapper or systemd; the deploy guide shows both.
- **Listen address:** `127.0.0.1:8787` by default; any non-loopback address requires
  `--allow-lan` and prints a warning. Plain HTTP only on loopback/LAN; TLS is
  Cloudflare's job.
- **Config** (`server.toml`): `access_team_domain`, `access_aud` (required unless
  `access_required = false`, which is allowed only when listening on loopback and is
  meant for local testing), `max_receipt_mb` (default 10), `max_receipts_per_expense`
  (10), `inbox_limit_mb` (default 1,000).
- **Store:** a single SQLite file in the data folder. Receipt bytes and expense fields
  are encrypted at rest with XChaCha20-Poly1305 (same primitives as
  `book-encryption.md`) under a 256-bit key kept in the OS credential store, or, where
  none exists (headless Linux), in `inbox.key` in the data folder with owner-only
  permissions (the guide says to protect the folder). Items are deleted once the
  desktop acknowledges them.

#### Authentication — every request must pass all that apply

1. **Cloudflare Access JWT** (`Cf-Access-Jwt-Assertion`): verified per source 3 —
   RS256 signature against the team's certs (fetched over HTTPS from the team domain,
   cached, refreshed on unknown `kid` at most once a minute), `iss`, `aud`, `exp`/`nbf`
   with 60 s leeway. Missing or invalid → 401 with no detail beyond "Not signed in".
2. **Bearer token** (`Authorization: Bearer …`, RFC 6750): either the **desktop token**
   (desktop API) or a **device token** (phone API). Tokens are 256-bit random,
   Base64URL; the server stores only SHA-256 hashes and compares in constant time.
3. Rate limits per token: 60 requests/min, 200 MB/day uploads; failed auth: 10/min per
   source address, then 15-minute backoff.

#### Phone API (`/api/v1`, device token)

| Method & path | Purpose |
|---|---|
| `POST /pair` {code, device_name} | Exchanges a one-time pairing code (see desktop) for a device token. Code: 8 characters from an unambiguous alphabet, valid 10 minutes, single use, 5 wrong tries invalidate it. No bearer token needed (Access JWT still required) |
| `GET /lists` | Categories, paid-with choices, recent merchants (≤ 200), tag lists, base currency, book profile name |
| `POST /receipts` (body: image bytes; `Content-Type` image/jpeg or image/png; ≤ max_receipt_mb) | Stores an uploaded receipt; returns `receipt_id`. The server decodes, auto-rotates, **strips all metadata incl. GPS**, limits to 2,400 px, re-encodes (as `expenses.md`); refuses anything else with a clear message |
| `POST /expenses` {client_id (UUID), date, merchant, amount, category?, paid_with?, purpose?, tags?, receipt_ids[]} | Creates a submission; `client_id` makes retries idempotent. Fields validated by `mc-capture-api` (lengths, amount > 0 with ≤ 2 decimals, date within ±400 days of today) |
| `GET /expenses` | This device's submissions not yet collected, plus the last 50 collected (status `waiting` / `collected`, collected time) |
| `PATCH /expenses/{id}`, `DELETE /expenses/{id}` | Only while `waiting` |
| `DELETE /receipts/{id}` | Only while not part of a collected submission |

Receipt-only submissions (photos without fields) are allowed: they become inbox
receipts on the desktop.

#### Desktop API (`/api/v1/desktop`, desktop token)

| Method & path | Purpose |
|---|---|
| `PUT /lists` | Publishes the lists document (from the open book) |
| `GET /inbox` | Waiting submissions with receipt metadata |
| `GET /receipts/{id}` | Receipt bytes |
| `POST /inbox/{id}/ack` | Marks collected; deletes stored bytes after 24 h (kept briefly so a failed desktop commit can retry) |
| `POST /pairing-codes` | Creates a pairing code |
| `GET /devices`, `DELETE /devices/{id}` | Lists paired phones (name, paired, last seen), revokes one |

- Responses never include tokens or keys; logs record method, path template, status
  and timing only (no bodies, no tokens, no amounts or merchants).

### Desktop app

- Settings → **Phone capture** (shown while `expenses` is on): **Server address**
  (`https://…` or `http://127.0.0.1:…`/LAN with a "This network is trusted" tick),
  **Desktop token** (masked; stored per `connectivity.md` secrets rules), **Test
  connection**, **Pair a phone…** (shows the pairing code large, with its expiry
  countdown and the client's address to open), **Paired phones** list with Revoke,
  **Collect automatically** (on book open and every 15 minutes while open; default
  on).
- **Collect:** downloads waiting submissions, creates expenses (`source` phone; status
  `ready` when complete, else `draft`) and receipts (inbox if no fields) in one book
  transaction, then acknowledges them. Names are resolved against the book: unknown
  category/paid-with → left empty (draft) with a note "Category from phone not found:
  <text>". Collected items show in Expenses with a "From phone" badge and Home
  Attention "N expenses from your phone to review".
- **Publish lists** after collecting and whenever accounts change (debounced 1 min).
- Commands: `capture.settings`, `capture.set_server` (MCP no — token), `capture.test`,
  `capture.collect`, `capture.pair_code` (MCP no), `capture.devices`,
  `capture.revoke_device`. Network calls happen before the book write (as
  `connectivity.md` revision 2).

### WASM client (`moneykeep-capture`)

- Phone-first layout (portrait, 360–430 px wide, also usable on tablets/desktop
  browsers); text size follows the browser; tap targets ≥ 44 px.
- **Pair screen** (first run): "Enter the code shown in MoneyKeep on your computer",
  8-character field, device name (default from the browser), Pair. The device token is
  stored in IndexedDB; **Sign out** on the menu deletes it.
- **Home:** three large buttons — **Take photo** (opens the rear camera via a file
  input with `accept="image/*"` and `capture="environment"`), **Choose photos** (file
  input `accept="image/*" multiple`, no capture), **Enter expense** (form without a
  photo) — and below them the **Outbox** and **Sent** lists.
- **Expense form:** photo strip (thumbnails, add more, remove), Date (defaults to
  today; date picker), Merchant (suggestions from recent merchants), Amount (numeric
  keypad, `inputmode="decimal"`), Category and Paid with (pickers from the lists;
  optional), Purpose (optional), tags when published. **Send** (primary) and **Save
  for later**.
- **Before upload** the client scales photos so the longer side is ≤ 2,400 px and
  re-encodes as JPEG (quality 0.85) via a canvas, which also drops metadata; HEIC or
  unsupported types show "This photo type isn't supported — set your camera to save
  JPEG (Most Compatible)". The server re-checks everything anyway.
- **Offline-first:** every submission is saved to IndexedDB first (Outbox) and sent
  when online (on load, on `online` events, and every 60 s while open); retries with
  backoff; each expense keeps its `client_id` so a retry never duplicates. Outbox items
  can be edited or deleted before sending.
- **Sent:** status from `GET /expenses` (Waiting for your computer / Collected on
  <date>); waiting items can be edited or deleted.
- No third-party scripts, analytics or fonts from other hosts. `web/_headers` sets:
  `Content-Security-Policy: default-src 'self'; script-src 'self' 'wasm-unsafe-eval';
  img-src 'self' blob: data:; connect-src 'self'; style-src 'self' 'unsafe-inline';
  frame-ancestors 'none'; base-uri 'none'; form-action 'none'`,
  `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`,
  `Permissions-Policy: camera=(self), geolocation=()`.
- **Pages Function** `web/functions/api/[[path]].js`: forwards `/api/*` requests
  (method, path, query, body, `Content-Type`, `Authorization`) to
  `CAPTURE_API_ORIGIN` (the tunnel hostname, env var) adding `CF-Access-Client-Id` and
  `CF-Access-Client-Secret` from Pages secrets; strips `Cookie` and `Set-Cookie`;
  refuses bodies over 12 MB; only forwards to that one origin. The browser therefore
  talks only to its own origin (no CORS).

### Deployment guide

`docs/deploy/phone-capture.md` (written by the implementer from the vendor docs, in
plain steps): install and init the server; run it as a service (Windows and Linux);
create a Cloudflare Tunnel public hostname (e.g. `capture-api.<domain>`) to
`http://127.0.0.1:8787`; protect **both** the Pages site and the API hostname with
Cloudflare Access (an Allow policy for the owner's email; a Service Auth policy for the
service token on the API app); create the service token; deploy `dist/` + `web/` to
Pages (custom domain e.g. `capture.<domain>`), set `CAPTURE_API_ORIGIN`,
`CF_ACCESS_CLIENT_ID`, `CF_ACCESS_CLIENT_SECRET` as Pages secrets; put the team
domain and API AUD tag in `server.toml`; set the desktop's server address and token;
pair the phone; add to home screen. Also: how to revoke a lost phone, rotate tokens,
and what to back up (nothing essential: the inbox is temporary).

## Settings

| Key | Where | Default |
|---|---|---|
| `capture.server_url`, desktop token | book's secrets (per connectivity) | none |
| `capture.auto_collect` | module `expenses` | true |
| `capture.collect_minutes` | module `expenses`, 5–240 | 15 |

## Edge cases

- Desktop closed for weeks: the inbox keeps items (up to `inbox_limit_mb`, then
  uploads get 507 "Storage full — open MoneyKeep on your computer to collect").
- Server clock skew beyond JWT leeway: 401 with a log line about the clock.
- A phone revoked while offline: its outbox stays on the phone and shows "This phone
  was disconnected — pair again to send" on the next try.
- Lists not yet published: the form still works with free text; the desktop resolves
  names on collect.
- Several books on one desktop: the server serves one book's lists; collecting into a
  different book is allowed but warns when the lists came from another book (book id
  stored with the lists).

## Acceptance tests

Server (integration tests against an in-process server on loopback with a test RSA
key and a fake certs endpoint; no internet):

1. A request without `Cf-Access-Jwt-Assertion`, with a bad signature, wrong `aud`,
   wrong `iss` or expired token → 401; a valid JWT plus valid device token → 200.
2. Unknown `kid` triggers one certs refresh; a rotated key is accepted after refresh.
3. Pairing: a code exchanges once for a device token; reuse, expiry (10 min) and the
   6th wrong try fail; the stored token is only a hash (DB file scanned for the token
   text).
4. Revoking a device makes its next request 401.
5. Uploading a JPEG with GPS EXIF stores an image with no EXIF; a 12 MB body → 413; a
   PNG decompression bomb → 422 "This picture can't be read."
6. `POST /expenses` twice with the same `client_id` creates one submission.
7. Field validation: amount 0, amount 1.005, a 501-char purpose and a date 2 years
   ahead are refused with messages.
8. Inbox data at rest: the SQLite file does not contain a known merchant string or the
   JPEG's bytes in clear.
9. Binding to `0.0.0.0` without `--allow-lan` refuses to start; `access_required =
   false` on a non-loopback address refuses to start.
10. Logs from a full submission contain no token, merchant or amount.

Desktop:

11. `capture.collect` against the test server creates one ready expense with its
    receipt and one inbox receipt for a photo-only submission, acknowledges both, and
    a second collect creates nothing.
12. An unknown category from the phone creates a draft with the note.
13. Lists published contain expense categories and paid-with choices but no balances,
    account numbers or transactions.
14. MCP does not list `capture.set_server` or `capture.pair_code`.

Client (logic tests run natively; plus a wasm32 build in CI):

15. The outbox keeps a submission across a reload (IndexedDB layer mocked behind a
    trait) and sends it when online; a failed send retries with backoff and the same
    `client_id`.
16. Photo scaling chooses ≤ 2,400 px on the longer side and keeps aspect.
17. `cargo build -p moneykeep-capture --target wasm32-unknown-unknown` succeeds in
    `cargo xtask ci` (skipped with a clear message only if the target cannot be
    installed in the CI environment).
18. The Pages Function forwards only to `CAPTURE_API_ORIGIN`, adds the two service
    token headers, strips cookies and refuses a 13 MB body (tested with a small Node or
    Workers-compatible test runner if available; otherwise reviewed and documented as
    untested).
19. `web/_headers` contains the CSP and other headers exactly as listed.

## Clean-room check

- [x] No code, pseudo-code from source, or internal identifiers from any target or prior-art project
- [x] No copied UI wording, layouts or screenshots
- [x] Every claim traceable to a source above
