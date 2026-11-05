# Deploying phone capture

This guide sets up phone capture as `docs/specs/mobile-capture.md` (revision 2)
describes: a small capture server on the computer MoneyKeep runs on, reached from
your phone at one address (for example `https://capture.<your domain>`) through
Cloudflare Tunnel, behind Cloudflare Access. The server serves the phone app and its
API on that address. Your book never leaves your computer; the server only holds
what the phone sends until MoneyKeep collects it.

Written from Cloudflare's public documentation: creating a remotely-managed tunnel
with the API
(<https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/get-started/create-remote-tunnel-api/>),
`cloudflared` downloads
(<https://developers.cloudflare.com/cloudflare-one/networks/connectors/cloudflare-tunnel/downloads/>),
Access service tokens
(<https://developers.cloudflare.com/cloudflare-one/access-controls/service-credentials/service-tokens/>),
Access application tokens and their validation
(<https://developers.cloudflare.com/cloudflare-one/access-controls/applications/http-apps/authorization-cookie/application-token/>,
<https://developers.cloudflare.com/cloudflare-one/access-controls/applications/http-apps/authorization-cookie/validating-json/>)
and the Cloudflare API reference.

```
Phone browser ──HTTPS──> capture.<your domain>   (Cloudflare Access: your email)
                               │  Cloudflare Tunnel; cloudflared connects outward,
                               ▼  no router port is opened
               moneykeep-server on 127.0.0.1:8787  (phone app at /, API at /api/v1)
                               ▲
          MoneyKeep desktop ──┘  directly on this computer (desktop token); and through
                                  the public address with an Access service token for
                                  the status light
```

You need: a domain on Cloudflare, Cloudflare Zero Trust turned on once (choose a team
name; the free plan is enough for one person), and the computer MoneyKeep runs on
staying on while you want the phone to send.

## 0. Build the server with the phone app (once)

From the MoneyKeep source folder run:

```sh
cargo xtask dist-capture
```

It installs the `wasm32-unknown-unknown` target and Trunk when they are missing,
builds the phone app, builds the server with the app inside (in its own
`target/capture-build` folder) and puts `moneykeep-server`
(`moneykeep-server.exe` on Windows) next to the MoneyKeep program in
`target/release`, where the setup looks for it. A server built without the phone
app answers every page with "The phone app wasn't built into this server — run
cargo xtask dist-capture".

The service never runs the program in the build folder: setup copies it into its
own **install folder** (Windows: `%ProgramFiles%\MoneyKeep\capture`; Linux:
`~/.local/share/moneykeep/capture`; macOS: `~/Library/Application
Support/MoneyKeep/capture`), so rebuilding never touches the running server.

**Updating after a rebuild.** Run `cargo xtask dist-capture` again; it ends with
"Built — open MoneyKeep and press Update server". The status light turns yellow
("The capture server is older than this app") and Settings > Phone capture shows
**Update server**: Windows asks for permission once, then MoneyKeep stops the
service, copies the new program into the install folder (keeping the old one until
the new one answers), starts it and checks it; if the new one does not start, the
old one is put back. You never need to type service commands. Installs made before
the install folder existed (their service runs the program in `target\release`) are
moved by the first Update server; until then `dist-capture` sets the locked old file
aside instead of failing.

If the command says the wasm32 target or Trunk could not be installed, install them
yourself (`rustup target add wasm32-unknown-unknown`, `cargo install trunk --locked`)
on a computer with internet access and run it again.

## 1. Guided setup (recommended)

In MoneyKeep turn on Features > Expenses, then open Settings > **Phone capture** and
press **Set up phone capture…**. The dialog walks through eight steps; each has one
button that does the work and shows a check mark or a plain error with **Try again**.
You can close the dialog and continue later where you stopped. **Details** at the
bottom lists every Cloudflare call (method, path, result), never a token.

1. **Before you start.** Create an API token at Cloudflare (**Open Cloudflare token
   page**, then "Create Token" > "Create Custom Token") with these permissions
   (**Copy list** copies them):
   - Account · Cloudflare Tunnel · Edit
   - Account · Access: Apps and Policies · Edit
   - Account · Access: Service Tokens · Edit
   - Account · Access: Organizations, Identity Providers, and Groups · Read
   - Zone · DNS · Edit (for the zone you will use)
   - Zone · Zone · Read
2. **Connect to Cloudflare.** Paste the token and press **Check token**. MoneyKeep
   lists the accounts and domains the token can see (pick one when there are
   several) and names any missing permission. MoneyKeep checks read access here;
   a missing *Edit* right shows up as a Cloudflare error during Install.
3. **Address and sign-in.** The subdomain (default `capture`) and the email
   addresses allowed to sign in on the phone. The address must not already exist in
   your DNS (unless MoneyKeep made it).
4. **Where does your tunnel run?**
   - **Create a new tunnel on this computer** (the default when no `cloudflared`
     service runs here);
   - **Add to my existing tunnel <name>**, then **This computer** or **Another device
     on my network** (a router or server running `cloudflared`). For another
     device, the capture server listens on this computer's LAN address (shown and
     editable), and the tunnel sends requests to `http://<that address>:8787`. Only
     tunnels managed in the Cloudflare dashboard can be changed by MoneyKeep; for a
     tunnel run from a `config.yml`, add the rule yourself (see the manual setup).
5. **Install.** The plan lists what will be created. **Install** asks Windows once
   for permission (UAC) and then:
   - installs `moneykeep-server` as a service that starts with the computer, with
     its data folder in your application data (owner-only; the inbox key in
     `inbox.key` there) and keeps the desktop token in MoneyKeep's secrets (in the
     book if it has a password, otherwise in your computer's credential store);
   - for a new tunnel: creates it, and installs `cloudflared` as a service with the
     tunnel's token. An installed `cloudflared` is used; otherwise on Windows the
     official installer is downloaded from Cloudflare's GitHub releases and refused
     unless its signature is valid and issued to Cloudflare, Inc. An existing
     `cloudflared` service for another tunnel is never replaced;
   - routes the address to the server in the tunnel (an existing tunnel keeps its
     rules; the new one goes before the catch-all) and creates the proxied DNS
     record;
   - creates the Access application for the address with an Allow policy for your
     emails and a 30-day session (so the phone rarely signs in again), and writes
     its AUD tag and your team domain into `server.toml`;
   - creates an Access service token "MoneyKeep desktop status" with a Service Auth
     policy on the same application. The server accepts this identity only for
     `/api/v1/health` and the desktop API (which still needs the desktop token).
6. **Check.** Runs the status checks and shows the light (see "Status light").
7. **Pair your phone.** Scan the QR code with the phone's camera. It opens
   `https://<address>/#pair=<code>`; the phone signs in with Cloudflare's email code
   once and pairs by itself (the code is also shown, valid for 10 minutes). The part
   after `#` never leaves the phone.
8. **Finish.** **Delete Cloudflare token — each change requires a new token** is
   ticked: MoneyKeep erases its copy of the API token. Revoke it at Cloudflare too
   (the link opens the token page): a token can only delete itself with extra
   permissions, which are not asked for. Untick to keep the token for later
   changes.

On Linux and macOS the same steps install the server as a systemd user service or a
launchd agent; `cloudflared` must already be installed (Cloudflare's package
repository, or `brew install cloudflared`) and its service is installed with
administrator rights (`pkexec` / an administrator prompt).

**Later changes.** Settings > Phone capture offers **Change address or emails…**,
**Repair Cloudflare settings** (sets the Access application's 30-day session and its
policies again — use it once for setups made before this was the default),
**Pair a phone with a QR code…** and **Remove phone capture…**. Changes ask for an API
token when none is stored. A different address: remove phone capture, then set it up
again. **Remove phone capture** lists what will go, then uninstalls the services and
deletes, through the API, exactly what setup created (DNS record, the tunnel or only
its rule in an existing tunnel, Access application, policies, service token).

## 2. Status light

A round light left of the Calculator button (and a large one in Settings > Phone
capture) checks every minute while MoneyKeep is open, and on **Check now**:

- **Green** (filled) "Phone capture is working": the server answers on this computer
  and through the internet address, and collecting works.
- **Yellow** ("!"): partly wrong, named in the tooltip: "The internet address isn't
  reaching your computer (tunnel down?)", "Collecting from the server failed: …",
  "Server version differs from the app".
- **Red** ("×") "Phone capture isn't working: the server isn't running", with **Start
  server** when the service exists but is stopped.
- **Grey** (hollow) "Phone capture is off".

The tooltip also shows the last phone activity, items waiting and the last check.

## 3. Manual setup (fallback)

Use this when you prefer not to give MoneyKeep an API token, or for a tunnel run from
a `config.yml`.

1. **Initialise the server.** `moneykeep-server init --data <folder> --key-file`
   creates `server.toml`, the inbox and `inbox.key`, and prints the desktop token
   once (`rotate-desktop-token` makes a new one). Keep the folder private (`chmod
   700` on Linux/macOS; on Windows only your account, SYSTEM and Administrators).
2. **Run it as a service.**
   - Linux (systemd user unit `~/.config/systemd/user/moneykeep-capture.service`):

     ```ini
     [Unit]
     Description=MoneyKeep phone capture server
     After=network-online.target

     [Service]
     ExecStart=/path/to/moneykeep-server run --data /home/<you>/.moneykeep-capture --key-file
     Restart=on-failure

     [Install]
     WantedBy=default.target
     ```

     then `systemctl --user enable --now moneykeep-capture` (and `loginctl
     enable-linger` to start it at boot). Logs: `journalctl --user -u
     moneykeep-capture`.
   - Windows, from an administrator Command Prompt:
     `sc.exe create MoneyKeepCapture start= auto binPath= "\"C:\path\moneykeep-server.exe\" service-run --data \"C:\path\to\data\" --key-file"`
     then `sc.exe start MoneyKeepCapture`. The service logs to `server.log` in the
     data folder.
   - macOS: a LaunchAgent running `moneykeep-server run --data <folder> --key-file`
     with `RunAtLoad` and `KeepAlive`.

   Logs show method, path template, status and timing only — never tokens, merchants
   or amounts. The server listens on `127.0.0.1:8787`; any other address needs
   `--allow-lan`.
3. **Tunnel.** In Zero Trust > Networks > Tunnels, add a public hostname
   `capture.<your domain>` with service `HTTP`, URL `127.0.0.1:8787` (or
   `<this computer's LAN address>:8787` when `cloudflared` runs on another device,
   with `listen` set to that address and `--allow-lan`). For a `config.yml` tunnel,
   add an ingress rule `hostname: capture.<your domain>`,
   `service: http://127.0.0.1:8787` above the catch-all rule and restart
   `cloudflared`.
4. **Access.** Zero Trust > Access > Applications: one **self-hosted** application for
   `capture.<your domain>` with an **Allow** policy for your email and a session
   duration of **1 month** (720 hours), so the phone rarely needs to sign in again. Optionally
   create a service token, add a **Service Auth** policy for it, and enter its Client
   ID as `access_service_client_id` (used by the status light's internet check; the
   manual setup's light checks only this computer). Copy the application's
   **Application Audience (AUD) tag**.
5. **`server.toml`.**

   ```toml
   listen = "127.0.0.1:8787"
   access_required = true
   access_team_domain = "yourteam.cloudflareaccess.com"
   access_aud = "<the application's AUD tag>"
   access_service_client_id = ""
   max_receipt_mb = 10
   max_receipts_per_expense = 10
   inbox_limit_mb = 1000
   client_url = "https://capture.<your domain>"
   ```

   (`moneykeep-server configure --data <folder> --team-domain … --aud …
   --client-url …` writes these.) Restart the service. Phone requests now need a
   valid Access token for that application; check the computer's clock is right
   (tokens more than a minute out of time are refused, and the log says so).
6. **MoneyKeep.** Settings > Phone capture > Connection: server address
   `http://127.0.0.1:8787` (or `http://<LAN address>:8787` with "This network is
   trusted"), the desktop token, **Save**, **Test connection**.
7. **Pair.** **Pair a phone…** shows an 8-character code for 10 minutes; open
   `https://capture.<your domain>` on the phone, sign in, enter the code and a name,
   and tap **Pair**.

## Install the app on the phone

The phone app is an installable web app: it opens like an app, works offline (its
outbox keeps what you enter until there is a connection) and keeps its pairing.

- **Android (Chrome):** the app shows **Install app** on its home screen (or use
  the browser menu > Install app). Open it from the new icon.
- **iPhone/iPad (Safari):** tap Share > **Add to Home Screen**, then open the app
  from the icon and pair *inside it*: the installed app has its own storage, separate
  from Safari's.
- The app asks the browser to keep its storage; the menu's **About this phone**
  shows "Storage: kept" or "Storage: may be cleared by the browser".
- The pairing ends only when you choose **Sign out** or when the phone is revoked in
  MoneyKeep. When Cloudflare's sign-in has expired, the app shows **Sign in to
  Cloudflare again** with a **Sign in** button: it opens the app's start page, which
  Cloudflare sends to its sign-in and then back to the app; the pairing stays.
- The app's own files are fetched from the network first and kept for offline use,
  so a new version reaches the phone the next time it opens online; offline it opens
  from the kept copy.

On iPhone, set Settings > Camera > Formats to **Most Compatible** so photos are saved
as JPEG.

## Everyday use

- Take a photo or enter an expense on the phone; it is saved on the phone first and
  sent when there is a connection. The Sent list shows "Waiting for your computer"
  until MoneyKeep collects it, then "Collected on <date>".
- MoneyKeep collects when the book opens and every 15 minutes while it is open
  (**Collect automatically**; **Collect now** at once). Collected items appear in
  Expenses with a "From phone" badge, and Home shows "N expenses from your phone to
  review". Photos sent without fields land in the Expenses Inbox tab.

## A lost phone, and rotating tokens

- **Lost phone:** Settings > Phone capture > Paired phones > **Revoke**. Its next
  request is refused. Also end its Access session (Zero Trust > My Team > Users >
  the user > Revoke sessions).
- **Desktop token:** run the setup's Install again, or
  `moneykeep-server rotate-desktop-token --data <folder> --key-file` and paste the
  new token in Settings > Phone capture.
- **Service token:** remove phone capture and set it up again, or create a new token
  in Access, add it to the Service Auth policy and delete the old one.

## What to back up

Nothing essential: the inbox is temporary, and everything collected is in your book
(back that up as usual). If the server's data folder is lost, run the setup's Install
again (or `init` by hand) and pair the phone again. Anything not yet collected would
be lost; the phone keeps whatever it had not sent.

## Troubleshooting

- Phone says "Sign in to Cloudflare again": the Access session ended; tap **Sign
  in** (or open the app's address again) to sign in.
- Phone says "The capture server did not accept this Cloudflare sign-in": the
  server's Access settings (usually `access_aud` in `server.toml`) do not match the
  Access application. In MoneyKeep, Settings → Phone capture shows the reason;
  press **Check**, which fixes `server.toml` and restarts the server
  (`moneykeep-server set-aud --data DIR --aud TAG` does the same by hand; restart
  the service after it).
- Phone says "This phone was disconnected — pair again to send": it was revoked;
  pair it again (its unsent items are kept).
- Upload refused with "Storage full": open MoneyKeep to collect, or raise
  `inbox_limit_mb`.
- Yellow light "The internet address isn't reaching your computer": check that the
  `cloudflared` service runs (Windows Services, `systemctl status cloudflared`) and
  the tunnel shows Healthy in the Cloudflare dashboard.
- Red light: press **Start server**, or start the "MoneyKeep phone capture server"
  service yourself; on Windows its log is `server.log` in the data folder.
- Install says Windows did not give permission: press **Try again** and accept the
  prompt.
