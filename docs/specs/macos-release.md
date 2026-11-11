# Spec: macOS releases on a self-hosted Mac runner

- **Area / module:** release, packaging, CI (all five repositories)
- **Spec writer:** Claude session 01M83vYXyuJCXqRVVqa86eVD
- **Date:** 2026-11-11
- **Status:** draft (owner asked for a plan, 2026-11-11)

## Sources

| # | Type | Reference | Notes |
|---|---|---|---|
| 1 | Vendor doc | GitHub Docs, "About self-hosted runners", "Adding self-hosted runners", "Configuring the self-hosted runner application as a service", "Managing access to self-hosted runners using groups", "Security hardening for GitHub Actions" (self-hosted runners in public repositories) | Registration, labels, runner groups limited to repositories and workflows, `svc.sh`, fork-PR risk |
| 2 | Vendor doc | GitHub Docs, "Approving workflow runs from public forks" | Require approval for outside collaborators |
| 3 | Vendor doc | Apple Developer documentation, "Notarizing macOS software before distribution" and `xcrun notarytool` help (`store-credentials`, `--keychain-profile`) | Notarization without secrets in CI |
| 4 | Vendor doc | Apple `codesign`, `security` (create-keychain, set-keychain-settings, unlock-keychain), `lipo`, `hdiutil` man pages | Signing keychain, universal binaries, .dmg |
| 5 | Project | keep-launcher `packaging/macos/` and its `release.yml` `macos` job | The project's own existing Mac packaging; reused |
| 6 | Project | `docs/specs/release-packaging.md`, `security-review-1.md` (M9 pinned actions, L9 no password on a command line), `upgrade-resilience-1.md` U3 | Release rules this spec extends |

## Purpose

The owner wants macOS builds of MoneyKeep, CalcKeep, GroupKeep, Form1099Keep and the
launcher, made on a Mac the owner controls (a self-hosted GitHub Actions runner) rather
than on GitHub's Mac machines, signed and notarized so they open without warnings, and
published with each release automatically. Pull-request testing stays on GitHub's own
machines so strangers' code never runs on the owner's Mac.

## Owner decisions needed

- **O1. Apple Developer ID.** Signing and notarization need an Apple Developer Program
  membership (paid yearly) in the publisher's name, MoneyKeep Project. Without it the
  plan still works but builds are signed ad hoc: macOS warns on first open, and the
  launcher will not install them (keep-launcher AGENTS.md: an app without a Mac team is
  only opened if present). Default: build ad hoc until the owner enrols, then set
  `catalog::MONEYKEEP_TEAM_ID` in the launcher.
- **O2. Phone capture on the Mac.** Default (recommended): the first Mac release has no
  capture server. Settings → Phone capture on macOS shows only "Phone capture from a
  Mac is coming in a later version. Your phone can keep sending to MoneyKeep on
  Windows." A later batch (M4) adds it.
- **O3. Approval before a release uses the Mac.** Default: no extra approval (the
  runner group already limits it to tagged releases). Optional: a required reviewer on
  the `release` environment, so each Mac job waits for the owner's click.

## Part R — the runner (owner setup, done once; not code)

A runbook, `docs/deploy/mac-runner.md`, written by the implementer, with these steps:

1. **Machine.** An Apple Silicon Mac, macOS 14 or later, at least 60 GB free, on mains
   power and wired network if possible.
2. **A separate macOS user, `mkbuild`** (standard, not administrator). The runner, its
   tools and the signing keychain live only in this user. The owner's own account is
   not used.
3. **Power.** System Settings: prevent sleep when the display is off; start up
   automatically after a power failure; log `mkbuild` in automatically (the runner is
   a per-user launchd agent and needs the session). FileVault users: note that
   automatic login is unavailable with FileVault on; then the Mac must be logged in by
   hand after a restart, and the runbook says so.
4. **Tools,** installed as `mkbuild`: Xcode Command Line Tools (`xcode-select
   --install`); rustup with the stable toolchain and targets `aarch64-apple-darwin`
   and `x86_64-apple-darwin`; `trunk` and the `wasm32-unknown-unknown` target only if
   a release job needs them. Nothing installed with Homebrew is required.
5. **Register the runner at the organisation** `moneykeepproject` (Settings → Actions
   → Runners → New self-hosted runner → macOS, ARM64), name `mk-mac-1`, extra label
   `mk-mac`. Install as a service: `./svc.sh install` then `./svc.sh start`.
6. **Runner group `mac-release`** containing only `mk-mac-1`:
   - Repository access: selected repositories — the five.
   - Workflow access: selected workflows — each repository's
     `.github/workflows/release.yml` at `refs/tags/*` (and `refs/heads/main` for a
     manual run).
   - "Allow public repositories" on (needed once they are public).
   The `Default` group must not contain the Mac.
7. **Forks.** Organisation → Actions → General: "Require approval for all outside
   collaborators" for fork pull-request workflows; "Read repository contents" as the
   default `GITHUB_TOKEN` permission.
8. **Signing keychain** (after O1). As `mkbuild`:
   - Create `mk-signing.keychain-db` with its own password, add it to the search list,
     and set it never to lock (`security set-keychain-settings` with no timeout and no
     lock on sleep).
   - Import the Developer ID Application certificate and key (`.p12`) into it once, and
     allow `codesign` to use the key without prompting (`security
     set-key-partition-list` for `apple-tool:,apple:,codesign:`).
   - Store notarization credentials:
     `xcrun notarytool store-credentials mk-notary --keychain mk-signing.keychain-db`
     (Apple ID, team ID, app-specific password, entered at the prompt).
   - The `.p12` file is then deleted from the Mac. No Apple secret is stored in GitHub.
   - Until O1 is decided, skip this step (builds are signed ad hoc).
9. **Check.** Run the "Mac runner check" workflow (Part W, W6) by hand; it must pass.
10. **Upkeep.** The runner application updates itself. Monthly: macOS updates; `rustup
    update`; check free space (the shared build folder can be deleted at any time).

## Part W — workflows (all five repositories)

- **W1. Which machine.** Each repository's `release.yml` has a `macos` job with
  `runs-on: [self-hosted, macOS, ARM64, mk-mac]`. No other workflow in any repository
  names `self-hosted`.
- **W2. Triggers.** `release.yml` runs only on a pushed version tag (`v*`) and on
  `workflow_dispatch`. It has no `pull_request`, `pull_request_target`,
  `issue_comment` or `workflow_run` trigger. `workflow_dispatch` gains an input
  `macos` with choices `runner` (default), `github` (use GitHub's `macos-15`, signing
  from secrets as the launcher does today, for when the Mac is away) and `skip`
  (publish the release without a Mac asset, noted in the release text). A tag push
  always uses `runner`.
- **W3. Clean checkout, kept build cache.** The job checks out with
  `persist-credentials: false` and `clean: true`, then removes anything untracked
  (`git clean -ffdx`). Builds use `CARGO_TARGET_DIR=$HOME/mk-build/<repo>` (outside
  the workspace) and `CARGO_INCREMENTAL=0`, so later releases rebuild only what
  changed. The job deletes that folder first when `rustc --version` differs from the
  one recorded in it.
- **W4. Signing on the runner.** `packaging/macos/package.sh` signs with the
  Developer ID identity found in `mk-signing.keychain-db` and notarizes with
  `notarytool submit --keychain-profile mk-notary --wait`, then staples. If the
  keychain or profile is missing it signs ad hoc and prints a warning (O1). When
  `macos: github` is chosen it uses the existing secret-based import instead. No
  password or Apple ID appears on any command line or in the log (L9).
- **W5. Waiting.** `timeout-minutes: 120` on the job. A queued job waits for the Mac
  (GitHub cancels it after 24 hours); the publish job waits for it. The runbook says
  to re-run with `macos: github` or `skip` if the Mac is away.
- **W6. "Mac runner check" workflow** (`mac-runner-check.yml`, `workflow_dispatch`
  only, in MoneyKeep): on the runner, prints macOS, Xcode tools, rustup targets and
  free space; checks the signing identity and the `mk-notary` profile are present
  (or reports "ad hoc only"); signs and verifies a tiny test binary. It is in the
  runner group's allowed workflows.
- **W7. Pull-request testing** is unchanged: `ci.yml` keeps `macos-latest` (GitHub's
  machines) for build and tests.
- **W8. Actions.** Only GitHub's own actions, pinned by full commit SHA (M9).
- **W9. Check in code.** Each repository's xtask workflow check (MoneyKeep's `cargo
  xtask workflows`, and an equivalent test in the others) fails if any workflow other
  than `release.yml` and `mac-runner-check.yml` names `self-hosted`, or if a workflow
  naming `self-hosted` has a trigger other than `push` of tags and `workflow_dispatch`.

## Part P — Mac packaging (MoneyKeep, CalcKeep, GroupKeep, Form1099Keep)

Each app gets `packaging/macos/` modelled on the launcher's (Source 5): `Info.plist.in`,
`entitlements.plist`, `package.sh`, `verify.sh`, `dmg/`.

- **P1. Universal binary.** Build `aarch64-apple-darwin` and `x86_64-apple-darwin`
  release binaries and join them with `lipo`. Minimum macOS 11.0, like the launcher.
- **P2. Bundle.** `<App>.app` with bundle identifier `com.moneykeep.<repo>`
  (`com.moneykeep.moneykeep`, `com.moneykeep.calckeep`, `com.moneykeep.groupkeep`,
  `com.moneykeep.form1099keep`), the app icon as `.icns` made from the existing icon
  at build time, the version from the workspace, `THIRD-PARTY-LICENSES.txt` and
  `NOTICE` in `Contents/Resources`. Hardened runtime on; entitlements only what the
  app needs (none beyond the defaults, unless the implementer finds one is required and
  lists it).
- **P3. Disk image.** `<repo>-<ver>-macos-universal.dmg` with the app and an
  Applications shortcut, signed and notarized like the app. `SHA256SUMS.txt` includes
  it.
- **P4. Data locations** follow each app's existing macOS paths (for MoneyKeep the
  `dirs` locations already used: `~/Library/Application Support/MoneyKeep`, backups in
  `~/MoneyKeep Backups`). No change.
- **P5. MoneyKeep extras.** The bundle contains only the desktop app for the first
  release (O2). `moneykeep-server` and the helper are not included; Settings → Phone
  capture shows the O2 sentence on macOS, and nothing else in that section. The MCP
  server binary is included in `Contents/MacOS` if the Windows installer ships it.
- **P6. Launcher catalog.** Each app's macOS asset name is added to the launcher's
  catalog, with `mac_team = catalog::MONEYKEEP_TEAM_ID` (None until O1).
- **P7. `cargo xtask` entry.** `cargo xtask installer` on macOS runs
  `packaging/macos/package.sh`; on other systems it is unchanged.

## Later — M4, phone capture on the Mac (not in this plan's batches)

Capture server as the existing launchd agent path in `services.rs`, its data under
`~/Library/Application Support/MoneyKeep/capture-server`, the macOS application
firewall prompt explained in help, Wi-Fi certificate install on the phone unchanged. A
separate spec when the owner asks.

## Batches

- **R (owner):** Part R steps 1–7 now; step 8 after O1.
- **MR1:** keep-launcher — W1–W9 for its existing `macos` job; runbook
  `docs/deploy/mac-runner.md` lives in MoneyKeep and the launcher links to it.
- **MR2:** MoneyKeep — Part P (P1–P7), W1–W9, `mac-runner-check.yml`, the runbook.
- **MR3:** CalcKeep, GroupKeep, Form1099Keep — Part P and W1–W9 each.

## Tests

- **MAC-1.** Workflow check (W9) passes, and fails on a test fixture that adds
  `runs-on: self-hosted` to a `pull_request` workflow.
- **MAC-2.** `release.yml` parses; its `macos` job's `runs-on` is the W1 list when
  `macos` is `runner`, `macos-15` when `github`, and the job is skipped when `skip`.
- **MAC-3.** `package.sh --dry-run` on Linux prints the planned steps (build two
  targets, lipo, bundle layout, sign identity or "ad hoc", notarize profile, dmg name)
  without running Apple tools, and the bundle identifier and asset name match P2/P3.
- **MAC-4.** On the runner (manual, recorded in the release checklist): `codesign
  --verify --deep --strict`, `spctl --assess --type execute` (with O1), `xcrun stapler
  validate`, and the app opens on a second Mac with no warning.
- **MAC-5.** MoneyKeep on macOS: Settings → Phone capture shows only the O2 sentence
  (screenshot test with the platform forced to macOS, light and dark:
  `phone-capture-macos`).

## Ledger effect

Non-posting.

## Settings

None.

## Clean-room check

Sources are GitHub and Apple vendor documentation and the project's own code. No
target product was observed for this spec.
