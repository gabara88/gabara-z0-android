# Security model

> **v3.0.3 note:** the embedded core is official Z0 v3.0.1 (commit `db20455`; `0647314` in app 3.0.0–3.0.2), rebuilt from the pinned `native/z0` snapshot with the reviewed patches in `patches/`; the network bundle is the official `network/` (identical in the v3.0.0 and v3.0.1 release archives; manifest `app/assets/network-manifest.txt`). The app's asset migration stages and SHA-256-verifies every bundled file before an atomic rename, and the release was checked with `scripts/secret_scan.sh`; the updater still verifies SHA-256, package name, versionCode and signing identity and refuses to install during a wallet operation.

Gabara Z0 Node runs an official Z0 full node, voter, wallet, staking daemon and optional miner on
an Android device under a foreground service, with a loopback-only control panel. This document
describes the threat model, the key handling and the protections in the source.

## Assets and threats

| Asset | Protection |
|---|---|
| Spending keys / wallet file | Official `z0-wallet` encryption (Argon2id + AES-256-GCM); passphrase never stored in plaintext, never logged, never returned by status; memory-only while the spending session is unlocked; zeroized on lock; fresh re-authentication (120 s) before signing, export or daemon start |
| Staking hot key (restricted signer) | The official `staking-daemon` uses a restricted keystore key that can attest but not spend; starting it requires explicit consent and a fresh passphrase; the bridge then stops `z0-wallet-rpc` and wipes the passphrase |
| Voter key and vote journal | App-private `data/voter/` (0600), file-locked against a second voter process; the journal is never rolled back by the app; vote-duty signing uses the voter key directly and never exposes it to the dashboard API. The journal header binds it to this installation's random host id (`run/machine-id`, passed as `Z0_MACHINE_ID`; only the SHA3 hash is written): a journal that carries a host is refused on another device; a journal written before this build has no host and is bound by whichever device opens it first — let the source device open the journal once before copying/exporting, and never copy `data/voter` to a second signer. `voter.json` carries a never-aged `ever_issued` marker once a key was issued; a legacy `voter.json` without the field is treated as used when its `issued`/`counted` lists are non-empty, and as unknown (accepted only with a floor-less single header line) when they are empty, so an aged-out identity never looks unused |
| Dashboard/RPC/wallet-RPC tokens | Random tokens in app-private files (0600): 256-bit dashboard token, 192-bit node RPC token (upstream z0d), 128-bit wallet-RPC token; session cookies are hashed in memory/disk; tokens are never written to the dashboard's own logs and are redacted from any log text the UI or APIs return |
| Paired wallet / voter pairing secret | App-private files; the pairing code is shown on demand only in an unlocked wallet with a fresh passphrase confirmation, under screen protection (FLAG_SECURE), and is redacted from log text |
| Chain database | App-private storage; pruning is irreversible and only acts on old whole blocks as configured |

**In scope:** a malicious web page or local network attacker reaching the dashboard (mitigated by
loopback binding, token login, CSRF + Origin checks, session expiry, throttling), a lost or
stolen device (mitigated by the system screen lock, optional Keystore-sealed passphrase and the
dashboard device-lock screen), a malicious app on the same device (mitigated by Android app
sandboxing and private storage), and accidental leakage in published builds (mitigated by the
privacy scan and build hygiene).

**Out of scope / accepted risks:** a rooted or compromised device or a malicious keyboard/OS can
read app memory while the wallet is unlocked; a user who shares the 24-word recovery phrase or
passphrase loses the funds; the node software itself (upstream z0) and the proving circuits are
trusted as published; this is experimental release software — see the README disclaimer; review
the source and test with an empty wallet before relying on it for significant funds.

## Wallet modes

- **Voting-only (default):** no wallet file on the device; node and finality voter run with the
  device's own voter key. Wallet APIs are refused.
- **Full local wallet:** official `z0-wallet` file in `data/wallet/`; create/import through the
  wizard or Settings. Lock/unlock with the passphrase; optional "remember passphrase" seals it
  with an Android Keystore AES-256-GCM key (ciphertext only at rest); the app requires a system
  device-credential confirmation (Keyguard) before unsealing, and unseal() is armed only after
  the verified Keyguard result (single-use). The Keystore key is not itself tied to user
  authentication, so a rooted/compromised device or the debuggable test build (adb run-as) can
  decrypt run/wallet.sealed without the prompt; Keystore-level user-auth binding is a tracked
  follow-up.
- **External / watch-only:** import a view key from an externally signed wallet; balances and
  history are shown, every signing operation stays on the external wallet.
- **Restricted signing for automatic attestations:** the staking daemon runs with only the
  staking key K_s. While it runs the spending session is locked (`staking_locked: true`) and
  the wallet RPC is stopped; the daemon keeps attesting. Spending requires stopping the daemon or
  unlocking a full session. Swapping wallet modes locks the wallet and stops the daemon first.

## Dashboard and API security

- **Loopback only.** The dashboard binds `127.0.0.1:8080`, node RPC `127.0.0.1:9930`, wallet RPC
  `127.0.0.1:9940` (only while unlocked) and the voter endpoint `127.0.0.1:39771`. By default
  the P2P port `9931` is the only network-facing listener; if the owner sets `run/voter.addr` to
  the tablet's LAN address, `z0-voter` additionally listens on `0.0.0.0:39771` (opt-in; see
  `config/voter.addr.example`). Do not expose the dashboard port to the internet.
- **Login and sessions.** The device token (256-bit for fresh installs; an existing valid token
  is preserved) is exchanged at `POST /login` for a random session cookie (`HttpOnly`,
  `SameSite=Strict`; idle 12 h, absolute 24 h; logout invalidates; login failures throttled).
  Only `SHA-256(session)` is stored (`run/dashboard-sessions.json`, 0600) so sessions survive a
  dashboard restart without a usable cookie at rest. Settings → Access & security can show,
  copy and regenerate the token (regeneration invalidates old sessions and does not echo the
  token in JSON). "Forgot access token?" recovers access offline after the system
  device-credential prompt. The in-app WebView sets the device cookie in-process; navigation is
  restricted to loopback and the native bridge (`Z0Native`) is exposed only to that page.
- **CSRF and Origin.** Every non-GET `/api/*` request must carry the per-process `X-Z0-CSRF`
  token and a loopback `Origin`.
- **Fresh authentication.** Sensitive operations (send/transfer/consolidate, stake/unstake/withdraw,
  claim rewards, backup, show recovery phrase, export view key, voter pairing, showing the voter
  pairing code, starting the staking daemon) require a passphrase confirmation within the last
  120 s (`POST /api/auth/fresh`). Wrong in-memory confirmations (`/api/auth/fresh` and unlocking
  an already-unlocked wallet) are throttled server-side: 5 free failures, then progressive
  1/2/4/8 s delays, and a 300 s lockout after 10 failures within 10 minutes, persisted in
  `run/wallet.authguard.json` so a dashboard restart cannot reset it; a correct confirmation or a
  full Argon2id unlock clears it (delays sleep outside the wallet lock). Concurrent confirmations
  are serialized and the throttle/lockout is re-evaluated after each delay before the passphrase
  is compared, so parallel requests cannot bypass the delay or the lockout.
  The full-app backup export is gated too (D7): a 12-character passphrase minimum, the Android
  system screen-lock (Keyguard) prompt, and — when a full-mode signing wallet exists — the
  wallet unlocked with a fresh passphrase confirmation (a voting-only or external wallet file
  needs the Keyguard confirmation only; an unknown mode with a wallet file fails closed as
  signing); the gate is evaluated in Java (the native bridge), the wallet state is read off the
  UI thread, and the gate is re-checked after the file picker before writing.
  The CLI `consolidate` needs the same confirmation as the RPC method. Dry-run previews never
  submit anything and never write the wallet file, staking keystore, claim keys or stake queue
  (the preview mode is derived only from the `--dry-run` flag actually handed to `z0-wallet` for
  send, stake, unstake and consolidate; a preview requested for any other command — including
  create, create-watch, restore, voter-code and the staking daemon — is refused before anything
  runs instead of running for real). Opening a wallet file in the pre-v3 legacy format still
  performs upstream's one-time file-format upgrade (a brief `.v1.bak` next to the rewritten
  file) on the first open, previews included; once the wallet is in the current format previews
  never write it. A new stake (amount or single denomination) is refused while the unfinished
  stake queue is non-empty unless resume is explicit; a resume whose queued entry matches a live
  bond already in the wallet (a stale queue left by an older build) is refused unless the caller
  explicitly drops the stale entry (`--reconcile-existing`) or asks to create the queued bond
  anyway (`--resume-existing`). Confirm stays disabled until a matching Preview succeeded.
- **Read-only node RPC proxy.** The dashboard exposes a whitelist of read methods only (no
  explorer or signing methods such as `getblockinfo`).
- **Device-lock screen.** When the screen turns off, the device locks, or the user leaves the app
  (Home/Recents/another app) from the dashboard, the Node screen or the QR scanner, the native
  "Dashboard locked" screen covers the WebView and pauses rendering/polling; unlock uses the
  system PIN/pattern/password/biometric. The app's own system prompts (QR scanner, file pickers,
  screen-lock confirmations, the Node screen, permission dialogs, battery settings) do not
  trigger the background lock. Residual, documented precisely: Android gives the underlying
  activity no callback when Home/Recents is pressed while a system prompt of the app is on top,
  so if the user leaves the app while one of those system prompts is on top, the dashboard is
  re-locked on return only when the screen turned off or the device locked while the prompt was
  open — return to the dashboard first before leaving the app. The locked state is persisted
  (SharedPreferences `z0node_lock` / `dashboard_locked`) and survives an activity relaunch (font
  scale, display size or locale change) or process restart while the app was backgrounded; it is
  cleared by the device-credential unlock, or when the switch is turned off / the screen lock is
  removed. Node, voter, staking and mining keep running. The setting ("Lock the dashboard when
  the device locks or the app is left", `run/app-lock.json` `lock_on_screen_off`, default on)
  disables all of this when turned off.
- **Screen capture.** FLAG_SECURE is scoped: it is set only while the dashboard is locked or
  while a one-time secret overlay is on screen (recovery phrase, backup + recovery key, view
  key, voter key setup, pairing code) and released when the overlay closes or the page reloads.
  On Android 13+ the Recents snapshot is disabled (`setRecentsScreenshotEnabled(false)`), so
  Recents shows the app icon instead of a live snapshot; the ordinary dashboard remains
  capturable by the owner (screenshots/recordings).
- **Cleartext traffic.** The app uses an Android network security config
  (`res/xml/network_security_config.xml`) that permits plain HTTP only to 127.0.0.1 and
  localhost (in-app dashboard/WebView, updater status check); every other host requires HTTPS.
  targetSdk stays 28 so the bundled ARM64 binaries can keep executing from app storage (W^X
  applies from API 29); the SDK migration is tracked separately.
- **Native startup screen.** Shows status cards and a collapsed Advanced section (PIDs, device,
  RPC, loopback URL, log paths). It never prints the dashboard token.
- **Constant-time comparisons** are used for tokens and passphrases.

## Permissions

| Permission | Why |
|---|---|
| `INTERNET`, `ACCESS_NETWORK_STATE` | node networking, loopback dashboard, upstream/app update checks |
| `WAKE_LOCK`, `FOREGROUND_SERVICE`, `RECEIVE_BOOT_COMPLETED`, `POST_NOTIFICATIONS` | keep node/voter/wallet/dashboard alive 24/7 with a visible foreground notification; restart after reboot |
| `REQUEST_IGNORE_BATTERY_OPTIMIZATIONS` | ask the user to exempt the app so Android does not freeze it |
| `REQUEST_INSTALL_PACKAGES` | install a verified app update through Android's PackageInstaller (user confirms) |
| `CAMERA` | optional QR scanning in the app (no image stored or sent) |

## Secrets and files

| Path (app-private `files/z0/`) | Content | Protection |
|---|---|---|
| `data/wallet/z0-wallet.json` (+ `.staking`, `.stakesign`, `.votes`, `.registrations`, pairing file) | official encrypted wallet state | created only when a full wallet is chosen; app-private |
| `run/wallet.sealed` | optional Keystore-sealed passphrase (ciphertext); app-level device-lock confirmation before unseal (the Keystore key is not user-auth-bound) | 0600 |
| `run/wallet.authguard.json` | in-memory passphrase-confirmation throttle (failure counters + lockout time only, never a passphrase) | 0600 |
| `data/voter/voter.key`, `data/voter/votes`, `voter.json` | voter key, vote journal, pairing | 0600, locked |
| `run/dashboard-token`, `data/rpc-token`, `run/wallet-rpc-token` | random tokens | 0600 |
| `run/dashboard-sessions.json` | SHA-256 hashes of sessions | 0600 |
| `data/p2p-identity` | node P2P identity key | app-private |
| `run/install.json`, `run/saver.auto.json` | Storage Saver fresh-install flag and decision state (no secrets) | app-private |
| `run/machine-id` | random per-install host id (64 hex) for the vote-journal binding (`Z0_MACHINE_ID`); not backed up | 0600 |
| `run/restore.pending.json`, `run/previous-device/` | restored-installation lock marker and the preserved previous-device journals/keystore (never deleted) | app-private |
| `data/z0d.json` | optional node/storage profile | app-private |

Never commit any of these to a repository, paste them into an issue or include them in a
screenshot. Logs redact tokens: the log viewer, status tails and wallet logs mask the current
dashboard, node-RPC and wallet-RPC tokens, session cookies (z0dash=...), Bearer tokens and voter
pairing codes (z0v1:...) before returning them; the dashboard does not write tokens to logs or
URLs. Redaction happens at the API boundary; raw log files on disk are not rewritten.

## Update and backup security

- **PC-side deployment** (`scripts/update_android.sh --deploy`): verifies the APK signature and,
  when the `.sha256` sidecar is present, the APK's SHA-256 (a mismatch refuses; a missing
  sidecar only prints the computed hash); backs up the installed APK, snapshots voter key/journal hashes, optionally
  stops the node gracefully, runs `pm install -r`, checks the node comes back healthy (RPC,
  height not regressed, voter files unchanged) and rolls back to the backup APK on failure.
- **In-app updates:** the update source is a GitHub Releases repository — the project repository
  `gabara88/gabara-z0-android` by default, overridable with another `owner/repo`, and disabled
  when cleared ("Update source not configured."). Releases are checked automatically every 12 h
  and on demand (**Check for Updates**); the card shows the available version, release notes,
  download size and package. The updater only reads release metadata; the app downloads an APK
  only over https from GitHub hosts after the release's SHA-256 matches, the package name is
  `com.gabara.z0node`, the versionCode is strictly newer than the installed one and the signing
  certificate set matches the installed app, then asks Android's PackageInstaller to install
  after an in-app confirmation and the system confirmation. Equal or lower versionCodes and
  differently signed packages are refused; installation is refused while a wallet operation is
  active. An in-place update preserves wallet, voter, chain, settings and Storage Saver data.
  Future releases follow `2.2.1` → `2.2.2` → `2.3.0`.
- **Encrypted app backup:** PBKDF2-HMAC-SHA256 + AES-256-GCM archive of an allowlist (wallet,
  staking keystore, voter key/journal, settings; 64 MB cap; chain DB/logs excluded). Export
  requires a passphrase of at least 12 characters (older 8-character backups still restore), the
  confirmed Android device credential (Keyguard) and — for a full-mode signing wallet — an
  unlocked wallet with a fresh passphrase confirmation. Per-installation credentials are never
  transferred: the
  dashboard/RPC tokens and the P2P identity are excluded, as are `run/voter.addr` (the voter
  endpoint stays loopback), `run/app-lock.json` and `run/machine-id`. Restore is offered only
  on a fresh installation (`run/install.json` fresh:true, no wallet files, a pristine never-used
  voter identity with a serde-exact header-only vote journal and no pending restore). An
  in-place app update rewrites an existing `run/install.json` fresh:true entry to fresh:false
  (upgraded installations are never fresh); a missing `install.json` is treated as fresh (first
  start before the service wrote it). A legacy `voter.json` without `ever_issued` is accepted
  only with empty lists and a floor-less single header line (non-empty lists are treated as
  used on first open); the archive is decrypted and validated before any service is touched
  (every entry is read through a 128 MiB decompressed-size cap), the services are stopped
  under the watchdog lock, and freshness is re-checked immediately before writing. Restored
  anti-double-sign journals, the staking keystore and a LAN pairing (the pairing file's own
  address, or `run/voter.addr` in older backups) are NOT activated: they are preserved under
  `run/previous-device/restore-<stamp>/backup/` (this device's own voter identity
  `voter.key`/`voter.json`, journals, lock files and wallet journals under `.../local/`), and a
  quarantined LAN pairing must be re-paired; `run/restore.pending.json` is written before any
  live file, and while it exists `z0d` starts without `--voter`, any `z0-voter` is stopped and
  the dashboard refuses to start the staking daemon. Only an explicit owner confirmation through
  the device credential writes `recovery.json` into the archive, removes the marker and unlocks
  signing; journals are never deleted. Wallet recovery phrase and view-key exports are separate,
  fresh-authenticated one-time outputs; their in-app "Copy securely" action uses a sensitive
  clipboard entry (`EXTRA_IS_SENSITIVE` on Android 13+) cleared after 45 s, and when leaving
  the app if the clipboard is still readable (Android 10+ blocks reads in the background, so
  the 45 s timer finishes the clear). Delete exported files after use.

## Storage Saver safety (v2.2.0)

Fresh installations arm automatic Storage Saver; it writes the three profile keys and requests
one graceful restart only after a sustained caught-up sync, and defers while a wallet job is busy,
a voting duty is recent or the node replays its saved blocks after an update. It never overrides
an explicit OFF, never modifies a custom storage configuration, caps restart attempts at two, and
reports an error instead of looping. Since the v3.1.0 safety patch Storage Saver records a
`fingerprint` of the storage keys it wrote in `run/saver.auto.json` and never rewrites or restarts
for a configuration that differs from it (archive, custom depth/cache, a hand edit); an explicit,
confirmed ON / retention-profile choice in the app replaces an owner-managed configuration once
(a one-shot `claim`), and a corrupt `data/z0d.json` is reported as an error without being written.
Pruning drops old proof bodies irreversibly — see [PRUNING.md](PRUNING.md), [DATABASE_RECOVERY.md](DATABASE_RECOVERY.md)
and [RECOVERY.md](RECOVERY.md) before enabling it on data you may need to verify later.

## Privacy and release hygiene

- No keystore, keystore password, token, voter key, journal, wallet file or production database
  is committed. Build scripts remap and strip builder paths out of compiled binaries and refuse
  to package a binary that still contains one.
- Test fixtures contain only fictitious wallet and device data (placeholder addresses containing
  `fixture`, sample balances, a fictional demo device). Screenshots captured with the test tooling
  come from the fixture server, not from a real wallet, and the full capture set is kept local:
  `screenshots/` is git-ignored. Only the small curated set of balance-free screens shown on the
  README main page is published in this repository.
- `scripts/secret_scan.sh` (see [BUILD_GUIDE.md](BUILD_GUIDE.md)) scans the tree and Git history,
  the entire project folder including ignored/untracked files (`--all-files`), the compiled
  binaries and both APKs, including TAR/TAR.GZ/GZ/XZ/BZ2 archives, nested archives, image metadata
  and UTF-16 text, against credential patterns, personal path patterns and an optional private
  terms file. Run it before any publication; its hit output never prints secret values.
- The only wallet address shipped in the app is the developer's public donation address shown
  in Settings → About ("Made by Gabara"); it is the only address intended to be public.

## Disclosure

Report security issues privately as described in [../SECURITY.md](../SECURITY.md). Never attach
real keys, tokens, passphrases, personal data or unredacted logs.
