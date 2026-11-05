# Spec: Phone capture — capture server, WASM client, Cloudflare Tunnel and Pages (Phase 6b)

- **Area / module:** `expenses` (phone capture); new apps `moneykeep-server` and
  `moneykeep-capture` (WASM); shared crate `mk-capture-api`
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

- `crates/mk-capture-api`: the request/response types (serde), limits and validation
  shared by server, desktop and client. No IO. Compiles for wasm32.
- `apps/moneykeep-server`: headless binary. Only crate besides `mk-connect` and the
  apps allowed to do network IO (xtask layering/denied-crate rules extended). It does
  not depend on `mk-store` or `mk-commands`.
- `apps/moneykeep-capture`: eframe web app (wasm32-unknown-unknown) built with Trunk
  into `dist/`, plus `web/functions/api/[[path]].js` (the Pages Function) and
  `web/_headers` (security headers). Depends on `mk-capture-api` only (and egui,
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
| `POST /expenses` {client_id (UUID), date, merchant, amount, category?, paid_with?, purpose?, tags?, receipt_ids[]} | Creates a submission; `client_id` makes retries idempotent. Fields validated by `mk-capture-api` (lengths, amount > 0 with ≤ 2 decimals, date within ±400 days of today) |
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

## Revision 2 (2026-10-26) — one address, guided setup, status light (owner request)

Sources added: Cloudflare API — create a remotely-managed tunnel
(https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/get-started/create-remote-tunnel-api/):
`POST /accounts/{account}/cfd_tunnel` (`config_src: cloudflare`, returns id and
token), `PUT …/cfd_tunnel/{id}/configurations` (ingress list ending with a catch-all),
proxied CNAME `<id>.cfargotunnel.com` via `POST /zones/{zone}/dns_records`,
`cloudflared service install <token>`, status via `GET …/cfd_tunnel/{id}`; token
permissions Cloudflare Tunnel Edit and DNS Edit. Cloudflare Pages Direct Upload
(drag-and-drop cannot deploy a `functions` folder — the reason Pages is dropped).
Cloudflare Access application, policy and service-token endpoints and the
organization's team domain (`/accounts/{account}/access/apps`, `…/policies`,
`…/service_tokens`, `…/access/organizations`) from the Cloudflare API reference.
Owner decisions 2026-10-26: serve the phone app from the capture server; the server
runs on the same PC as MoneyKeep; delete the Cloudflare token after setup by default.

### A. One address — Cloudflare Pages removed

- The capture server serves the phone app itself (the WASM client's files embedded in
  the server program at build time) at `/` on the same hostname as the API. There is
  one public hostname (default `capture.<domain>`), one Access application, no Pages
  project, no Pages Function, no `CAPTURE_API_ORIGIN`, and no service token between
  Pages and the server. Requests are same-origin, so there is no CORS.
- The security headers of `web/_headers` are sent by the server on every page
  response (unchanged values; `connect-src 'self'` now means the same hostname).
- Phone requests still need the Access JWT and the device token, as before.
- AT18 (Pages Function) is withdrawn; AT19 now checks the server's response headers.
- `web/functions/` and `web/_headers` are removed; the deploy guide is rewritten for
  the guided setup (section B) with a manual fallback.

### B. Guided setup (desktop)

Turning on **Phone capture** (Settings → Phone capture → **Set up phone capture…**)
opens a step-by-step dialog. Each step has one primary button that does the work and
shows a check mark or a plain error with **Try again**. Steps:

1. **Before you start** (text and links only): you need your domain on Cloudflare,
   Zero Trust turned on once in the Cloudflare dashboard (team name, free plan), and
   an **API token** created with these permissions — shown as a checklist with a
   **Copy list** button: Account · Cloudflare Tunnel · Edit; Account · Access: Apps and
   Policies · Edit; Account · Access: Service Tokens · Edit; Account · Access:
   Organizations, Identity Providers, and Groups · Read; Zone · DNS · Edit (for the
   chosen zone); Zone · Zone · Read. Button **Open Cloudflare token page** (opens the
   browser).
2. **Connect to Cloudflare:** paste the token (masked). **Check token** verifies it,
   lists the accounts and zones it can see (pick if more than one) and reports any
   missing permission by name.
3. **Choose the address and who can sign in:** subdomain (default `capture`), shown
   as the full address; email address(es) allowed (default the user's email if known,
   else empty, required). The address must not already exist in DNS unless it was
   made by MoneyKeep.
4. **Where does your tunnel run?** MoneyKeep lists the account's existing tunnels.
   Choices:
   - **Create a new tunnel on this computer** (default when none is running here);
   - **Add to my existing tunnel <name>** — then: **This computer** or **Another
     device on my network** (e.g. a router or server). For another device, the server
     must listen on the computer's LAN address (it is set to `--allow-lan` on that one
     address only) and the ingress service becomes `http://<this computer's LAN
     address>:8787`; the dialog shows which address it detected and lets the user
     change it.
5. **Install:** **Install** asks Windows for permission once (UAC) and then:
   - installs `moneykeep-server` as a background service that starts with the
     computer (data folder under the user's application data, owner-only), runs
     `init`, keeps the desktop token in MoneyKeep's secrets;
   - for a new tunnel: creates it through the API, and installs `cloudflared` as a
     service with the tunnel token — using an existing `cloudflared` installation if
     present, otherwise downloading the official Windows installer from Cloudflare's
     GitHub releases over HTTPS and refusing it unless its Authenticode signature is
     valid and issued to Cloudflare; an existing `cloudflared` service running a
     different tunnel is never replaced (the user is told to choose "Add to my
     existing tunnel");
   - sets the tunnel's ingress (keeping existing rules of an existing tunnel, adding
     the new hostname before the catch-all) and creates the proxied DNS record;
   - creates the Access application for the hostname with an Allow policy for the
     emails, reads its AUD tag and the team domain, and writes both into
     `server.toml`;
   - creates an Access **service token** "MoneyKeep desktop status" with a Service
     Auth policy on the same application, stored in MoneyKeep's secrets; the server
     accepts a service-token identity only for `GET /api/v1/health` and the desktop
     API (which still also needs the desktop token). This lets the desktop reach the
     server through the public address for the status check and when away from home.
   On Linux/macOS the same steps use systemd/launchd and an existing `cloudflared`
   (download not attempted; the dialog says how to install it).
6. **Check:** runs the status checks (section C) and shows the light.
7. **Pair your phone:** shows a **QR code** of `https://<address>/#pair=<code>` with
   the 8-character code under it and the countdown. The fragment is never sent to the
   server; the phone app reads it and fills the code. Scanning opens the page, the
   phone signs in with Cloudflare's email code once, and pairing completes.
8. **Finish:** a tick box **Delete Cloudflare token — each change requires a new
   token**, ticked by default. Ticked: MoneyKeep erases its stored copy of the API
   token and shows a link to Cloudflare's token page to revoke it there too (a token
   can only delete itself at Cloudflare with extra permissions, which are not asked
   for). Unticked: the token stays in MoneyKeep's secrets for later changes.

Later changes (address, emails, remove phone capture) start the same dialog at the
relevant step and ask for a token when none is stored. **Remove phone capture**
deletes, through the API, what setup created (DNS record, ingress rule or tunnel,
Access application, policies, service token) and uninstalls the services, after a
confirmation listing them.

Each API call is logged in the setup dialog's **Details** list (method, path
template, result) without tokens. Cloudflare API errors are shown with their message.
Network calls never happen inside a book write.

### C. Status light

- A round light in the top bar to the left of the Calculator button (revision 25),
  shown while phone capture is set up, plus a large one at the top of Settings →
  Phone capture.
- Checks every 60 s while the app is open (and on **Check now**):
  1. **Server:** `GET /api/v1/health` on the local address → running, version.
  2. **Internet path:** `GET https://<address>/api/v1/health` with the service token →
     Cloudflare, Access, the tunnel and the server all work.
  3. **Collect:** the last collect succeeded (or none was due).
- Colours (with shapes and text for colour-blind users, WCAG 1.4.1):
  - **Green** (filled circle) "Phone capture is working" — 1 and 2 pass, 3 not failing.
  - **Yellow** (circle with "!") — something is partly wrong; the tooltip names it:
    "The internet address isn't reaching your computer (tunnel down?)", "Collecting
    from the server failed: <reason>", "Server version differs from the app".
  - **Red** (circle with "×") "Phone capture isn't working: the server isn't
    running" (1 fails) — with **Start server** when the service exists but is
    stopped.
  - **Grey** (hollow circle) "Phone capture is off".
- Tooltip also shows: last phone activity (time of the newest submission received),
  items waiting, last check time. Clicking the light opens Settings → Phone capture.
- Accessible name "Phone capture status: <state text>".
- `GET /api/v1/health` returns only `{"ok": true, "version": "…"}`; no counts or names
  without the desktop token. Waiting count and last activity come from
  `GET /api/v1/desktop/status` (desktop token).

### D. Building

`cargo xtask dist-capture` (new) installs the wasm32 target and Trunk if missing,
builds the phone app, and builds `moneykeep-server` with it embedded. The deploy
guide and the setup dialog say to run it once before setup when the server program is
missing. A server built without the embedded app serves a page saying "The phone app
wasn't built into this server — run cargo xtask dist-capture".

### Commands added

`capture.setup_check_token` {token} (MCP no), `capture.setup_plan` {…} (dry run: what
will be created), `capture.setup_apply` (MCP no), `capture.setup_remove` (MCP no),
`capture.status` (MCP yes), `capture.forget_cloudflare_token` (MCP no).

### Acceptance tests (Cloudflare API and services faked; no internet)

20. Check token reports missing permissions by name and lists accounts and zones.
21. Setup with "Create a new tunnel": calls create tunnel, configurations (hostname
    then catch-all), DNS CNAME to `<id>.cfargotunnel.com` proxied, Access app, Allow
    policy with the emails, service token and Service Auth policy; writes AUD and team
    domain to `server.toml`; installs both services (fake service manager).
22. "Add to my existing tunnel" keeps the tunnel's existing ingress rules and inserts
    the new hostname before the catch-all; "another device" uses the LAN address.
23. An existing `cloudflared` service with a different tunnel is not replaced.
24. A downloaded `cloudflared` installer with an invalid signature is refused.
25. Finish with Delete Cloudflare token ticked erases the stored token; unticked keeps
    it; the token never appears in logs, config or the Details list.
26. The QR code decodes to `https://<address>/#pair=<code>`; the phone app reads the
    fragment and pre-fills the code; the fragment is not in any server request.
27. Status: local health ok + public health ok → green; public fails → yellow with the
    tunnel text; local fails → red with Start server; feature off → grey; accessible
    name matches.
28. A service-token identity can call `/api/v1/health` and the desktop API (with the
    desktop token) but not the phone API.
29. The server serves the phone app at `/` with the security headers; without an
    embedded app it serves the explanatory page.
30. Remove phone capture deletes exactly what setup created and uninstalls the
    services.

## Revision 3 (2026-10-27) — installable app (PWA) and lasting pairing (owner report)

Owner report: after closing the phone's browser window, the phone app asks to pair
again. Owner request: make it an installable app (PWA) whose pairing lasts.

Sources: W3C Web Application Manifest; W3C Service Workers; WHATWG Storage Standard
(`navigator.storage.persist()`, persistent vs best-effort storage); browser vendors'
install requirements (manifest with name, icons of 192 and 512 px, `start_url`,
`display`, served over HTTPS); Cloudflare Access application `session_duration`.

### Installable app

- `manifest.webmanifest`: `name` "MoneyKeep capture", `short_name` "Capture",
  `id` "/", `start_url` "/", `scope` "/", `display` "standalone", `orientation`
  "portrait", theme and background colours, and **icons** 192 × 192 and 512 × 512 PNG
  (`purpose` "any" and a "maskable" 512 version) plus a 180 × 180 `apple-touch-icon`
  linked from `index.html` (with `apple-mobile-web-app-capable` and title metas). The
  icons are the MoneyKeep calculator drawing (`app-desktop.md` revision 25), generated
  at build time by the server build (or committed as generated files with their
  generator) — no third-party artwork.
- A **service worker** `sw.js` (scope `/`): caches the app shell (index.html, start.js,
  the wasm module and its JS glue, manifest, icons) on install under a versioned cache
  name; serves the shell cache-first so the app opens offline and the outbox works;
  never caches `/api/*` requests or responses; deletes old caches on activate.
  Registered from `start.js` after load.
- The server serves `manifest.webmanifest` as `application/manifest+json` and
  `sw.js` with `Cache-Control: no-cache`; the CSP gains `worker-src 'self';
  manifest-src 'self'`.
- The app shows an **Install** hint once on the home screen when the browser offers
  installation (`beforeinstallprompt`: an **Install app** button); on iPhone/iPad
  (no such event) it shows "To install: tap Share, then Add to Home Screen". Dismissible;
  not shown when already running installed (`display-mode: standalone`).

### Lasting pairing

- After pairing (and at each start when paired), the app calls
  `navigator.storage.persist()` so the browser keeps its storage; the result is
  remembered and shown in the menu's **About this phone** ("Storage: kept" / "Storage:
  may be cleared by the browser").
- The device token is written to IndexedDB **and the app waits for the write
  transaction to complete** before showing the paired home screen; a failed write
  shows "This browser didn't save the pairing (private browsing?)".
- The app must never forget the token except on **Sign out** or when the server
  answers `not_paired` for it. Every other failure (offline, Cloudflare Access login
  page instead of JSON, 5xx, timeouts) keeps the token and shows the matching message.
  When Access's session has ended, API calls get Access's login redirect instead of
  JSON: the app shows "Sign in to Cloudflare again" with a **Sign in** button that
  reloads the page (so Access shows its login) — the pairing is kept.
- When the app opens without a token, the Pair screen explains why when known:
  "This phone was disconnected from your computer" (server said not_paired earlier,
  remembered as a flag), or "This browser cleared the app's storage" (a marker in
  `localStorage` shows it had been paired before but IndexedDB is empty).
- **iPhone/iPad note** shown on the Pair screen when running in Safari (not
  installed): "Install the app first (Share → Add to Home Screen), then pair inside
  it — the installed app keeps its own pairing."
- **Access session length:** guided setup (revision 2) sets the Access application's
  `session_duration` to **30 days** (`720h`) so the phone rarely needs to sign in
  again; existing setups are updated by the dialog's **Repair** action (new, uses a
  token like other changes). The deploy guide's manual steps say the same.

### Acceptance tests

31. The manifest has the fields above and both icon sizes; `/manifest.webmanifest` is
    served as `application/manifest+json`; `/sw.js` with `Cache-Control: no-cache`;
    the icons decode as PNG at the stated sizes.
32. The service worker script caches only shell files and contains a rule that
    `/api/` requests go to the network (checked by a JS test with Node 22 using a
    minimal fake of the service-worker globals).
33. A Cloudflare Access login redirect (HTTP 302 to the team domain, or an HTML 200)
    in answer to `/api/v1/lists` keeps the token and shows "Sign in to Cloudflare
    again"; a 401 `not_paired` clears it and shows the disconnected message; a network
    failure keeps it.
34. Pairing waits for the storage write; a storage failure shows the private-browsing
    message; the token survives a simulated restart (fake storage reloaded).
35. The CSP header includes `worker-src 'self'` and `manifest-src 'self'`.
36. Guided setup creates the Access application with `session_duration` "720h";
    Repair updates an existing application's session duration.

## Revision 4 (2026-10-27) — updating the server, menu position (owner reports)

Owner reports: rebuilding the server failed because the running service locks
`target\release\moneykeep-server.exe` ("failed to remove file"), and stopping the
service from a normal PowerShell window is refused; the phone kept getting the old app.
Owner request: the phone app's menu button belongs at the left of the title bar.

### Server runs from its own copy

- Setup (and Repair) installs the server program into a fixed **install folder**
  (Windows: `%ProgramFiles%\MoneyKeep\capture\moneykeep-server.exe`; Linux/macOS:
  `~/.local/share/moneykeep/capture/` / `~/Library/Application Support/MoneyKeep/capture/`)
  and registers the service with that path — never the build folder. Building the
  project therefore never touches the running program.
- Existing installs whose service points at the build folder are moved by the
  **Update server** action below (it re-registers the service path).

### Update server (desktop)

- The status light turns **yellow** with "The capture server is older than this app"
  (or "…newer…") when `GET /api/v1/health`'s `version` (which includes the build's
  git commit) differs from the desktop's, with an **Update server** button in the
  tooltip and in Settings → Phone capture.
- **Update server**: finds the newly built server program (next to the desktop
  program, i.e. `target\release`, or on PATH); refuses with "Build it first: cargo
  xtask dist-capture" when missing or when it has no phone app embedded or is not
  newer; otherwise asks Windows for permission once (UAC) and, elevated: stops the
  service, waits for the process to exit (up to 30 s, then ends it), copies the new
  program into the install folder (keeping the old one as `.old` until the new one
  starts and answers health), re-registers the service path if needed, starts it, and
  checks health; on failure restores the old program and starts it.
- `cargo xtask dist-capture` no longer fails when an old service still holds the
  build-folder program: it builds to a temporary target name and reports "Built —
  open MoneyKeep and press Update server" (or, when the service still runs from the
  build folder, explains that Update server moves it).
- Command `capture.update_server` (MCP no).

### Service permissions

- On Windows the service keeps the default service security (administrators can
  stop/start it). MoneyKeep never asks the user to type service commands: Start
  server, Update server and Remove use the one-time permission prompt.

### Phone app title bar

- The menu button (☰, drawn as three lines, not a font glyph) is the **first** item
  at the left of the title bar, followed by "MoneyKeep capture"; the menu opens
  below it, left-aligned. Tap target ≥ 44 px.

### Acceptance tests

37. Setup registers the service with the install-folder path (fake service manager);
    a build-folder path in an existing registration is replaced by Update server.
38. Version differs → yellow with the update text and button; Update server stops,
    copies, restarts and verifies (fakes); a failed start restores the old program.
39. Update server refuses a missing server program or one without the embedded app,
    with the build message.
40. The phone app's first title-bar widget is the menu button (accessible name
    "Menu"), left of the title.

### Revision 4a (2026-10-28) — version comparison (owner report)

Owner report: Update server refused "The built server program
(0.0.1+1793216209.59ebe798226f) is not newer than the running one (0.0.1)". Servers
built before revision 4 report no build information. Rules:

- A version **with** build information is newer than the same package version
  **without** it.
- Same package version, both with build information: the later build time is newer;
  equal times with different commits, or any order that can't be decided, count as
  "different" — Update server then asks "The built server can't be compared with the
  running one. Update anyway?" (Update / Cancel) instead of refusing.
- Only an equal version (same build time and commit) or an older one is refused, with
  "The running server is already this build" / "…newer than the built one".

Tests 41: `0.0.1+…` vs `0.0.1` → newer and the update proceeds; equal → refused with
the "already this build" text; undecidable → the confirmation; older → refused.

## Revision 5 (2026-10-28) — tiles on the phone home screen (owner request)

The phone app's home screen shows its three actions as **tiles** in a grid (2 per row
on phones, 3 on wider screens): each tile is a rounded square about 120–160 px, with a
large drawn icon above a short label — **Take photo** (camera), **Choose photos**
(picture/gallery), **Enter expense** (receipt with a pencil) — plus **Outbox**
(tray with an up arrow, with a count badge when items wait) and **Sent** (check mark
in a circle). Icons are painted shapes (no font glyphs). Tiles have the app's accent
colour for the three capture actions and a neutral colour for Outbox and Sent; pressed
state darkens; accessible names are the labels (with the count for Outbox). The Outbox
and Sent lists open from their tiles (instead of being always shown below).

Tests 42–43: the home screen shows five tiles in a grid with the labels and icons;
tapping Outbox shows the outbox list; the Outbox tile's accessible name includes the
count.

## Revision 6 (2026-11-05) — Sign in reaches Cloudflare; the phone gets updates (owner report)

Owner report: on the phone, pairing shows "Sign in to Cloudflare again"; pressing
**Sign in** shows no Cloudflare sign-in, only the Pair screen again. Another browser
tab behaves the same.

Cause: the revision 3 service worker serves the app shell **cache-first**. **Sign in**
reloads the page, the reload is answered from the cache, and the request never reaches
Cloudflare Access, so Access cannot show its sign-in. The same rule means a phone keeps
the cached app until the cache name changes, so updates (including the Slint phone app)
may never reach it.

Sources: W3C Service Workers (`FetchEvent.respondWith`, `Request.mode` "navigate",
opaque-redirect responses to navigations); Fetch Standard (redirect mode "manual",
`Response.type` "opaqueredirect"); Cloudflare Access (unauthenticated requests get a
redirect to the team domain's sign-in, which returns to the original URL).

### Service worker

- **Page loads** (requests with `mode` "navigate" for a shell path) go to the
  **network first**, and the network's answer is used as it is, **including a redirect**
  (an opaque redirect is passed to `respondWith` so the browser follows it to Access's
  sign-in). Only when the network fails (offline, a thrown fetch) is the cached
  `/index.html` (or `/`) used, so the app still opens offline.
- **Other shell files** (the JS glue, the wasm module, start.js, manifest, icons):
  network first; a response that is `ok` (status 200, not opaque) replaces the cached
  copy; a failed fetch, a redirect or any other status falls back to the cached copy
  (and to the network's answer when nothing is cached).
- `/api/` and non-GET requests: unchanged (network, never cached).
- The cache name changes to `moneykeep-capture-v3` so phones holding the old cache drop
  it on activation. A new `sw.js` still calls `skipWaiting()` and `clients.claim()`.

### Sign in button

- **Sign in** navigates to `/` (`location.assign`, replacing the reload), so after
  Access's sign-in the user lands on the app's start page, where the pairing (kept,
  revision 3) is read again. The banner text stays "Sign in to Cloudflare again".
- If the app is running installed (standalone) on iPhone/iPad, the navigation stays in
  the installed app's window (same origin); nothing else changes.

### Acceptance tests (Node test of sw.js with the fake globals, plus the app's unit test)

44. A navigation to `/` while online uses the network's answer; when the network answers
    with an opaque redirect, that redirect is what `respondWith` receives (not the
    cached page).
45. A navigation to `/` while the network fails answers with the cached shell page.
46. A shell file (the wasm module) is fetched from the network and the cache is updated
    with an `ok` answer; when the network fails, or answers with a redirect, the cached
    copy is used.
47. Install uses cache name `moneykeep-capture-v3`; activation deletes
    `moneykeep-capture-v2`.
48. Pressing **Sign in** calls the platform's navigate-to-start (fake platform records
    it) and keeps the token. AT33 stays as it is otherwise.

## Revision 7 (2026-11-05) — phone-friendly expense screen, calendar and amount keypad (owner request)

Owner request: make the phone app more mobile friendly, like a sample page the owner
showed (the page is a layout reference only: it is not committed and nothing is copied
from it). Add a date picker that still defaults to today, and a calculator-like pop-up
of buttons for the amount, with buttons that match the rest of the app.

Everything is drawn by the Slint phone views in the app's own theme (light and dark,
following the system). Nothing is loaded from other hosts, and the CSP is unchanged.

### Whole phone app

- **Top bar** that stays at the top while scrolling. Left to right: a back arrow on
  screens other than Home, the screen title, the status light (connected / waiting /
  offline, as today), and the menu.
- Content is one column, at most 480 px wide and centred, with 16 px side margins.
  Cards have 16 px rounded corners and 16 px padding, and are 12 px apart.
- **Tap targets are at least 48 px tall.** Fields are 52 px tall, and their text is at
  least 16 px so the browser never zooms in. Captions sit above their fields in a
  smaller muted style.
- **Bottom action bar** on the expense form, fixed to the bottom of the screen above
  the system's safe area: **Send** (primary, full width) with **Save for later** (secondary) next to
  it. Cancel becomes the top bar's back arrow, and leaving a form with changes asks
  "Discard this expense?" (Discard / Keep editing).
- Home keeps its revision 5 tiles inside the new frame.

### Expense form (order and look)

1. **Amount card:** a large amount display (32 px, tabular digits, currency symbol
   muted before it) that shows "0.00" in the muted colour until set. The whole card is
   one button, "Amount, <value>"; tapping it opens the **amount keypad**. The amount is
   not a text field on the phone, so the system keyboard never opens for it.
2. **Date:** a field-styled button showing the date in the phone's long form (for
   example "Thu, Nov 5, 2026") with a calendar icon; tapping it opens the
   **calendar**.
3. **Merchant** (text field with the recent-merchant suggestions as chips, as today).
4. **Category** and **Paid with** pickers, then **Purpose** (optional).
5. **Receipt photos:** **Camera** and **Gallery** buttons side by side (same actions as
   Add photo / Choose today) and a row of 64 px thumbnails, each with a remove (×)
   button. Tapping a thumbnail shows it full screen; tap anywhere to close.

### Amount keypad (bottom sheet)

- Slides up from the bottom over a dimmed screen; tapping the dimmed part or Back closes
  it with the value kept as it was when opened.
- Shows the expression and its result at the top (for example "12.50 + 4.25" with
  "= 16.75" below).
- **Quick-add row:** +5, +10, +20, +50 (adds to the current value).
- **Keys** in a 4-column grid, each at least 56 px tall:
  `7 8 9 ÷` / `4 5 6 ×` / `1 2 3 −` / `. 0 ⌫ +`, and a last row **Clear** | **=** |
  **Done**, where Done spans the last two columns.
- Calculator rules: left to right with × and ÷ before + and −; at most 2 decimals typed
  per number; a second "." in one number is ignored; ⌫ removes the last character;
  Clear sets 0; = replaces the expression with its result. **Done** works out the
  expression, rounds to 2 decimals (half away from zero) and puts it in the Amount.
  A result of 0 or less, or a division by zero, shows "Amount must be more than 0"
  in the sheet and does not close it.
- Buttons use the app's own button styles: digits and "." in the normal button style,
  operators in the accent-tinted style, Done in the primary style, Clear in the quiet
  style. Pressed keys darken like other buttons.
- On a computer browser, typing digits, ".", + − * /, Backspace, Enter (= Done) and
  Escape (close) works while the sheet is open.

### Calendar (bottom sheet)

- A new expense's date is **today** (the phone's local date) every time the form opens;
  a saved or sent expense keeps its date.
- The sheet shows the month and year with previous/next month buttons, a weekday row
  (Sunday first), and a grid of days at least 44 × 44 px. Today has a ring, the
  selected day is filled with the accent colour, and days of the next and previous
  months are muted.
- Tapping a day selects it and closes the sheet. A **Today** button jumps back to and
  selects today. Days more than 400 days before or after today (the API's limit) are
  shown disabled.
- Each day has an accessible name such as "Thursday, November 5, 2026", with
  "selected" or "today" added.

### Acceptance tests

49. A new expense form's date is today; tapping Date opens the calendar on today's
    month; tapping a day sets that date and closes; Today selects today; previous and
    next change the month; days beyond 400 days are disabled.
50. Editing a waiting expense keeps its stored date.
51. Tapping the Amount card opens the keypad; "1 2 . 5 0 + 4 . 2 5 Done" sets 16.75;
    "1 0 ÷ 3 Done" sets 3.33; "2 + 3 × 4 =" shows 14; a third decimal digit is
    ignored; ⌫ and Clear work; +20 adds 20.
52. Done with 0, a negative result or a division by zero shows "Amount must be more than
    0" and keeps the sheet open; closing with the dimmed area keeps the old amount.
53. All tap targets on Home, the form, the keypad and the calendar are at least 48 px
    tall (calendar days at least 44 px), checked at 360 px and 430 px wide.
54. The form's bottom bar shows Send and Save for later. Back with changes asks
    "Discard this expense?"; Back with no changes returns Home.
55. Screenshots at 390 × 844, light and dark: Home, the form, the keypad open and the
    calendar open.

## Revision 8 (2026-11-05) — refused Cloudflare tokens are explained; readable pairing fields (owner report)

Owner report: pairing still says "Sign in to Cloudflare again"; **Sign in** reloads
the Pair screen and nothing else, though Cloudflare is signed in in another tab. The
text typed in **Pairing code** and **Name for this phone** cannot be seen until the
field is entered.

Cause (from the owner's `server.log`): after the rename moved the address to
`moneykeepcapture.<domain>`, the phone's requests arrived first **without** a
Cloudflare Access token, then with a token whose **audience** (the Access
application's AUD tag) differs from `access_aud` in `server.toml`. The server answers
both with 401 `not_signed_in`. The phone treats that answer like Access's sign-in
redirect, so it shows **Sign in**; signing in cannot help because Cloudflare already
has a session — the server's settings are what is wrong. The server logs the audience
case only as "access token audience mismatch" and the missing-token case not at all.

Sources: Cloudflare Access application token documentation (the
`Cf-Access-Jwt-Assertion` header; the `aud` claim is the application's AUD tag);
Cloudflare API reference for Access applications (`GET
/accounts/{account}/access/apps/{app}` answers with `domain` and `aud`); WCAG 2.2
success criterion 1.4.3 (contrast at least 4.5:1).

### Server

- A refused token gets a distinct answer: 401 with code `access_refused` when a token
  was sent and failed the check, and 401 `access_missing` when no token was sent and
  the route needs one. `not_signed_in` is no longer sent by the server. Message for
  both: "The capture server did not accept this Cloudflare sign-in. On the computer,
  open phone capture setup and press Check."
- The log says what to fix, never token contents:
  - audience: `access token audience mismatch: expected <configured AUD>, got <AUD(s)
    in the token>` (AUD tags are identifiers, not secrets);
  - missing: `request without a Cloudflare Access token on <path template> — is this
    address behind Access?`;
  - each other `JwtError` as today.
- `GET /api/v1/desktop/status` gains `access_problem`: the latest refusal's log text
  and its time (Unix seconds), or null; it clears after a request passes the Access
  check.

### Phone

- Only a redirect or an HTML page (Access's own sign-in) counts as "sign in again" and
  shows **Sign in**. A 401 with `access_refused` or `access_missing` (or a legacy
  `not_signed_in`) shows the server's message on the Pair screen (and in the outbox
  status) with **no Sign in button**, and keeps any stored pairing.
- The outbox's leftover "Not signed in — reload the page to sign in again" wording is
  replaced by the same message.

### Desktop

- Phone capture setup's status shows `access_problem` when present, in words: "Phone
  requests are being refused by the capture server: <reason>." with a **Check** button.
- **Check** (also run when setup is reopened on a complete setup) reads the Access
  application setup made (`GET …/access/apps/{id}`); when its `aud` differs from the
  recorded one, it records the new value, rewrites `access_aud` in `server.toml` and
  restarts the server (the existing update path); when its `domain` differs from the
  setup's address, it sets the domain to the address (`PUT …/access/apps/{id}`, the
  other fields unchanged). Each change is listed in Details. When the application no
  longer exists, Check says so and offers to create it again (the existing step).

### Pairing fields (all phone text fields)

- Typed text is readable whether or not the field has focus, in light and dark: the
  field fill is its own colour, distinct from the card (light: a slightly darker grey
  than the card; dark: a slightly lighter grey than the card), and the text is the
  theme's main text colour, with contrast at least 4.5:1 against the fill. Placeholder
  text uses the muted colour (at least 4.5:1 too). Focus adds the accent border only;
  it does not change the text colour.

### Tests

56. Server: a token with a different audience gets 401 `access_refused` and the log
    line names both AUDs; no token gets 401 `access_missing` and a log line;
    `desktop/status` reports the latest problem and clears it after a good request.
57. Phone: `access_refused` while pairing shows the message, no **Sign in** button, and
    does not set the sign-in state; a 302 still shows **Sign in** (AT48 unchanged).
58. Desktop: Check with a changed `aud` rewrites `server.toml`, records it and restarts
    the server; a changed domain sends the `PUT`; a missing application is reported.
59. Phone fields, in the real phone window in light and dark: with text in **Pairing
    code** and **Name for this phone** and focus elsewhere, the text colour against the
    field fill measures at least 4.5:1 (read from the drawn colours), and the fill
    differs from the card. Screenshots `phone8-pair-{light,dark}.png` at 390×844 with
    both fields filled and unfocused.
