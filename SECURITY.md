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
| `v2.2.0` (code 29) | Current official release (experimental — see the README disclaimer): automatic Storage Saver, permanent switch, honest storage figures, launcher icon, native startup screen, mobile Settings, wizard fix, in-app updates |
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
  once and cleared from the form.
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
  system credential prompt. The app's own system prompts (QR scanner, file pickers, screen-lock
  confirmations, the Node screen, permission dialogs, battery settings) do not trigger the lock,
  and leaving the app while one of them is on top re-locks only if the screen turned off or the
  device locked meanwhile; the locked state survives an activity relaunch or process restart.
  FLAG_SECURE is scoped to the locked state and one-time secret overlays (the ordinary
  dashboard stays capturable), Recents snapshots
  are disabled on Android 13+, and cleartext HTTP is allowed only to 127.0.0.1/localhost. Token
  comparison and passphrase checks are constant-time, and failed passphrase confirmations are
  throttled and persisted across restarts.
- **Storage Saver (v2.2.0).** The only automatic configuration change writes the three
  Storage Saver keys to `data/z0d.json` and requests a graceful restart through the existing
  control file — only after a sustained caught-up sync on a fresh installation, never while a
  wallet job is busy or a voting duty is recent, and never over a user's OFF decision or a custom
  storage configuration. Pruning is irreversible; see [docs/PRUNING.md](docs/PRUNING.md).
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
  not print the token.
- **Update pipeline.** `scripts/update_android.sh` verifies the APK signature and, when the
  `.sha256` sidecar is present, the APK's SHA-256 before installing (a mismatch refuses; a
  missing sidecar only prints the computed hash); it backs up the running APK, snapshots voter
  key/journal hashes and restores the previous APK automatically when the node does not come up
  healthy. Android itself
  refuses upgrades signed with a different key. Gabara app updates (Settings → Updates) use a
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
  file + staking keystore, voter key/journal, token, settings) as a PBKDF2-HMAC-SHA256 +
  AES-256-GCM archive with an allowlist and 64 MB cap (chain DB/logs excluded); restore is only
  offered on a fresh installation.
- **Repository hygiene.** No keystore, password, token, voter key, journal, wallet file, personal
  path, device serial or production database is committed to shipped code. Test fixtures use
  fictitious wallet and device data only. `scripts/secret_scan.sh` scans the tree, the entire
  project folder (`--all-files`), the Git history, compiled binaries, both APKs and nested
  archives/archives with image metadata and UTF-16 support before any release. See
  [docs/SECURITY.md](docs/SECURITY.md) and [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md).

This project packages and supervises third-party open-source software (see [NOTICE](NOTICE));
report upstream protocol or node bugs to the upstream projects as well.
