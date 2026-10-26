# Deploying phone capture

This guide sets up phone capture as `docs/specs/mobile-capture.md` describes: a small
capture server on a computer at home, reached from your phone through Cloudflare
Tunnel and Cloudflare Access, and a phone page on Cloudflare Pages. Your book never
leaves your computer. The server only holds what the phone sends until MoneyKeep
collects it.

Written from Cloudflare's public documentation: Cloudflare Tunnel (public hostnames
pointing at a local service), Cloudflare Access (self-hosted applications, Allow and
Service Auth policies, service tokens, validating the `Cf-Access-Jwt-Assertion` token
and its Application Audience (AUD) tag), and Cloudflare Pages (Pages Functions,
environment variables and secrets, the `_headers` file, custom domains).

```
Phone browser ──> capture.<your domain>      (Pages site + /api/* Function, behind Access)
                     │  Function adds the Access service token
                     ▼
                  capture-api.<your domain>   (Tunnel hostname, behind Access)
                     │  cloudflared, outbound only: no router port is opened
                     ▼
                  moneykeep-server on 127.0.0.1:8787  <── MoneyKeep desktop (loopback/LAN)
```

You need: a domain on Cloudflare, Cloudflare Zero Trust (the free plan is enough for
one person), `cloudflared` already running at home, and a computer that stays on
(it can be the one MoneyKeep runs on).

## 1. Install and initialise the server

1. Build it: `cargo build --release -p moneykeep-server`. The program is
   `target/release/moneykeep-server` (`moneykeep-server.exe` on Windows). Copy it
   somewhere permanent.
2. Pick a data folder only your user can read, for example `~/.moneykeep-capture`
   (Linux, macOS) or `C:\Users\<you>\MoneyKeepCapture` (Windows).
3. Run `moneykeep-server init --data <folder>`.
   - It creates `server.toml`, the inbox database `inbox.sqlite` and the inbox key
     (kept in your computer's credential store, or in `inbox.key` in the folder when
     there is none, as on a headless Linux server).
   - It prints the **desktop token** once. Copy it now; you enter it in MoneyKeep in
     step 7. If you lose it, run `moneykeep-server rotate-desktop-token --data <folder>`.
4. Protect the folder: on Linux and macOS `chmod 700 <folder>` (init already does
   this); on Windows, make sure only your account has access in the folder's
   Properties > Security.

You fill in `server.toml` in step 5, after Access is set up.

## 2. Run the server as a service

The server runs in the foreground; let the system keep it running.

**Linux (systemd).** Create `/etc/systemd/system/moneykeep-capture.service`:

```ini
[Unit]
Description=MoneyKeep phone capture server
After=network-online.target

[Service]
User=<you>
ExecStart=/usr/local/bin/moneykeep-server run --data /home/<you>/.moneykeep-capture
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

Then `sudo systemctl daemon-reload && sudo systemctl enable --now moneykeep-capture`.
Logs: `journalctl -u moneykeep-capture`. They show method, path, status and timing
only, never tokens, merchants or amounts.

**Windows.** Use a service wrapper such as NSSM or WinSW (any tool that runs a
console program as a service). Program: `moneykeep-server.exe`; arguments:
`run --data C:\Users\<you>\MoneyKeepCapture`; run it as your own account so it can
reach the inbox key in Credential Manager. Alternatively, a Task Scheduler task "At
log on" with the same program and arguments.

The server listens on `127.0.0.1:8787`. Leave it there: cloudflared connects to the
loopback address. A different address needs `--allow-lan` and prints a warning.

## 3. Publish the API through your tunnel

In the Cloudflare dashboard, open Zero Trust > Networks > Tunnels, choose your tunnel
and add a **public hostname**:

- Subdomain and domain: e.g. `capture-api.<your domain>`
- Service: `HTTP`, URL `127.0.0.1:8787`

(If your tunnel is configured with a local `config.yml` instead, add an ingress rule
`hostname: capture-api.<your domain>` with `service: http://127.0.0.1:8787` above the
catch-all rule and restart cloudflared.)

Do not open the hostname to the world yet; step 4 protects it.

## 4. Protect both hostnames with Cloudflare Access

In Zero Trust > Access > Applications, add two **self-hosted** applications.

**a. The API** (`capture-api.<your domain>`)

1. Create a **service token** first: Access > Service Auth > Service Tokens > Create.
   Name it "MoneyKeep capture site". Copy the **Client ID** and **Client Secret**
   (the secret is shown once).
2. Add the application for `capture-api.<your domain>` with two policies:
   - Action **Service Auth**, include: the service token from step 1.
   - Action **Allow**, include: your email address (lets you test in a browser).
3. Open the application's overview and copy its **Application Audience (AUD) tag**.

**b. The phone page** (`capture.<your domain>`, created in step 6)

- Add the application for `capture.<your domain>` with one policy: Action **Allow**,
  include your email address. Pick a session length you are comfortable with on
  your phone (for example 1 month).

Your team domain is shown under Zero Trust > Settings > Custom Pages (or in the
login URL), e.g. `yourteam.cloudflareaccess.com`.

## 5. Finish `server.toml`

Edit `<folder>/server.toml`:

```toml
listen = "127.0.0.1:8787"
access_required = true
access_team_domain = "yourteam.cloudflareaccess.com"
access_aud = "<the API application's AUD tag>"
max_receipt_mb = 10
max_receipts_per_expense = 10
inbox_limit_mb = 1000
client_url = "https://capture.<your domain>"
```

Restart the service. The server now refuses any phone request without a valid
Access token for that application (it fetches Access's signing keys from
`https://<team domain>/cdn-cgi/access/certs` and refreshes them when they rotate).
Check the computer's clock is right: tokens more than a minute out of time are
refused, and the log says so.

`moneykeep-server status --data <folder>` shows the settings, paired phones and
how much is waiting.

## 6. Build and deploy the phone page to Pages

1. Install the tools once: `rustup target add wasm32-unknown-unknown`,
   `cargo install trunk --locked`, and Node.js (for `npx wrangler`).
2. Build: `cd apps/moneykeep-capture && trunk build --release`. This makes `dist/`
   (the page, `start.js`, the WebAssembly module and the `_headers` file with the
   security headers).
3. Deploy from `apps/moneykeep-capture/web` (that folder holds `functions/`, the
   `/api/*` Function):
   `cd web && npx wrangler pages deploy ../dist --project-name moneykeep-capture`.
   (The first run asks you to log in and creates the project.)
4. In the Pages project: Settings > Variables and Secrets (production), add as
   **secrets**:
   - `CAPTURE_API_ORIGIN` = `https://capture-api.<your domain>`
   - `CF_ACCESS_CLIENT_ID` = the service token's Client ID
   - `CF_ACCESS_CLIENT_SECRET` = the service token's Client Secret

   Deploy again (step 3) so the Function picks them up.
5. Custom domains > add `capture.<your domain>`. Make sure the Access application
   from step 4b covers this hostname. (Also consider adding the `*.pages.dev`
   address to that application, or disabling it, so the page is not reachable
   without Access.)

The Function forwards `/api/*` only to `CAPTURE_API_ORIGIN`, adds the service token,
drops cookies and refuses bodies over 12 MB. The browser only ever talks to
`capture.<your domain>`, so no cross-site requests are involved.

## 7. Connect MoneyKeep on your computer

1. In MoneyKeep, turn on Features > Expenses, then open Settings > **Phone capture**.
2. **Server address:** the desktop talks to the server directly, not through Access:
   - same computer as the server: `http://127.0.0.1:8787`;
   - another computer at home: `http://<server's LAN address>:8787` with "This
     network is trusted" ticked, and start the server with
     `--allow-lan --listen 0.0.0.0:8787` (or its LAN address). Phone requests still
     need Access tokens; desktop requests need the desktop token.
3. **Desktop token:** paste the token from step 1 and press **Save**. It is stored in
   the book if the book has a password, otherwise in your computer's credential
   store.
4. Press **Test connection**.
5. **Collect automatically** is on by default: MoneyKeep collects when the book opens
   and every 15 minutes while it is open (Settings > Features > Expenses settings
   changes the interval). **Collect now** collects at once.

## 8. Pair your phone

1. In Settings > Phone capture press **Pair a phone…**. An 8-character code shows,
   valid for 10 minutes.
2. On the phone, open `https://capture.<your domain>`, sign in to Access with your
   email, enter the code and a name for the phone, and tap **Pair**.
3. Add the page to the home screen (Share > Add to Home Screen on iPhone; the menu >
   Add to Home screen or Install app on Android).

On iPhone, set Settings > Camera > Formats to **Most Compatible** so photos are saved
as JPEG; HEIC photos are refused with a message.

## Everyday use

- Take a photo or enter an expense on the phone; it is saved on the phone first and
  sent when there is a connection. The Sent list shows "Waiting for your computer"
  until MoneyKeep collects it, then "Collected on <date>".
- Collected items appear in MoneyKeep's Expenses with a "From phone" badge, and Home
  shows "N expenses from your phone to review". Photos sent without any fields land
  in the Expenses Inbox tab.

## A lost phone, and rotating tokens

- **Lost phone:** Settings > Phone capture > Paired phones > **Revoke**. Its next
  request is refused. To be thorough, also end its Access session (Zero Trust > My
  Team > Users > the user > Revoke sessions).
- **Desktop token:** `moneykeep-server rotate-desktop-token --data <folder>`, then
  paste the new token in Settings > Phone capture and Save.
- **Service token:** create a new one in Access, add it to the API application's
  Service Auth policy, update the two Pages secrets and redeploy, then delete the
  old token.

## What to back up

Nothing essential: the inbox is temporary, and everything collected is in your book
(back that up as usual). If the server's data folder is lost, run `init` on a new
folder, enter the new desktop token in MoneyKeep and pair the phone again. Anything
not yet collected would be lost; the phone keeps whatever it had not sent.

## Troubleshooting

- Phone says "Not signed in": the Access session ended; reload the page to sign in.
- Phone says "This phone was disconnected — pair again to send": it was revoked;
  pair it again (its unsent items are kept).
- Upload refused with "Storage full": open MoneyKeep to collect, or raise
  `inbox_limit_mb`.
- Test connection says the token was refused: check the address points at the server
  directly (not the Access-protected hostname) and paste the token again.
