# Security Policy

## Reporting a vulnerability

Please **do not open a public issue for security problems**. Use the repository's
**Security → Advisories → Report a vulnerability** (private security advisory) with:

- the affected version (e.g. `v2.2.0`), Android version and device model;
- steps to reproduce, impact and, if possible, a proof of concept;
- whether the issue involves key material, the staking keystore key, the dashboard token/session,
  the CSRF/fresh-auth checks, the RPC/pairing secrets or the update pipeline.

Never include real voter keys, dashboard/RPC tokens, pairing secrets, keystores, recovery
phrases or personal data in a report, issue, log or screenshot. Redact tokens before sharing
logs.

## Supported versions

| Version | Status |
|---|---|
| `v3.2.0` (code 36) | **Latest published official release** (2027-01-02; production-signed with the same production key as v3.0.3–v3.1.0; experimental — see the README disclaimer): embedded Z0 core v3.0.2 (commit `634501b`, no consensus change) plus eleven client-side patches; five themes, guided vote-journal recovery, truthful Storage Saver forecast, Automatic Staking (owner-approval mode only), live balances while locked and private wallet alerts (see [docs/RELEASE_NOTES-v3.2.0.md](docs/RELEASE_NOTES-v3.2.0.md)) |
| `v3.1.0` (code 34) | Previous official release (2027-01-01; production-signed with the same production key as v3.0.3): embedded Z0 core v3.0.1 (commit `db20455`, no consensus change) plus ten client-side patches; the v3.1.0 remediation (WP1–WP4, see [docs/RELEASE_NOTES-v3.1.0.md](docs/RELEASE_NOTES-v3.1.0.md)) |
| `v3.0.3` (code 33) | Earlier official release (experimental — see the README disclaimer): Z0 core v3.0.1 (multi-peer sync, checkpoints to block 53,000), one-time post-update replay, bounded statements cache, in-app updates, Storage Saver profiles |
| `v3.0.0` – `v3.0.2` and `v2.2.0` (code 29) | Earlier official releases; superseded |
| earlier pre-release candidates (`v2.2.0-rc1` … `v2.2.0-rc11`, `v2.1.0-rc1`, `v2.0.0-rc1`) | Superseded — test-signed builds; migrate with the app's encrypted backup or install the release APK on a fresh device |

This is experimental software: test with an empty wallet, keep secure backups and review the
source before relying on it for significant funds.

## Security design in one page

- **Keys.** A voting-only installation holds only a voter key (`files/z0/data/voter/voter.key`,
  mode 0600) and its vote journal. Wallet modes exist only after an explicit switch in Settings:
  full local wallet (official `z0-wallet` encryption: Argon2id + AES-256-GCM) or external
  watch-only. The wallet passphrase is never written to disk in plaintext, never logged and never
  returned by status; it lives in dashboard memory only while the spending session is unlocked
  and is zeroized on lock. Recovery phrase, backup/recovery key and view-key outputs are returned
  once and cleared from the form. Optional "remember passphrase": new `v2:` seals use an Android
  Keystore key bound to the device lock (time-bound, usable 30 seconds after a device-credential
  confirmation; saving asks for the device lock once and every unseal is armed only after a
  verified device-lock confirmation), older `v1:` seals still open and are upgraded on the next
  device-lock unseal or save; a screen-lock change invalidates only the saved passphrase (enter
  the passphrase again and save it — the wallet file and passphrase are unaffected).
- **Restricted signing.** The automatic-attestation staking daemon (`z0-wallet staking-daemon`)
  is started only after explicit consent and a fresh passphrase confirmation. The official daemon
  keeps only the staking keystore key K_s ("hot keys: attest, not spend"); the bridge then stops
  `z0-wallet-rpc` and wipes the passphrase, so spending stays locked (`staking_locked: true`)
  while attestations continue. Auto-lock applies while the daemon runs (spending session only).
- **Fresh authentication.** Moving value, exporting keys, changing voter pairing, showing the
  voter pairing code and starting the daemon require the passphrase to be re-confirmed within
  120 s (`POST /api/auth/fresh`). Wrong in-memory confirmations are throttled: 5 free tries,
  then 1/2/4/8 s delays, and a 300 s lockout after 10 failures (persisted across dashboard
  restarts in `run/wallet.authguard.json`; a correct confirmation or a full Argon2id unlock
  clears it).
- **Dashboard access.** Loopback only (`127.0.0.1:8080`). Fresh installations get a unique
  256-bit device token (64 hex chars from `/dev/urandom`, atomic write, 0600); an existing valid
  token is preserved across restarts/updates. `POST /login` exchanges the token for a random
  256-bit session cookie (`HttpOnly; SameSite=Strict`, idle 12 h / absolute 24 h; logout
  invalidates); only `SHA-256(session)` is kept in memory and in `run/dashboard-sessions.json`
  (0600) so sessions survive restarts without storing a usable cookie. Settings → Access &
  security can show/hide/copy the token and regenerate it (new 256-bit token; old token and all
  sessions invalidated). "Forgot access token?" on the in-app sign-in page recovers access
  offline after the system device-credential prompt; `recoverToken` reveals the token once after
  the same prompt. Login failures are throttled. Every non-GET `/api/*` request needs the
  per-process `X-Z0-CSRF` token and a loopback `Origin`. The in-app WebView sets the device-token
  cookie in-process (never in a URL); navigation is restricted to loopback and the native bridge
  is exposed only to that page. Device-lock protection covers the dashboard with a native lock
  screen when the screen turns off/device locks or the user leaves the app (from the dashboard,
  the Node screen or the QR scanner), and pauses WebView rendering/timers; unlock uses the
  system credential prompt. Returning to the dashboard from any app-launched system prompt
  (file picker, screen-lock confirmation, Settings, notification permission dialog, the Node
  screen's battery-optimisation prompt or the QR scanner's camera permission dialog) requires
  the device credential again, unless a screen-lock confirmation just returned OK for that
  sensitive action (unlock, saved-passphrase unseal or save, token recovery, restored-signing
  activation); a cancelled confirmation locks too, and returning from the backup file picker
  asks again. The app's own Node screen and QR scanner return without an extra lock. The locked
  state and the pending-prompt markers survive an activity relaunch (rotation, font/display
  size, language) or a process restart while a prompt was open; the no-second-prompt exception
  relies on Android delivering the prompt result before the activity resumes (a device that
  delivers it later shows an extra prompt, never a missing lock). FLAG_SECURE is scoped to the
  locked state, one-time secret overlays and the background (set in `onPause`/`onStop`; best
  effort on Android 9–12/API 28–32, deterministic on Android 13+ where the Recents snapshot is
  also disabled); the ordinary foreground dashboard stays capturable. Cleartext HTTP is allowed
  only to 127.0.0.1/localhost. Token comparison and passphrase checks are constant-time, and
  failed passphrase confirmations are throttled and persisted across restarts.
- **Storage Saver (v3.0.0+, storage-key ownership since v3.1.0).** Storage Saver never modifies a storage configuration it did not
  write: a hand-edited `data/z0d.json`, archive mode or custom pruning keys are kept unchanged
  and Storage Saver stands down. On a fresh installation the automatic one-day profile (2,880
  blocks + 256 MiB statements cache) is applied only after a sustained caught-up sync (at least
  one outbound peer, recent tip, height advancing, no replay in progress), through a graceful
  restart requested with the `run/ctl` control file and only when no wallet job is busy and no
  voting duty is recent; an explicit ON selects the seven-day profile (20,160 blocks + 256 MiB
  cache) and OFF selects the z0 2.2.0 stock retention (40,320 blocks, checkpoint only).
  Pruning is irreversible; see [docs/PRUNING.md](docs/PRUNING.md) and
  [docs/DATABASE_RECOVERY.md](docs/DATABASE_RECOVERY.md).
- **Network exposure.** Dashboard (`127.0.0.1:8080`), JSON-RPC (`127.0.0.1:9930`), wallet RPC
  (`127.0.0.1:9940`, while unlocked) and the voter endpoint (`127.0.0.1:39771`) listen on
  loopback only. By default the P2P port (`9931`) is the only listener on the device's network
  interfaces; if the owner sets `run/voter.addr` to the tablet's LAN address, `z0-voter`
  additionally listens on `0.0.0.0:39771` (opt-in; see `config/voter.addr.example`).
  The dashboard's node-RPC proxy is a read-only whitelist (no explorer methods such as
  `getblockinfo`). PC access goes through `adb forward` (USB) or a browser on the device.
- **Secrets in app-private storage.** `data/rpc-token`, `run/dashboard-token`,
  `run/wallet-rpc-token`, `data/p2p-identity` and the voter/wallet files are created with
  restrictive permissions. Tokens are never written to the dashboard's own logs, URLs or release
  files and are redacted from any log text the UI or APIs return; the native node screen does
  not print the token. On Android z0d no longer writes the voter pairing code to `logs/z0d.log`
  (`Z0_NO_PAIRING_CODE_LOG=1`: only the voter fingerprint and a pointer to the full-wallet
  Staking & Voting → Voting → Show pairing code flow, which requires the unlocked wallet and a
  fresh passphrase confirmation); logs written by earlier versions are scrubbed in place
  (`z0v1:[redacted]`) by `NodeService` before z0d starts. Raw logs may still contain other
  diagnostic text and must be redacted before sharing.
- **Update pipeline.** `scripts/update_android.sh` is a PC-side flow for **debuggable
  test-signed builds only** (`adb shell run-as` is refused on non-debuggable installs; a
  non-debuggable release APK or installed app is refused up front with a clear message, WP4
  F029). It verifies the APK signature and, when the `.sha256` sidecar is present, the APK's
  SHA-256 before installing (a mismatch refuses; a missing sidecar only prints the computed
  hash); it backs up the running APK, snapshots voter key/journal hashes, refuses while a wallet
  job or a `z0-wallet`/`pa2-prover`/`sa2-prover` process is active — the optional long-running
  staking daemon (`z0-wallet … staking-daemon`, identified from its cmdline) is not a wallet
  job and does not block — and fails closed on an unreadable busy state unless `--force` (WP4
  F042; the probe falls back to `/api/status` on HTTP 404 from an older dashboard); it waits
  through a first replay while its logged percentage advances, verifies an install over an
  intentionally stopped / low-storage / user-stopped node without RPC (never starting it, WP4
  F028/F041), starts a `--graceful`-stopped node again on every exit path (including an
  install-time wallet-guard refusal), restores the previous APK automatically when the node
  does not come up healthy, and refuses `--build` with `Z0_RELEASE=1` up front (the release APK
  never goes through this flow; official releases use the in-app update or `adb install -r`).
  Check mode reports an unreachable release feed as a failed check (non-zero exit), never "up
  to date" (F099). Android itself
  refuses upgrades signed with a different key. In-app update downloads are cleaned up after a
  successful install commit, cancel/failure or a changed source; a verified download is
  re-validated from disk after a page reload (F100), Android's install result (cancelled/failed)
  is written to `run/app-update-install.json` and shown as a banner (F144), an install-pending
  marker (`run/update.pending`) pauses new wallet jobs / daemon start / signing RPC while the
  Android confirmation is open (F147), and the native install guard uses the tiny
  `GET /api/wallet/busy` probe (no node RPC, one retry, clear "could not verify" wording, F148).
  Gabara app updates (Settings → Updates) use a
  GitHub Releases repository only — by default the project repository
  `gabara88/gabara-z0-android`; another `owner/repo` can be entered, and **Clear** disables the
  check ("Update source not configured."). Releases are checked automatically every 12 h and on
  demand (**Check for Updates**); the card shows the available version, release notes, download
  size and package. The updater only reads release metadata; the app downloads the APK only over
  https from GitHub hosts after the release's SHA-256 matches, the package name is
  `com.gabara.z0node`, the versionCode is strictly newer than the installed one and the signing
  certificate set is identical to the installed app, then asks for an in-app confirmation and
  hands it to Android's PackageInstaller, which asks the user to confirm as well. Equal or lower
  versionCodes and differently signed builds are refused, installation is refused while a wallet
  operation is active, and an in-place update preserves wallet, voter, chain, settings and
  Storage Saver data.
- **Encrypted app backup.** Settings → Backup & recovery exports the essential app data (wallet
  file + staking keystore, voter key and vote journals including `votes.old`, token, settings)
  as a PBKDF2-HMAC-SHA256 + AES-256-GCM archive with an allowlist and a size cap (chain
  DB/logs excluded); the export requires the device lock and a fresh passphrase confirmation (for
  a full signing wallet) and is refused while a restore is pending. Restore is only offered on a
  fresh installation, refuses an existing/used voter identity, stops the services first
  (`quiesceForRestore`), quarantines the restored journals/staking keystore under
  `run/previous-device/restore-<stamp>/` and stays signing-locked until the owner confirms
  activation with the device credential; activation carries the quarantined vote journals to
  `votes.old` / `z0-wallet.votes.old` so the new journals import the previous vote history.
  Details: [docs/SECURITY.md](docs/SECURITY.md), [docs/RECOVERY.md](docs/RECOVERY.md).
- **Repository hygiene.** No keystore, password, token, voter key, journal, wallet file, personal
  path, device serial or production database is committed to shipped code. Test fixtures use
  fictitious wallet and device data only (placeholder `fixture` addresses and a few reviewed
  synthetic long-form test vectors that are allowlisted by exact path + content in
  `scripts/secret_scan.sh`; any other long-form `z01…` literal is flagged).
  `scripts/secret_scan.sh` scans the tree, the entire
  project folder (`--all-files`), the Git history, compiled binaries, both APKs and nested
  archives/archives with image metadata and UTF-16 support before any release. See
  [docs/SECURITY.md](docs/SECURITY.md) and [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md).

This project packages and supervises third-party open-source software (see [NOTICE](NOTICE));
report upstream protocol or node bugs to the upstream projects as well.
