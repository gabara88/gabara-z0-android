# Installation Guide

> **v3.2.0 note (published 2027-01-02, production-signed):** target app **3.2.0 (versionCode 36)** with embedded core **Z0 v3.0.2** (`g634501b`, checkpoint 56,400). It installs in place over v3.1.1, v3.1.0 or v3.0.3 with the same production key and keeps the wallet, voter key, vote journals, staking state, settings and Storage Saver configuration (the production-signed v3.1.1 → v3.2.0 in-place upgrade was verified on the isolated emulator with synthetic data; v3.0.3/v3.1.0 direct upgrades were verified on the byte-compatible test-signed candidate); v3.0.1 restart data is reused without a first replay. Back up first (Settings → Backup & recovery → Export app backup). v3.2.0 is the published release since 2027-01-02. The v3.2.0 additional-scope opt-ins (**Automatic Staking** in approval mode, **Live balances while locked**, **Wallet notifications**) are all **off by default**, request **no new Android permission**, and need fresh authentication to enable; the Android live-balance scanner (Phase 1) and wallet-notification delivery (Phase 2: the foreground service's `z0-alerts` poller posts and acknowledges alerts, with ten per-category switches) are wired and were verified on the isolated emulator with synthetic wallets and a synthetic devnet; physical-device verification is pending (see below). A v3.1.1-hotfixed installation (versionCode 35) upgrades normally (36 > 35).
>
> **v3.2.0 additional scope after installing (production-signed v3.2.0 release, 2027-01-02).** Nothing changes automatically on upgrade: Automatic Staking stays off until enabled in **Settings → Staking automation** (fresh authentication required; it only queues a **100 Z0 bond** proposal at **110 Z0** confirmed spendable and never signs while spending is locked — every bond needs your fresh approval), live balances stay off in **Settings → Wallet security** (enabling in the app confirms your passphrase, exports the full view key into an isolated watch-only wallet, seals the watch-wallet passphrase in the device Keystore and starts the isolated watch-only scanner; until its first full scan finishes the dashboard shows Unavailable/red "read-only scanner is not running"; the bond-derived figures need the verified bond cache, refreshed once right after enrolment while unlocked), and Wallet notifications stay off in **Settings → Alerts** (enabling needs fresh authentication and the Android 13+ notification permission; the foreground service's `z0-alerts` poller then delivers private notifications — generic text on the lock screen — and acknowledges them to the dashboard, with ten per-category switches; ledger categories need the live-balance scanner to be Live; validated on a local isolated Android 16 emulator with a synthetic devnet, physical device not accessed). The new per-installation files (`run/autostake.json`, `run/watch.json`, `run/watch.snapshot.json`, `run/watch.sealed`, `run/alerts.json`, `run/wallet.identity`) are never exported in an app backup and the opt-ins start off/fail closed after a restore, recovery or identity change.

> **v3.1.0 note (versionCode 34, published 2027-01-01):** app **3.1.0** is the v3.1.0 remediation release, production-signed with the official production key (the same key as v3.0.3) and published as the latest GitHub release on 2027-01-01 (previous release since 2027-01-02). It installs in place from **Settings → Updates** or with `adb install -r`; the embedded Z0 core is unchanged at **Z0 v3.0.1** (commit `db20455`) with the ten client-side patches plus the `miner-parent-watch` patch on z0-Miner v1.0.0 — no consensus change. See [Upgrade from v3.0.3 to v3.1.0](#upgrade-from-v303-to-v310) below, [RELEASE_NOTES-v3.1.0.md](RELEASE_NOTES-v3.1.0.md) and [MIGRATION_V3.md](MIGRATION_V3.md).
>
> **v3.0.3 note:** the current release is app 3.0.3 (versionCode 33; Z0 core v3.0.1 — no consensus change, faster sync). Install over 3.0.2 in place from **Settings → Updates** (Android's confirmation dialog), or over 2.2.0/3.0.x with the APK (same production signing key). Back up first. The first start after a core update migrates the bundled files and reopens the stored chain from the last usable checkpoint (or the whole store when none is usable; proofs already verified are not re-checked), shown as **First replay after the core update N%** once after a core update and **Replaying saved blocks N%** after an unclean stop; a restart checkpoint is bound to the build that wrote it. Existing wallets, voter key/journal, chain data and storage settings are preserved. See [RELEASE_NOTES-v3.0.3.md](RELEASE_NOTES-v3.0.3.md) and [MIGRATION_V3.md](MIGRATION_V3.md).

This guide installs **Gabara Z0 Node** on an ARM64 Android tablet or phone (Android 9+, tested
on a Samsung Galaxy Tab A11+ running Android 16). For the architecture and security model see
[ARCHITECTURE.md](ARCHITECTURE.md) and [SECURITY.md](SECURITY.md).

## Requirements

- An **ARM64 (arm64-v8a)** device running Android 9+ (API 28+). 32-bit-only devices and x86
  emulators are not supported — the node, voter, wallet, prover and miner binaries are AArch64.
- At least **4 GB RAM** (6 GB or more recommended; the node and verifier cache peaked around
  2–3 GB in testing) and **60 GB or more of free internal storage** recommended for an unpruned
  mainnet node — requirements grow as the blockchain grows. The chain database lives in the
  app's private storage and grows about 6–6.5 GB/day without pruning (the block file alone used
  about 46 GB in one test; see [PRUNING.md](PRUNING.md)).
- External storage (microSD card or USB drive) is not supported for the chain database.
- A stable network connection. The node listens on the P2P port and talks to the Z0 mainnet.
- For 24/7 operation: keep the device on power, allow notifications and exempt the app from
  battery optimisation (the app and the first-run wizard link to the system dialogs).

## Install

### From an APK

The official release is the signed APK on the
[GitHub releases page](https://github.com/gabara88/gabara-z0-android/releases)
(`GabaraZ0Node-v<version>-release.apk` — the latest published release v3.2.0 is
`GabaraZ0Node-v3.2.0-release.apk`, versionCode 36, 49,414,667 bytes; the previous releases are
v3.1.0 `GabaraZ0Node-v3.1.0-release.apk`, versionCode 34, and v3.0.3
`GabaraZ0Node-v3.0.3-release.apk`, versionCode 33)
or an in-app update (Settings → Updates). A
build from source produces the debuggable `dist/apk/z0node.apk`; install it on the device with:

```bash
adb install -r dist/apk/z0node.apk
```

or copy the APK to the device and open it (allow "install unknown apps" for the file manager when
asked). The package name is `com.gabara.z0node`; the launcher label is **Gabara Z0**.

**From a GitHub release:** download the release APK (`GabaraZ0Node-v<version>-release.apk`) and
its SHA-256 sidecar (`GabaraZ0Node-v<version>-release.apk.sha256`) from the releases page
(`https://github.com/gabara88/gabara-z0-android/releases`). Verify the checksum
(`sha256sum -c GabaraZ0Node-v<version>-release.apk.sha256` on Linux; on Windows PowerShell
`Get-FileHash -Algorithm SHA256 .\GabaraZ0Node-v<version>-release.apk` and compare), then install
with `adb install -r GabaraZ0Node-v<version>-release.apk`. Every official release is signed with
the same project release key (preserved across releases); the earlier RC builds were signed
with a test key that differs, so to migrate from a test-signed build, export an app backup,
uninstall the test build, install the release APK and restore the backup. The in-app updater
only installs APKs signed with the same key as the installed app and refuses downgrades.

- Upgrades keep app data when the APK is signed with the same key and has a higher
  `versionCode`. A build signed with a different key cannot install over an existing one
  (`INSTALL_FAILED_UPDATE_INCOMPATIBLE`); use the app's encrypted backup
  (Settings → Backup & recovery → Export app backup → uninstall → install → Restore app backup)
  to move to a build signed with a different key.
- The app requests: `INTERNET`, `ACCESS_NETWORK_STATE`, `WAKE_LOCK`, `FOREGROUND_SERVICE`,
  `RECEIVE_BOOT_COMPLETED`, `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`, `POST_NOTIFICATIONS`,
  `REQUEST_INSTALL_PACKAGES` (in-app updates) and `CAMERA` (optional QR scanning; no image is
  stored or sent).

### Build it yourself

See [BUILD_GUIDE.md](BUILD_GUIDE.md). In short, from the repository root on a Linux/WSL host
(or Git Bash on Windows) with Rust, the Android NDK r28c and JDK 17:

```bash
bash scripts/build_android.sh     # cross-compiles the nine ARM64 binaries into dist/android-arm64/
bash scripts/build_apk.sh         # links resources, compiles Java/dex, signs -> dist/apk/z0node.apk
```

## First run

1. **Setup wizard (5 steps).** On a fresh installation the app shows a short wizard: welcome &
   device compatibility → permissions & background settings (notifications, battery exemption,
   screen lock, what the app handles automatically, a manufacturer background guide) → wallet
   (create / import / skip to voting-only) → dashboard security (access token, device-lock
   protection) → services (node & voter on, staking set up later, miner off by default). It can
   be skipped and reopened from Settings → Advanced → Run setup wizard. Progress is remembered.
2. **Launcher = dashboard.** Opening the app shows the in-app dashboard (loopback WebView, signed
   in automatically; the token is not typed). The **Node screen** sidebar entry (below
   **System**; on phones **System → Services → Open node screen**) opens the native startup
   screen with node, synchronisation, storage, battery and background cards.
3. **Node sync.** `z0d` starts with the foreground service and syncs from the bundled official
   mainnet network bundle. On first start this can take a long time; the native screen and the
   dashboard show height, peers and tip age. Do not kill the app during the first sync.
4. **Voting.** The app generates a voting-only voter key on the device and runs `z0-voter` with
   it. Voting becomes meaningful when the network's finality parameters are active; the
   dashboard reports the network state honestly and never asks you to paste a spending key.
5. **Wallet (optional).** Wallet modes are off by default (voting-only). Settings → Wallet
   security → Wallet Mode can switch to a full local wallet (official `z0-wallet` encryption;
   create or import with the
   24-word recovery phrase — the phrase and passphrase are never written to disk in plaintext,
   never logged and never returned by the API) or to external watch-only signing.
6. **Storage Saver (automatic on fresh installs since v2.2.0; one-day profile since v3.0.0).**
   After setup Storage Saver is ON and shows **Waiting for initial sync**. Once the node has been
   genuinely caught up for a sustained period, the app arms the **one-day** profile — it saves
   `{"prune_depth":2880,"prune_without_finality":true,"statements_cache_mb":256}` to
   `data/z0d.json` (2,880 blocks ≈ one day of full proofs; the upstream z0 3.0.0 default depth)
   and performs one controlled graceful restart when no wallet operation or voting duty is
   active. Only about one day of full proofs is kept and a reorganisation deeper than 2,880
   blocks is not followed; older proofs may then be permanently removed — read
   [PRUNING.md](PRUNING.md) first. The **seven-day** profile (20,160 blocks + 256 MiB cache) is
   an opt-in: turn the Storage Saver switch ON or use the retention-profiles card
   (**Seven days · 20,160 blocks** / **One day · 2,880 blocks** / **Stock · 40,320 blocks**) in
   Settings → Storage or Node & Storage → Storage. Turning Storage Saver OFF writes the stock
   retention profile (40,320 blocks, `prune_without_finality:false`, unbounded cache) — it does
   not remove the keys, and it cannot restore proofs already removed. Existing installations and
   custom `z0d.json` storage settings are not changed automatically.

## Keeping it running (24/7)

- The app runs a foreground service with a persistent notification showing node height, voter,
  thermal and storage state. Allow notifications and exempt the app from battery optimisation.
- On Android 12+ the system may still freeze background work on some manufacturers' skins; the
  wizard's manufacturer guide lists the vendor-specific settings (e.g. disabling "sleeping apps"
  restrictions). See [MANUFACTURER_GUIDES.md](MANUFACTURER_GUIDES.md).
- The service restarts the node and dashboard if they die (watchdog), restarts on boot unless
  **Stop all services** was used, and watches storage: at 30/20/10/5 GiB free it warns, and it
  stops the node gracefully below 5 GiB (resumes above 8 GiB). Never fill the storage.
- The dashboard is reachable on the device at `http://127.0.0.1:8080/`; from a PC over USB:
  `adb forward tcp:18080 tcp:8080` then open `http://127.0.0.1:18080/` and sign in with the
  dashboard token shown in Settings → Access & security.

## Backups

- **Settings → Backup & recovery → Full App Backup** exports an encrypted archive (PBKDF2 +
  AES-256-GCM) of the essential data: wallet file and staking keystore, voter key/journal, token
  and settings — not the chain database or logs. Restore is offered on a fresh installation only.
- Wallet backup/recovery and the 24-word phrase: see [RECOVERY.md](RECOVERY.md). Keep an offline
  backup; never store the recovery phrase or passphrase digitally unencrypted.
- The chain database can be copied separately (see [DATABASE_RECOVERY.md](DATABASE_RECOVERY.md));
  before enabling proof pruning consider keeping a pre-pruning copy if you may need old proofs.

## Updates

### Upgrade to v3.2.0 (from v3.1.0, the v3.1.1 hotfix or v3.0.3)

v3.2.0 is published (2027-01-02) and production-signed with the same production key as v3.1.0
and v3.0.3; app 3.2.0 has versionCode 36 and embedded core Z0 v3.0.2 (`g634501b`, compiled
checkpoint 56,400 — no consensus change).

- **In-app update (production-signed release).** Settings → Updates → **Check for Updates** →
  **Download & verify update** → **Install update**, then confirm in the app and in Android's
  confirmation dialog. versionCode 36 is higher than v3.1.0 (34), the private v3.1.1 hotfix (35)
  and v3.0.3 (33), so Android installs it in place. Wallet file, voter key and voting journal
  (never rolled back or replaced), staking keystore, chain data, settings, Storage Saver state
  and the dashboard access token are kept. Installing stops a running staking daemon: after the
  update, unlock the wallet and start the staking daemon again. The embedded core moves to
  **Z0 v3.0.2**; v3.0.1 restart data is reused without a first replay (checkpoints are a
  superset; no consensus change). The three opt-ins (Automatic Staking in approval mode, live
  balances while locked, Wallet notifications) stay **off by default** and need fresh
  authentication to enable; no new Android permission is requested.
- **adb (production-signed APK over the official v3.1.0 / v3.1.1 hotfix / v3.0.3):**

  ```bash
  adb install -r GabaraZ0Node-v3.2.0-release.apk
  ```

  Same production signing key, so the install succeeds and data is kept. A test-signed build
  cannot install over a production-signed installation (see Signing identities below).
- **Before updating:** export a backup (Settings → Backup & recovery → Export app backup) and
  keep it off the device. Never run the same voting keys on two machines.
- **After the update:** Settings → Advanced shows app `3.2.0 (36)` with embedded core
  `3.0.2 (g634501b)`; the Node screen and dashboard show the node running and the same chain
  height; the wallet balance matches; the vote journal is intact (never roll back or delete a
  voting journal). See [RELEASE_NOTES-v3.2.0.md](RELEASE_NOTES-v3.2.0.md) for what changed.

### Upgrade from v3.0.3 to v3.1.0

v3.1.0 is published (production-signed with the same production key as v3.0.3) on 2027-01-01;
this section describes the production upgrade from v3.0.3.

- **In-app update (production-signed release).** Settings → Updates → **Check for Updates** →
  **Download & verify update** → **Install update**, then confirm in the app and in Android's
  confirmation dialog. The production v3.1.0 APK is signed with the same production key as
  v3.0.3 (and 3.0.2, 3.0.1, 3.0.0, 2.2.0) and has versionCode 34 (> 33), so Android installs it
  in place. Wallet file, voter key and voting journal (never rolled back or replaced), staking
  keystore, chain data, settings, Storage Saver state and the dashboard access token are kept.
  A running staking daemon does not block the install, but installing stops it: after the
  update, unlock the wallet and start the staking daemon again (the Updates dialog warns about
  this). The embedded Z0 core is unchanged at **Z0 v3.0.1 (commit `db20455`)** — no consensus
  change — so the update does not bundle a new core and writes no new first-replay marker; a
  3.0.3 installation already has the v3 asset/config migration complete
  (`run/migration-v3.json`). A fresh `run/install.json` is rewritten to `fresh:false`
  (upgraded installations are never treated as fresh, so restore stays unavailable).
- **adb (production-signed APK over the official v3.0.3):**

  ```bash
  adb install -r GabaraZ0Node-v3.1.0-release.apk
  ```

  Same production signing key as v3.0.3, so the install succeeds and data is kept.
- **Signing identities do not mix.** A test-signed release candidate
  (debug/test key) **cannot** install over the production-signed app and vice versa
  (`INSTALL_FAILED_UPDATE_INCOMPATIBLE`); the in-app updater also refuses a differently signed
  APK. Moving between a test-signed build and the production release requires
  Settings → Backup & recovery → Export app backup → uninstall → install the other build →
  Restore app backup (restore is offered on a fresh installation only and stays signing-locked
  until the device-credential confirmation; see [RECOVERY.md](RECOVERY.md)).
- **Before updating:** export a backup (Settings → Backup & recovery → Export app backup) and
  keep it off the device. Never run the same voting keys on two machines.
- **After the update:** Settings → Advanced shows app `3.1.0 (34)` with embedded core
  `3.0.1 (gdb20455)`; the Node screen and dashboard show the node running and the same chain
  height; the wallet balance matches; the vote journal is intact (never roll back or delete a
  voting journal). See [RELEASE_NOTES-v3.1.0.md](RELEASE_NOTES-v3.1.0.md) for what changed.

- **Gabara App Updates** (Settings → Updates / Node → Updates) checks a GitHub Releases
  repository for a newer APK (automatic check every 12 hours while the node service runs, or
  **Check for Updates**), shows the available version, release notes and download size, and
  verifies the SHA-256, package name, a strictly newer versionCode and the signing identity
  before handing it to Android's installer after your confirmation. It refuses downgrades and
  differently signed builds and stays blocked while a wallet operation is running (including
  create/create-watch/restore jobs; an update-pending marker also pauses new wallet commands
  while Android's confirmation dialog is open). A running staking daemon does not block the
  install, but the dialog warns that automatic attestations stop and must be started again after
  unlocking. A cancelled or failed Android install is shown as a banner on the Updates card; a
  verified download survives a page reload (re-validated from disk) and is cleaned up after an
  install, cancel/failure or a changed update source; a failed or missing update check (for
  example an offline 12 h automatic check) or saving the unchanged update source keeps the
  verified download and **Install update** stays available — it is discarded only when a
  successful check offers a different APK or the update source is changed or cleared. It
  defaults
  to the project repository `gabara88/gabara-z0-android`; enter another `owner/repo` or GitHub
  URL to override it, or **Clear** to disable checks until a source is entered again. It
  selects the highest semantic version among all published (non-draft) releases, not simply the
  newest-created one, and offers a stable installation stable releases only (a release whose
  tag carries a pre-release suffix counts as a pre-release, and a newer pre-release is shown but
  not offered); when the installed version cannot be read as a version, or no published release
  tag can be read as a version, it is reported as **Cannot compare versions**, never as up to
  date (unreadable tags alongside valid ones are listed as ignored and the valid release is
  reported).
- **Upstream releases** (z0, z0-Miner, z0-Wallet) are shown separately; the dashboard does not
  replace upstream binaries automatically.
- `scripts/update_android.sh --deploy [apk] [--graceful] [--force]` is a PC-side verified
  deployment flow for a connected device: checksum + signature check, backup of the installed
  APK, voter key/journal hash snapshot, wallet-busy guard (refused while a wallet job or a
  `z0-wallet`/`pa2-prover`/`sa2-prover` process is active; the optional long-running staking
  daemon `z0-wallet … staking-daemon` is recognised from its command line and does not block;
  an unreadable busy state — failed `adb forward`, empty/unreadable token or another probe
  error — fails closed unless `--force`; a dashboard older than v3.1.0 that answers HTTP 404
  for `/api/wallet/busy` is read through `GET /api/status` `wallet.busy_job`), optional graceful
  stop of a running node (`--graceful`), `pm install -r`, post-install health checks and
  automatic rollback on failure. It **needs a debuggable test-signed build**
  (`Z0_RELEASE=0`, `adb shell run-as` is refused for non-debuggable installs):
  a non-debuggable release APK or a non-debuggable installed app is refused up front. A node
  stopped by `--graceful` is started again after the install and also when the install-time
  wallet guard refuses (nothing is installed then). Post-install
  verification waits through a first replay while its logged percentage advances; when the node
  was stopped on purpose in the dashboard (`run/stopped`), held by low storage
  (`run/low_storage.flag`) or all services were stopped (`run/user-stopped`), the update is
  verified without RPC (installed version/versionCode, bundled `bin/z0d` hash, v3 migration marker
  where the service restarts, dashboard) and `--graceful` never starts a stopped node.
  `--build` rebuilds and deploys the debuggable APK that build produced (`dist/apk/z0node.apk`;
  `--apk` overrides); `--build` with `Z0_RELEASE=1` is refused before building — the release APK
  cannot go through this flow (build it with `scripts/build_android.sh` then
  `Z0_RELEASE=1 bash scripts/build_apk.sh`; official releases are installed in-app or with
  `adb install -r`). The check-only mode reports an unreachable release
  feed as `check failed for <repo>` and exits non-zero. Deploying an APK stops the running
  processes, including the wallet/staking daemon, and locks the wallet; unlock and restart
  automatic attestations afterwards (the staking daemon is stopped by the install, not refused
  by the guard).

## Uninstall / factory reset

Uninstalling the app removes its private storage including the wallet, voter key and chain
database. Export a backup first if you need any of it. Clearing app data has the same effect.
