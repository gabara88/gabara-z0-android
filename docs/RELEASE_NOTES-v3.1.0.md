# Gabara Z0 Android v3.1.0

**Remediation release — app 3.1.0 (versionCode 34), published 2027-01-01.** Embedded Z0 core
unchanged at **v3.0.1** (commit `db20455`) with ten client-side patches on Z0 v3.0.1 plus the
`miner-parent-watch` patch on z0-Miner v1.0.0 — **no consensus change**. Same production signing key
as v2.2.0 and v3.0.0–v3.0.3 (certificate SHA-256
`12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`); installs in place over v3.0.3
from **Settings → Updates** or with `adb install -r`.

## Release assets

- `GabaraZ0Node-v3.1.0-release.apk` — production-signed, non-debuggable, versionCode 34, versionName 3.1.0, ARM64 (Android 9+); SHA-256 `216d1ae1e35d99ad78719b9f2e4411ffe15f01ab02b8dbd9a7279e4a2bea43bc`; `48685778` bytes.
- `GabaraZ0Node-v3.1.0-release.apk.sha256` — SHA-256 of the APK.
- `GabaraZ0Node-v3.1.0-source.zip` — sanitised source at tag `v3.1.0`; its checksum is in `GabaraZ0Node-v3.1.0-source.zip.sha256` and `SHA256SUMS`.
- `GabaraZ0Node-v3.1.0-source.zip.sha256` — SHA-256 of the source archive.
- `SHA256SUMS` — the checksums of both files.

## Upgrade from v3.0.3

Back up first (Settings → Backup & recovery). The production upgrade is signed with the same key
and installs in place; the wallet, voter key and voting journal, staking keystore, chain database,
settings, Storage Saver state and dashboard token are kept. The embedded Z0 core is unchanged
(v3.0.1, `db20455`), so no first replay is required by a core change. See
`docs/INSTALLATION.md` (section “Upgrade from v3.0.3 to v3.1.0”) and the sections below.

## What v3.1.0 is

v3.1.0 is the remediation of the independent security and quality audit of v3.0.3 (findings
F001–F148, tracked in work packages WP1–WP5). It keeps the embedded Z0 core at **v3.0.1**
(`3.0.1 (gdb20455)`) and changes only Android app code, the dashboard, the updater, build/update
tooling, documentation, CI and the client-side native patches under `patches/`. Nothing in
validation, checkpoints for peers, staking/finality/voting rules or wire formats changed — there
is **no consensus change**, and v3.1.0 follows the same chain as 3.0.x.

What did **not** change: the production signing identity across official releases (v2.2.0,
v3.0.0–v3.1.0), the official mainnet network bundle (114 files,
byte-identical), `z0-miner`'s command line and flags (upstream z0-Miner v1.0.0 plus the client-side `patches/miner-parent-watch.patch` described below; the miner is unchanged without `Z0_MINER_PARENT_WATCH=1`), the `minSdkVersion 28` /
`targetSdkVersion 28` choice (decision D3; compiled against android-36 with build-tools 37.0.0),
and your existing data — an in-place upgrade from v3.0.3 keeps the wallet, voter key and voting
journal, staking keystore, chain database, settings, Storage Saver state and dashboard token.

## Security and safety (WP1 and follow-up)

- **Wallet auto-lock tied to user actions.** Only real user actions (unlock, fresh
  authentication, signing/address wallet commands and RPC actions, completion of those jobs,
  starting/stopping the staking daemon) extend the idle timer. Read-only polling and automatic
  read-only jobs (bonds, rewards, balance, …) no longer keep the wallet unlocked.
- **Keystore auth-bound saved passphrase (vault v2) with migration.** "Remember passphrase" now
  seals with a v2 key that Android allows to be used only for 30 seconds after a device-credential
  confirmation (Keyguard device credential / biometric on Android 11+; device credential on
  Android 9–10). Saving asks for the device lock first; unsealing is armed only after a verified
  confirmation. Older v1 seals still open (labelled as the old format in the UI) and are upgraded
  on the next device-lock unseal or save. A screen-lock change removes only the unusable saved
  passphrase (the wallet file is untouched); the passphrase itself can always be entered. A
  Keystore failure keeps the saved file.
- **Re-lock after system prompts.** Returning to the app from any system prompt it opened (SAF
  pickers, Keyguard confirmations, Settings, the notification-permission dialog, the Node
  screen's battery-optimisation prompt, the QR scanner's camera-permission dialog) requires the
  device credential again, unless a screen-lock confirmation just returned OK for that sensitive
  action. The locked state and pending-prompt markers survive rotation/relaunch. Leaving the app
  locks it; FLAG_SECURE is scoped to the locked state, one-time secret overlays and the
  background (Recents snapshot hidden on Android 13+), so the ordinary dashboard stays capturable.
- **Encrypted backup export/restore gates.** Export needs a passphrase of at least 12 characters
  (legacy 8-character backups still restore), the confirmed device credential, and — for a
  full-mode signing wallet — an unlocked wallet with a fresh passphrase confirmation, enforced in
  native Java code rather than page JavaScript. The archive no longer carries the dashboard/RPC
  tokens, the P2P identity, `run/voter.addr`, `run/app-lock.json` or `run/machine-id`. Restore is
  two-phase: the archive is validated before anything is stopped; services are quiesced under the
  watchdog lock; the restored journals, staking keystore and pairing are quarantined under
  `run/previous-device/restore-<stamp>/`; the installation stays signing-locked
  (`run/restore.pending.json`) until the owner confirms activation with the device credential.
  Fresh installation is checked strictly (fresh `install.json`, no wallet files, pristine unused
  voter identity, header-only vote journal).
- **Voting-journal carry-over (`patches/android-journal-safety.patch`).** A moved-aside
  `<journal>.old` is imported by a new installation's journal (records and floor, new random
  installation id, this device's host), so the history keeps protecting against double and
  surrounding votes across installations and registration periods for bond-tagged records. `.old`
  is read-only and a damaged, oversized or other-chain `.old` fails closed. The vote journal is
  bound to this installation's host id (`Z0_MACHINE_ID`); `voter.json` gains a never-aged
  `ever_issued` marker; the staking journal is written atomically with a restore barrier. Never
  roll back or copy a vote journal.
- **Kernel file-lock fallback (`patches/android-lock-fallbacks.patch`).** Wallet/voter/staking
  locks use the kernel `flock(2)` lock on the opened file descriptor on Android/Linux (released
  by the kernel on close, crash, SIGKILL or SIGTERM), replacing the old pid-file `.owner` sidecar
  (leftover `*.owner` files from 3.0.3 or older are ignored). A lock error is returned, never
  reported as acquired.
- **Fresh-authentication gates.** Moving value or exporting keys, showing the voter pairing code,
  changing voter pairing, starting the staking daemon and CLI `consolidate` require the
  passphrase to be re-confirmed within 120 s. Wrong in-memory confirmations are throttled
  (5 free tries, progressive delays, then a 300 s lockout persisted across restarts). `dry_run`
  previews are refused for commands without a CLI preview mode (so a "preview" can never run for
  real), and every `--dry-run` path is read-only on disk (`patches/upstream-wallet-dry-run-safety.patch`).
- **Pairing-code log privacy (`patches/android-log-privacy.patch`).** `z0d` no longer writes the
  voter pairing code to `logs/z0d.log` (`Z0_NO_PAIRING_CODE_LOG=1`; fingerprint only). Logs
  written by earlier versions are scrubbed in place by `NodeService` before `z0d` starts.
- **Sensitive outputs.** Backup, recovery phrase, view key and pairing-code outputs use
  **Copy securely** (`EXTRA_IS_SENSITIVE` on Android 13+, cleared after 45 s and when leaving the
  app where Android allows it); one-time outputs lose the generic Copy/Download buttons.
- **Loopback-only network security config.** Cleartext HTTP is allowed only to
  `127.0.0.1`/`localhost` via the manifest's network security config (F092).
- **Storage Saver storage-key ownership.** Storage Saver records a fingerprint of the storage
  keys it wrote (`run/saver.auto.json` v2) and never rewrites or restarts for a `data/z0d.json`
  edited outside it (archive, custom depth/cache, hand edit). An explicit confirmed ON / profile
  choice replaces an owner-managed configuration once; a corrupt `data/z0d.json` is reported as
  an error without being written.
- **Stake queue safety.** `z0-wallet stake` gains `--resume`, `--reconcile-existing` and
  `--resume-existing`; a new stake is refused while an unfinished stake queue exists unless
  `--resume` is passed, and an ambiguous resume is refused unless one of the resolution flags is
  passed (preview and real). The UI shows an **Unfinished stake** banner with resume controls.
- **Wallet sync status and honest refresh outcomes.** A kept sync error is shown as history with
  its age; "Wallet synced" appears only after a successful scan in this session; refresh toasts
  and cards only report what actually happened; a server-confirmed lock clears the live cache.
- **Updater flush-save patch (`patches/upstream-wallet-rpc-flush-save.patch`).** An explicit
  `refresh` RPC saves the wallet file unconditionally; `stop_rpc` waits for that answer.

## Synchronisation truth and watchdog reliability (WP2 C1/C2)

- **One synchronisation state** shared by the Rust dashboard, the Java service/native screen and
  the dashboard JavaScript: `offline`, `replaying`, `starting`, `paused`, `no_peers`, `stalled`,
  `unknown`, `catching_up`, `synced`. The Overview tile, hero, Node panel, wallet banner and
  `/classic` page now agree. A stalled node is labelled truthfully ("tip older than expected" vs
  "no progress"), a missing stall report shows "unknown", never "Synchronized"; a low-storage
  hold shows paused first.
- **Structured RPC reading.** A bounded pure-Java JSON reader (`NodeRpcJson`) replaces substring
  parsing of `getinfo` and `getstallreport` in the service; samples are cleared on
  failure/exit; `manager.state` is written atomically; stopping services writes a terminal
  stopped state and removes keeper files.
- **Keeper heartbeat and watchdog policy.** `run/keeper.heartbeat` proves the keeper loop is alive
  (the background card and dashboard report a stale heartbeat honestly). The watchdog limits
  automatic `z0d` respawns (5 per 10 min), signals a `z0d` pid at most once per start time,
  restarts a stalled node only when peers allow it, and logs a clear "still stopping … waiting,
  no second signal" line. The miner guard gets a cooldown, crash-restart budget, expected-stop
  pid set and a visible miner state ("Mining is enabled — paused (reason)"). **Miner
  parent-process watch (F090 follow-up, `patches/miner-parent-watch.patch` on `native/z0-Miner`;
  companion `patches/miner-parent-watch.md`):** `NodeService.spawn` sets
  `Z0_MINER_PARENT_WATCH=1` for `z0-miner` only (argv unchanged); the miner records its parent
  pid at startup and a 1 s `getppid()` watch thread ends the process with exit code 0, logging
  `parent process exited; miner stopping` to `logs/miner.log`, within ~1–2 s after the app
  process dies (crash / OOM) — a crashed service cannot leave the miner hashing without the
  thermal/battery/charging guards. Without the variable (manual / host runs) the miner is
  unchanged; force-stop remains the hard stop. The service loop
  survives unexpected exits with a generation-guarded restart, cleans stale `run/*.v3tmp` files,
  refreshes the heartbeat through migration waits and shows migration/blocked/unreachable panels
  with recovery actions.

## Storage Saver, statements cache and install origin (WP2 C3)

- **Storage Saver truth.** Replay detection from `logs/z0d.log` and fresh `manager.state`
  evidence; a running policy is never fabricated; restart requests are deferred while the node
  replays or a store-open is unconfirmed; prune log results are classified by the latest event;
  fractional rates/days are shown only for estimates and labelled measured vs projected; the
  hole-punch probe is tri-state and retries.
- **Statements cache (`patches/android-statements-cache.patch`).** `put()` only appends; a
  background "statements-compact" thread compacts every 10 s off the node lock; a startup
  compaction failure falls back to the unbounded index instead of exiting. Companion notes:
  `patches/android-statements-cache.md`.
- **Pruning safety (`patches/android-v3-storage.patch`, `android-v3-storage-tests.patch`).**
  `--epoch-roots` is refused unless archive mode; `epochs::produce_final` names the first pruned
  block; the compiled checkpoint constant is 53,000 and tied to the bundled
  `checkpoints/main.bin`; a new `tests/pruning_staking.rs` suite covers pruning with staking
  witnesses. The seven-day Storage Saver profile (20,160 blocks) is kept as the Storage Saver ON
  profile and as the retained setting of existing installations, while a fresh v3 installation
  auto-arms the one-day profile (2,880 blocks + 256 MiB cache) after its first sustained
  caught-up sync; the projected 96–97 % reduction in daily storage growth is preserved (measured
  results kept separate from projections in `docs/PRUNING.md`).
- **Install origin and migration.** Fresh vs upgrade origin is persisted (`run/install.json`,
  `run/migration-v3.json`); an in-place update rewrites a fresh entry to `fresh:false`; a restored
  installation's origin is read only from files the backup carried; leftover wallet/prover
  processes are stopped once before migration with a visible reason and recovery action if they
  do not stop.

## Updater version selection (WP2 C4)

- `z0-updater --app` selects the highest semantic version among all published (non-draft)
  releases instead of the first listed; equal versions tie-break by `published_at`; a release
  whose tag carries a pre-release suffix (for example `v4.0.0-rc1`) is treated as a pre-release
  even if GitHub does not flag it; stable installations are offered stable releases only; tags
  `vX.Y.Z`, `X.Y.Z` and `android-vX.Y.Z` are understood, date-like tags are rejected.
- If the installed version or every release tag cannot be read as a version, the card says
  **Cannot compare versions** (naming the tag and the installed version) instead of claiming the
  app is up to date; unreadable tags alongside valid ones are listed as ignored.

## Application functionality (WP3)

- **Mining.** One-shot want semantics: **Stop miner** clears `run/miner.want` and nothing restarts
  the miner by itself (charger, reboot, update, Stop all services, reopen). The active miner
  arguments are recorded (`run/miner.active.json`); saved configuration changes show "Restart to
  apply"; reward-address validation matches `z0-address` (canonical lowercase `z01…`, upper-case
  accepted, mixed refused); pool site must be `https://`; temperature limit clamped 30–45 °C;
  effective worker cap shown only when it applies; a Thermal Protection card shows the real
  guard state; hashrate is shown only while running with a fresh log line.
- **Navigation and accessibility.** Android Back is routed through the page (menu → dialog →
  wizard back → tab/sub-page → exit at top level); in-app Log out / classic links are handled
  in-app; the cookie is re-applied on resume; the wallet More menu no longer clips; wizard step 4
  updates its controls; semantic radio cards, aria labels, ≥ 40 px touch targets and WCAG AA text
  contrast in both themes; a missing icon is restored; stale version strings removed.
- **Staking display.** Bond statuses are classified precisely (Exitable / Exited / Unbond request
  submitted / Ejected / slashed states); an empty bond list is stored and shown ("No bonds yet");
  the new tenth patch `patches/upstream-wallet-claim-binding-pairing.patch` makes the staking
  daemon load the paired voter's keys at start / before every step and binds the first claim
  binding to the voter's weekly key.
- **Wallet status eye — Eclipse eye.** The decorative wallet eye in the Verified Holdings and
  Wallet cards is the illustrated Eclipse eye, drawn locally on a Canvas inside the same badge
  slot; the earlier SVG indicator is kept as the fallback when Canvas is unavailable. It opens
  only for the confirmed full spending unlock and stays closed when locked, disconnected,
  unknown or while restricted staking runs (attestation-only). A transition renders only while
  it runs (about 0.38 s opening, 0.26 s closing) and snaps for reduced motion / Reduce
  animations; no frames run while idle. Dark and Light themes, layouts, colours and the separate
  screen-reader label are unchanged; the eye is not clickable and has no wallet access.

## Update tooling, documentation and CI (WP4)

- **`scripts/update_android.sh`** (PC-side verified deploy, debuggable test-signed builds only):
  a non-debuggable release APK or installed app is refused up front (`run-as` is unavailable);
  `--build` selects the output by `Z0_RELEASE`, removes stale output and checks freshness;
  the wallet-busy guard reads `/proc/<pid>/cmdline` through `run-as` so the optional staking
  daemon no longer blocks a deploy while wallet jobs and provers still do, fails closed on an
  unreadable busy state unless `--force`, checks the `adb forward` result and falls back to
  `/api/status` on HTTP 404 from an older dashboard; post-install verification waits through a
  first replay while its logged percentage advances; a node stopped on purpose / low storage /
  user-stopped is verified without RPC and never started; `--graceful` restarts the node on every
  exit path; check mode reports an unreachable feed as a failed check (non-zero exit), never
  "Everything up to date"; `--help` prints its full header.
- **In-app update UX.** The install guard probes the tiny `GET /api/wallet/busy` endpoint (no
  node RPC, one retry, explicit "could not verify" wording, still fail-closed); an install-pending
  marker (`run/update.pending`) carries a random nonce echoed by the probe, so the guard's own
  marker never blocks the install while foreign markers, wallet jobs and signing/daemon actions
  are refused; a running staking daemon does not block but the banner and dialog warn that
  automatic attestations stop; Android's install result (cancelled/failed) is written to
  `run/app-update-install.json` and shown as a banner; a failed download re-enables Download; a
  verified download survives page reloads and is discarded only on authoritative evidence and
  cleaned up after install, cancel/failure or a source change; the verified-APK state is
  re-validated from disk; concurrent automatic/manual checks use unique temp files and stale
  source reports are dropped.
- **Secret-file sweep.** Wallet-job temporary secrets (view key, backup/recovery key, voter
  answer, pairing) live in `run/secrets/` (0700/0600) with pid-tagged names; stale files from dead
  processes or older than 24 h are swept at wallet start; live files are never touched.
- **Documentation.** New `docs/API.md` (complete HTTP route table and 28-method native bridge
  reference); ARCHITECTURE, INSTALLATION, SECURITY, RECOVERY, USER_GUIDE, TROUBLESHOOTING,
  ROADMAP, BUILD_GUIDE, FEATURE_INVENTORY, COMPATIBILITY_MATRIX and the READMEs reconciled with
  the code; native pins, ten-patch stack (plus the miner parent-watch patch) and v3 state files
  documented.
- **Screenshots and eye demonstration.** The published demo screens were refreshed from the
  v3.1.0 UI (Eclipse eye in the Verified Holdings and Wallet cards), and
  `docs/images/gabara/wallet-eye.gif` shows the real component opening and closing (17 frames
  captured from the shipped dashboard JavaScript over the closed → open → closed states).
- **CI.** `.github/workflows/ci.yml` adds JDK 17 setup, the update tooling tests, API smoke,
  update simulation, v2.2.0 compatibility, an extended shell syntax check and a UI self-test job
  (on `windows-latest` with Git Bash); `android-build.yml` runs `scripts/secret_scan.sh` over the
  built binaries and APK. These v3.1.0 steps/jobs have **not** yet run on a GitHub runner; only
  the v3.0.3 `host-tests` run (52732698100) is recorded.

## Upgrading from v3.0.3

- **Production-signed release (published 2027-01-01):** Settings → Updates →
  **Check for Updates** → **Download & verify update** → **Install update**, then confirm in the
  app and in Android's dialog; or `adb install -r GabaraZ0Node-v3.1.0-release.apk` over the
  official v3.0.3. Same production signing key as v3.0.3 (and 3.0.2, 3.0.1, 3.0.0, 2.2.0),
  versionCode 34 > 33, so Android installs it in place. Wallet file, voter key and voting
  journal, staking keystore, chain data, settings, Storage Saver state and dashboard token are
  kept. The embedded core is unchanged (Z0 v3.0.1, `gdb20455`), so the update does not bundle a
  new core and triggers no new first-replay; the v3 migration is already complete on 3.0.3.
- **Automatic attestations:** a running staking daemon does not block the install, but the
  install stops it; after the update unlock the wallet and start the staking daemon again.
- **Signing identities do not mix:** a test-signed build
  cannot install over the production-signed app and vice versa
  (`INSTALL_FAILED_UPDATE_INCOMPATIBLE`), and the in-app updater refuses differently signed APKs.
  Moving between a test-signed build and the production release requires
  Settings → Backup & recovery → Export app backup → uninstall → install → Restore app backup.
- **Before updating:** export a backup and keep it off the device; read
  [RECOVERY.md](RECOVERY.md). **After updating:** Settings → Advanced should show app
  `3.1.0 (34)` and embedded core `3.0.1 (gdb20455)`; the node runs at the same height; the
  wallet balance and vote journal are intact.

## Backups and recovery notes

- Export uses the stricter v3.1.0 gates above and leaves device-specific credentials out of the
  archive. Keep the passphrase (12+ characters) and the backup file safe; the recovery phrase and
  passphrase are never stored in plaintext or logged.
- Restore is offered on a fresh installation only, quarantines restored journals/staking
  keystore/pairing under `run/previous-device/restore-<stamp>/`, and stays signing-locked until
  you confirm activation with the device credential. Only then are the previous vote journals
  carried to `votes.old` / `z0-wallet.votes.old` for the new journals to import. A restored
  installation cannot sign until recovery is verified.
- Never roll back or delete a voting journal; never copy `data/voter` to a second signer; never
  run the same voting keys on two machines (slashing risk). Details: [RECOVERY.md](RECOVERY.md),
  [SECURITY.md](SECURITY.md), [MIGRATION_V3.md](MIGRATION_V3.md).

## Release status and deliverables

- **Published release:** app 3.1.0 (versionCode 34), production-signed with the official production
  key (the same key as v3.0.3; certificate SHA-256
  `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`), non-debuggable, published
  2027-01-01 as GitHub release `v3.1.0` (Latest) with `GabaraZ0Node-v3.1.0-release.apk`,
  `GabaraZ0Node-v3.1.0-release.apk.sha256`, `GabaraZ0Node-v3.1.0-source.zip`,
  `GabaraZ0Node-v3.1.0-source.zip.sha256` and `SHA256SUMS`.
- **Test-signed candidate:** a separate build with an isolated test key (the same test key as the
  v3.0.3 upgrade baseline) is kept with the local deliverables for testing only — never publish
  it or install it over a production build; it cannot update a production installation.
- **Build record:** see the “Reproducible build” section of [BUILD_GUIDE.md](BUILD_GUIDE.md) for
  the exact commands, toolchain versions and the ten-patch list (plus the miner patch) with line
  counts and SHA-256. The per-build record (commit, toolchain, commands, output SHA-256s, badging
  and signer output) is kept with the local deliverables, not in the repository.
## Validation status

Executed on the Windows build host and, for the Unix-only tests, on Linux (WSL2 Ubuntu 26.04,
Docker `rust:1.96`, x86_64; fictitious fixtures, synthetic wallets, no device):

- Dashboard Rust tests 131 passed on Windows; 135 passed on Linux (Docker `rust:1.96`, x86_64,
  2027-01-01) — the 4 `cfg(unix)` wallet tests (the shell-stub daemon cancellation and CLI argv
  tests) compiled and ran there. Updater Rust 13. The `stop_rpc_waits_for_refresh_answer_before_sigterm` test (F130) and the
  `daemon_start_window_refuses_rpc_cmd_and_unlock_without_a_child` busy-window test (F073/F128)
  now run on Windows.
- Host Java helper tests 367 + 63 + 126 + 102 + 97 + 204 + 30 + 41 + 45 (WP1–WP4 helpers, the
  install-guard test and the F024 reassessment cases), all passing.
- Phase 1 miner patch (F090): the patched `native/z0-Miner` copy builds and tests on the host
  (CPU-only: 32 lib tests, 7 of them new `parent_watch` unit tests incl. the Windows
  parent-handle test, plus 5 integration tests on Windows — 1 ignored helper process — incl.
  the real runtime tests that force-kill a supervisor process and assert the real miner exits
  within 5 s with the watch enabled and keeps running without it; the Unix `sh`-stub
  clean-exit integration test is Unix-only and was not run on the Windows host) and
  cross-compiles for `aarch64-linux-android` (the Windows-only code is not compiled into the
  Android binary); the ten-patch `native/z0` stack is unchanged.
- Android hardening source-contract checks 1472 (1454 + 18 Eclipse-eye pins); API smoke 392; UI self-test 547/547; update
  simulation 97; `test_update_android.sh` 217; update-health 20; v2.2.0 updater compatibility 44;
  `bash -n` over the shell scripts.
- Native tests on a clean copy of `native/z0` with the ten patches (`run_native_tests.sh`):
  z0-wallet and z0d bin tests plus the `rpc_refresh_save` target on the Windows host (232 passed);
  on Linux (Docker `rust:1.96`, x86_64, 2027-01-01) the same script ran the `cfg(unix)` flock and
  CLI tests: **272 passed, 0 failed** (z0-wallet lib 207, os_lock 13, rpc_refresh_save 2,
  stake_history 14, stake_journal 9, stake_signer 12, vote_duty 8, z0d 7) — the Linux runtime
  verification that closes F119–F126.
- F024 re-assessment (2027-01-01): F024 stays Partially fixed; new regression tests pin the exact
  3.0.x hit-install files and the later-3.0.x/restore nuances (dashboard Rust 131 Windows / 135
  Linux; `AssetSyncTest` 126 checks).
- Privacy scan: default scan 93 checks / 0 hits; full scan with the private terms file, binaries
  and APK in a clean clone reports 108 checks / 0 hits. (Run over a working tree that still holds
  git-ignored local build outputs — `dashboard/target`, `native/z0/target`, build logs — the
  terms scan matches the private terms in those debug paths: 108 checks / 1 working-tree hit;
  0 hits on tracked files, history, binaries or APK.)

**Signed builds.** The **production-signed release APK** `GabaraZ0Node-v3.1.0-release.apk`
(non-debuggable, versionCode 34, signed with the production key, certificate SHA-256
`12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`, SHA-256 `216d1ae1e35d99ad78719b9f2e4411ffe15f01ab02b8dbd9a7279e4a2bea43bc`,
`48685778` bytes) was built at the canonical checkout path from the final code state (the
release commit changes only markdown documentation, which is not packaged in the APK). A
**test-signed release-candidate APK** was built with the isolated test key of the v3.0.3
upgrade baseline for staging and device-testing only (never to be published or installed over a
production build). Two clean rebuilds of the final source at the same canonical path produced
9/9 byte-identical ARM64 binaries (including `pa2-prover` and `sa2-prover`) and 139/139
identical APK entries (including `META-INF`); the APK file bytes differ only in the ZIP entry
timestamps of `classes.dex` and `META-INF/*` (set at build/sign time) and the resulting
signatures, so the recorded APK SHA-256 identifies the recorded build artifact. The build
record (commit, toolchain, commands, binary and APK SHA-256s, `aapt2 dump badging` and
`apksigner verify --print-certs` output) is kept with the local deliverables, not in the
repository. The release APK reports package `com.gabara.z0node`, versionCode 34, versionName 3.1.0,
minSdkVersion 28, targetSdkVersion 28 and no `application-debuggable`.

**Not executed here (recorded honestly):**

- **Device / emulator acceptance** — no Android emulator or system image is available on the build
  host and the owner's live tablet was not touched. All Android runtime paths changed in v3.1.0
  (device-lock screen and Keyguard prompt ordering, Keystore v2 saved-passphrase key on Android
  9–16, FLAG_SECURE/Recents behaviour, SAF backup/restore pickers, the real in-app update
  install flow, real sync/network interruption, mining controls, storage/CPU measurements) are
  covered by compile checks, host tests, the stubbed-bridge UI self-test and static contracts
  only. Device acceptance remains for the owner after publication ([COMPATIBILITY_MATRIX.md](COMPATIBILITY_MATRIX.md)).
- **GitHub Actions** — the v3.1.0 `ci.yml` steps/jobs and `android-build.yml` have not been
  executed on a GitHub runner (YAML checked by inspection only).

## Known limitations and residual risks

- A vendor ROM that delivers the Keyguard result after `onResume` can cause an extra device-lock
  prompt, never a missing lock.
- The Keystore v2 saved-passphrase key is time-bound (30 s after a device-credential
  confirmation), not auth-per-use; within that window code running in the same app UID can use
  it. Hardware binding and API 28–29 behaviour depend on the device.
- The vote-journal `.old` carry-over matches bond-tagged records across installations and
  registration periods; legacy untagged records contribute only their floor across devices.
- A tiny window remains between a wallet command's own update-pending check and the native
  marker write; the marker is written before the session copy and the busy state is re-checked
  after it and immediately before commit, refusing the install if a job became busy.
- A fresh 3.0.x install already hit by the earlier Storage Saver issue keeps the legacy stock
  configuration until the owner picks a profile explicitly (the 3.1.0 migration still proves
  its fresh origin from `run/install.json` and leaves `data/z0d.json` untouched; the existing
  legacy-stock keys are not auto-replaced because the same keys and 3.0.x saver state can
  also come from an owner hand-edit on a fresh 3.0.x install).
- `z0-miner` stops itself within ~1–2 s after the app process dies (parent-process watch,
  `patches/miner-parent-watch.patch`); the Android runtime behaviour has not been exercised on
  a device yet (WP5 acceptance), and a miner started outside the app (manual runs without
  `Z0_MINER_PARENT_WATCH=1`) is not watched.
- Updater selections made by older in-field updaters keep their old behaviour until this release
  is installed.
- Proof pruning is irreversible; storage figures that are not measured are labelled projections
  (seven-day profile projected 96–97 % reduction in daily blockchain storage growth; measured
  results are reported separately in [PRUNING.md](PRUNING.md)).
- targetSdk stays 28 by decision D3; raising it is a separate, compatibility-tested change.
