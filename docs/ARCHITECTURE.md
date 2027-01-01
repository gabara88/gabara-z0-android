# Architecture

> **v3.2.0 note (production-signed release candidate, awaiting publication approval):** `native/z0` is now official Z0 v3.0.2 (commit `634501b`; Z0 v3.0.1 `db20455` in app 3.0.3–3.1.0, Z0 v3.0.0 `0647314` in 3.0.0–3.0.2; `Z0D_GIT_DESCRIBE=g634501b`); the compiled assume-valid checkpoint is 56,400 blocks. `android-journal-safety.patch` (eighth of eleven) now also carries the read-only `vote-journal-status` probe and the guided, history-preserving `vote-journal-migrate` helper (`crates/z0-wallet/src/vote_recovery.rs`); the dashboard adds `vote_journal.rs`, `wallet.vote_journal` / `voter.vote_journal`, `signing_eligibility`, `finality.params`, `backup.last` (`run/backup.last.json`) and `POST /api/wallet/vote-journal/{status,prepare,recover}`; the bridge adds `recoverVoteJournal(kind, expectDigest)` and `preflightVoteJournal(kind)` (30 methods at the private hotfix; the Phase 1 `watchEnrol(fallbackSeconds)` and `watchRevoke()` bring the completion candidate to 32 methods).
>
> **v3.0.3 note:** `native/z0` is Z0 v3.0.1 (commit `db20455`; Z0 v3.0.0 `0647314` in app 3.0.0–3.0.2); Android storage changes live in `patches/android-v3-storage.patch`, `android-statements-cache.patch` and (tests only) `android-v3-storage-tests.patch`; the eleven-patch stack applied to `native/z0` (plus `patches/miner-parent-watch.patch` applied to `native/z0-Miner`) is listed under [Build and patches](#build-and-patches) and `Z0D_GIT_DESCRIBE=gdb20455` embeds the core version. `NodeService` runs the resumable, hash-verified asset/config migration (`AssetSync`, `run/migration-v3.json`) before starting the node, reads `z0d: loading blocks N%` for replay progress (`ReplayLog`) and suppresses RPC/stall restarts during a healthy replay; the network bundle ships `network-manifest.txt` (114 files) and `network-legacy.txt` (90 files of the 2.2.0 bundle).
>
> **v3.1.0 remediation note:** the native bridge surface (28 `@JavascriptInterface` methods of `window.Z0Native`) and the complete dashboard HTTP route inventory are documented in `docs/API.md` ([API.md](API.md)); the manifest keeps `minSdkVersion 28` / `targetSdkVersion 28` (decision D3 — see [Android SDK levels](#android-sdk-levels--targetsdk-28-decision-d3-f117) and [COMPATIBILITY_MATRIX.md](COMPATIBILITY_MATRIX.md)).

Gabara Z0 Node is an Android app that supervises the official Z0 node software (built from the
pristine upstream snapshots with the patches listed below) plus this project's dashboard and
updater. Everything runs as the app's own Linux user (uid of
`com.gabara.z0node`) from the app's private storage; no root is needed.

```text
┌──────────────────────────── Android app process (com.gabara.z0node) ───────────────────────────┐
│  MainActivity (native Node screen: node/sync/storage/battery cards; not the launcher)          │
│  DashboardActivity (LAUNCHER: WebView → http://127.0.0.1:8080, cookie in-process, loopback)    │
│    └─ window.Z0Native bridge → WalletVault (Android Keystore) · QrScanActivity (ZXing camera)  │
│  BootReceiver (BOOT_COMPLETED, QUICKBOOT_POWERON, MY_PACKAGE_REPLACED → start service)         │
│  WatchdogReceiver (AlarmManager every 15 min → re-arm service)                                 │
│  NodeService  (foreground service, START_STICKY, partial wake lock + high-perf Wi-Fi lock)     │
│    └─ watchdog loop, every 2 s:                                                                │
│        run/ctl (start|stop|restart|miner-start|miner-stop|miner-restart) · kill duplicates     │
│        start missing z0d / dashboard / (optional) z0-miner with thermal/battery/charge guards  │
│        every 10 s: RPC getinfo/getstallreport → single-SIGTERM stop (peer-gated stall restart) │
│        every 30 s: thermal / battery / free space / CPU / uptimes → run/manager.state          │
│        storage tiers 30/20/10/5 GiB · graceful stop < 5 GiB · resume ≥ 8 GiB                   │
│        log rotation · z0-updater every 6 h · notification                                      │
│    └─ spawns:  bin/z0d  ──spawns──▶  bin/z0-voter (re-spawned if it dies)                      │
│                bin/z0-dashboard --base files/z0 --listen 127.0.0.1:8080                        │
│                  ├─ while unlocked: bin/z0-wallet-rpc --listen 127.0.0.1:9940 (+ pa2-prover)   │
│                  ├─ CLI jobs: bin/z0-wallet ... (create/restore/send/stake/bonds/…) (+provers) │
│                  └─ on request: bin/z0-wallet ... staking-daemon                               │
│                bin/z0-updater --out run/updates.json --installed data/installed-releases.json  │
│                bin/z0-miner ... (only when run/miner.want exists and guards allow)             │
└────────────────────────────────────────────────────────────────────────────────────────────────┘
```

## Components

| Component | Source | Role |
|---|---|---|
| `z0d` | `native/z0` (Z0 v3.0.2, commit `634501b`; v3.0.1 `db20455` up to app 3.1.0) + `patches/android-lock-fallbacks.patch` + `patches/android-v3-storage.patch` + `patches/android-statements-cache.patch` + `patches/android-v3-storage-tests.patch` + `patches/android-log-privacy.patch` | official node (z0 v3.0.1, patched): Android hole-punch pruning with probe gate and released-byte counting, legacy config keys, epoch-roots archive-only refusal, bounded statements cache with background compaction (non-fatal startup); P2P `0.0.0.0:9931`, JSON-RPC `127.0.0.1:9930` with bearer token `data/rpc-token`, chain store in `data/`; starts and re-spawns `z0-voter` (loopback endpoint by default) |
| `z0-voter` | `native/z0` (z0-wallet crate) + `patches/android-lock-fallbacks.patch` + `patches/android-journal-safety.patch` | finality voter daemon: `data/voter/voter.key` (0600), vote journal `data/voter/votes` with lock file `votes.lock` (`flock(2)`, kernel-released; no owner file) bound to this installation's `run/machine-id` via `Z0_MACHINE_ID`, `voter.json` with the never-aged `ever_issued` marker, watcher over `z0d.log` |
| `z0-dashboard` | `dashboard/src/` (`main.rs`, `wallet.rs`, `insights.rs`, `ui.html`, `ui.js`, `ui.css`, `ui_icons.svg`, `gabara-wallet-eye.js`, `ui_logo.jpg`; Rust std + `qrcodegen = 1.8.0`) | loopback HTTP server: login (token cookie), `GET /api/status`, `POST /api/control`, v7 UI at `/` (legacy v5 at `/classic`), wallet/staking/voting/rewards/mining endpoints; wallet bridge (`wallet.rs`) orchestrates official `z0-wallet` / `z0-wallet-rpc` / staking daemon; appends one full status JSON line per minute to `logs/soak.jsonl`; storage monitor |
| `z0-wallet`, `z0-wallet-rpc` | `native/z0` (z0-wallet crate) + `patches/android-lock-fallbacks.patch` + `patches/upstream-wallet-rpc-owner-binder.patch` + `patches/upstream-wallet-dry-run-safety.patch` + `patches/upstream-wallet-rpc-flush-save.patch` + `patches/android-journal-safety.patch` + `patches/upstream-wallet-claim-binding-pairing.patch` + `patches/upstream-wallet-stake-json.patch` | official wallet CLI and hot-wallet JSON-RPC (loopback `127.0.0.1:9940`, token in `run/wallet-rpc-token`), spawned by the dashboard only while the wallet is unlocked; `z0-wallet-rpc` gets PA2 keys/prover when the node offers a payment-air suite; the staking journal (`z0-wallet.json.stakesign`) is created with its restore barrier in one fsynced write and a barrier-less journal gets a barrier on reopen |
| `z0-miner` | `native/z0-Miner` (CPU build) + `patches/miner-parent-watch.patch` | optional pool miner (`z0-pool/1`), started by `NodeService` only when `run/miner.want` + `run/miner.json` exist and thermal/battery/charging guards allow; off by default. `NodeService.spawn` sets `Z0_MINER_PARENT_WATCH=1` (for `z0-miner` only; argv unchanged): the miner records its parent pid at startup and stops itself (exit code 0, `parent process exited; miner stopping`) within ~1–2 s after the app process dies (crash / OOM); without the variable unchanged (companion `patches/miner-parent-watch.md`) |
| `pa2-prover`, `sa2-prover` | `native/z0/circuits/*/pqzk` | payment/stake proving binaries used by `z0-wallet`/`z0-wallet-rpc` (`Z0_PA2_PROVER`/`Z0_SA2_PROVER`, prover slot `run/prover.slot`) |
| `z0-updater` | `dashboard/updater/` | checks GitHub release Atom feeds for z0 / z0-Miner / z0-Wallet every 6 h → `run/updates.json`; `--app` reads the Gabara app releases from `run/app-update-source.txt` (a missing file means the default repository `gabara88/gabara-z0-android`; an empty file means cleared) → `run/app-updates.json`, run every 12 h by `NodeService`; `--app` selects the highest semantic version among non-draft releases (`vX.Y.Z` / `X.Y.Z` / `android-vX.Y.Z` tags; at least a `major.minor` core, date-like tags rejected), treats a release as a pre-release when GitHub marks it pre-release or its tag has a pre-release suffix, offers stable releases for stable installs (only pre-releases newer → `prerelease_only`, never offered), lists unreadable tags in `ignored_tags` (valid tags are still compared and reported), and reports `update_available: null` with `version_error` (never "up to date") when the installed version is unreadable or no non-draft release tag parses |
| `NodeService` | `app/src/.../NodeService.java` | foreground service and supervisor (see above); owns storage protection, telemetry, asset extraction, log rotation, control file handling |
| `BootReceiver` | `app/src/.../BootReceiver.java` | starts the service on boot and after an app update |
| `WatchdogReceiver` | `app/src/.../WatchdogReceiver.java` | periodic re-arm alarm |
| `MainActivity` | `app/src/.../MainActivity.java` | native Node screen (the dashboard sidebar entry "Node screen", below System; on phones System → Services → Open node screen): dark cards for node status, synchronisation, storage (with Storage Saver status), battery temperature and background operation; buttons Open control panel / Start node service / Stop all services / Reload control panel; collapsed Advanced section (device, ABIs, PIDs, RPC, loopback URL, hidden-token note, `adb forward`, log paths); reads `run/manager.state` and `run/storage-saver.json`; never shows the dashboard token |
| `DashboardActivity` | `app/src/.../DashboardActivity.java` | in-app WebView control panel: sets `z0dash` cookie from `run/dashboard-token`, loopback-only navigation (foreign URLs are never loaded; `window.Z0Native` is injected only into the loopback page at `http://127.0.0.1:8080`; the 18 void bridge methods report through `evaluateJavascript` into `window.z0NativeCb(op, ok, data)`, while the 10 boolean/String-returning methods — `secureStoreAvailable`, `hasSealed`, `sealedFormat`, `deviceSecure`, `scannerAvailable`, `permissionStatus`, `appUpdateSupported`, `appUpdatePending`, `discardAppUpdate` and `isFreshForRestore` — return their value synchronously to the page); the 32-method `window.Z0Native` bridge — `secureStoreAvailable`, `sealedFormat`, `hasSealed`, `deviceSecure`, `scannerAvailable`, `sealPassphrase`, `unsealPassphrase`, `forgetPassphrase`, `scanQr`, `recoverAccess`, `recoverToken`, `permissionStatus`, `requestNotifications`, `requestBatteryExemption`, `openSecuritySettings`, `stopAllServices`, `appUpdateSupported`, `openNodeScreen`, `downloadAppUpdate`, `installAppUpdate`, `appUpdatePending` (WP4 F100), `discardAppUpdate` (WP4 F100), `isFreshForRestore`, `exportAppBackup`, `importAppBackup`, `copySensitive`, `setSensitiveScreen`, `activateRestoredSigning`, `recoverVoteJournal`, `preflightVoteJournal`, `watchEnrol`, `watchRevoke` (the exact list is in [API.md](API.md#native-bridge-windowz0native); `secureStoreAvailable`, `appUpdateSupported` and `isFreshForRestore` are not called by any shipped page and are kept as compatibility helpers; the full list is pinned by the hardening contract); device-lock screen (screen off / device lock / leaving the app from the dashboard, the Node screen or the QR scanner; R1: returning from any app-launched system prompt — SAF picker, Keyguard confirmation, Settings, notification permission dialog, the Node screen's battery-optimisation prompt, the QR scanner's camera permission dialog (both report back through `notePromptReauth()`) — re-locks through `RelockPolicy.shouldLockAfterPrompt` unless a Keyguard confirmation just returned RESULT_OK (result delivered before onResume; a ROM delivering it later causes an extra prompt only); the app's own Node screen and QR scanner return without an extra lock; the locked state and the pending-prompt marker (`prompt_pending`) are persisted across an activity relaunch or process restart; recorded even before the WebView exists), scoped `FLAG_SECURE` while locked, while a one-time secret overlay is on screen (`setSensitiveScreen`) or while in the background (`backgroundSecure` set in `onPause`/`onStop` before the super call, R5), Recents snapshot also disabled on API 33+, single-use unseal arming after a verified Keyguard result, `REQ_SEAL` Keyguard prompt before sealing the passphrase |
| `WalletVault` | `app/src/.../WalletVault.java` | optional Android Keystore AES-256-GCM sealing of the passphrase (`run/wallet.sealed`): new `v2:` seals use the auth-bound time-bound Keystore key `z0-wallet-unlock-v2` (usable 30 s after a device-credential confirmation; API 30+ `setUserAuthenticationParameters(30, AUTH_DEVICE_CREDENTIAL \| AUTH_BIOMETRIC_STRONG)`, API 28–29 `setUserAuthenticationValidityDurationSeconds(30)`), legacy `v1:` seals with the non-auth-bound key `z0-wallet-unlock-v1` still open, are labelled as the old format (the bridge exposes `sealedFormat()`) and are upgraded to v2 on the next device-lock unseal or save (a failed migration keeps the v1 file and still returns the passphrase; a screen-lock change does not invalidate v1); a screen-lock change deletes only the unusable v2 sealed file and v2 alias and asks the owner to re-save, a transient Keystore error while unsealing keeps the saved file, and an unusable v2 alias is regenerated on the next save; the app also enforces `armUnseal()` only after RESULT_OK (single-use; `disarmUnseal()` on exit); forget deletes the file and both aliases (`VaultPolicy` holds the pure-Java format/alias rules used by `WalletVault`) |
| `QrScanActivity` | `app/src/.../QrScanActivity.java` | optional camera QR scanner (platform camera NV21 preview + ZXing core 3.5.3 on a background thread), runtime CAMERA permission; when the camera permission dialog actually paused the scanner it reports back through `DashboardActivity.notePromptReauth()` so the dashboard re-locks on return (R1) |

## Data layout (app-private `files/z0/`, i.e. `/data/user/0/com.gabara.z0node/files/z0`)

```text
bin/     z0d z0-voter z0-dashboard z0-updater z0-wallet z0-wallet-rpc z0-miner pa2-prover sa2-prover
         (extracted from APK assets when the APK's lastUpdateTime changes, tracked in run/assets.stamp)
data/    blocks.z0 blocks.z0.statements blocks.z0.prune checkpoint.z0
         genesis.json peers.txt p2p-identity rpc-token installed-releases.json
         z0d.json (optional operator config; Storage Saver/retention profiles write prune keys here)
         network-superseded-v2/ (WP2 C3/F146: the legacy app-managed network files moved aside when
          the v3.0.0 network bundle replaced them; not deleted)
         voter/{voter.key, voter.json, votes, votes.lock} (restored journals: votes.old)
         wallet/ (absent in voting-only mode; z0-wallet.json, optional .voter pairing file, export/)
         verifier-cache/ epoch-roots/ payment-suites/ stake-suites/ witness/ archive/
         (genesis.json, payment-suites/, stake-suites/, epoch-roots/ are extracted from the APK
          network bundle only where missing)
logs/    z0d.log service.log dashboard.log updater.log miner.log (trimmed in place when large)
         wallet-rpc.log wallet-daemon.log soak.jsonl (+ soak.jsonl.1 at 5 MB)
         history.jsonl (+ .1) — minute telemetry samples (seeded from soak.jsonl, 2 MB rotation)
run/     dashboard-token dashboard-sessions.json (remembered browser sessions, hashes only)
         manager.state keeper.pid keeper.heartbeat app-version assets.stamp updates.json app-updates.json
         app-update-source.txt app-update-auto app-update-install.json (WP4 F144: last
          UpdateInstallReceiver outcome: status, status_name, message, ok, text, at)
         update.pending (WP4 F147: APK handed to PackageInstaller, confirmation open — new wallet
          jobs / daemon start / signing RPC are refused until the result or the new service start)
         app-lock.json perf.json storage.history storage.stat storage.alloc.history storage.warn volumes.txt
         [v3.0.0 migration (NodeService/AssetSync): migration-v3.json ({"complete":bool,"code":…,
          "fresh":bool,"origin":…}), core-version (installed embedded core, e.g. 3.0.2 (g634501b)),
          replay-pending.json (first-replay-after-update marker, consumed when the replay opens the
          store), z0d.json.before-v3 (pre-migration copy of the operator config), previous-device/]
         [ctl, stopped, user-stopped, low_storage.flag, voter.addr, wallet.mode, wallet.lock_minutes,
          wallet-rpc-token, wallet.sealed, prover.slot, miner.json (saved config), miner.want
          (one-shot enabled request), miner.active.json (argv of the running miner, WP3 F005),
          onboarding.json, machine-id]
         [wallet: wallet.want, wallet.sync.json, wallet.opstats, walletjob, job.done,
          job-p<pid>-<id>.out|.err (live progress of a non-sensitive job, WP4 F068)]
         [wallet job secrets (WP4 F068): run/secrets/ (0700 dir) holds 0600, pid-tagged temporary
          files viewkey-*-p<pid>.txt, restore-*-p<pid>.json/.key, voter-answer-*-p<pid>.txt,
          voter-pairing-*-p<pid>.txt; swept at WalletMon::new when the owning pid is gone or the
          file is older than 24 h; job-*.out|.err older than 24 h are swept too]
         [v2.2: wallet.bonds.json (cached bonds output), wallet.last-backup, addressbook.json]
         [rc11: install.json (fresh vs existing install plus origin), saver.auto.json (Storage Saver
          decision state), storage-saver.json (compact copy for the native screen)]
```

`run/keeper.heartbeat` (`"<epoch_secs> <pid>\n"`, rewritten atomically by `NodeService` every 2 s
tick) is the keeper liveness signal: `keeper_alive` is true iff the heartbeat is at most 10 s old
(D3). `run/keeper.pid` stays as diagnostics only (a desktop fallback probe when no heartbeat file
exists; never consulted on Android). Both files are deleted by `deleteKeeperFiles()` on
`ACTION_STOP`, ctl `stop-all` and `onDestroy`.

`z0d.json` (operator configuration, read by `z0d` from the data directory) is optional. Since
v3.0.0 there are three retention profiles (see [PRUNING.md](PRUNING.md) and
[MIGRATION_V3.md](MIGRATION_V3.md)):

- **one-day** (`prune_depth` 2880, `prune_without_finality` true, `statements_cache_mb` 256) —
  the upstream z0 3.0.0 default depth; a **fresh installation** arms it automatically (auto mode)
  after the first caught-up sync, and `POST /api/storage/profile {"profile":"one-day"}` selects
  it explicitly;
- **seven-day / Storage Saver ON** (`prune_depth` 20160, `prune_without_finality` true,
  `statements_cache_mb` 256) — the Gabara Storage Saver profile written when the switch is turned
  ON (or `POST /api/storage/profile {"profile":"seven-day"}`);
- **stock / Storage Saver OFF** (`prune_depth` 40320, `prune_without_finality` false, no
  `statements_cache_mb`, i.e. an unbounded statements cache, proofs pruned only below the
  assume-valid checkpoint) — the z0 2.2.0 stock retention; switching Storage Saver OFF
  (`saver_z0d_set_legacy_stock`) writes this stock retention profile instead of removing the
  keys, and `POST /api/storage/profile {"profile":"stock"}` selects it explicitly. An `archive` setting in
  the operator's file is respected (a custom/archive configuration is never overwritten by the
  automatic path).

Earlier custom values of those keys are intentionally replaced when a profile is chosen; all
other `z0d.json` keys are preserved. `run/storage.sim-mb` is an acceptance-test-only hook (see
[USER_GUIDE.md](USER_GUIDE.md#storage-simulation-test-hook)).

## Supervision and recovery

- **Start order**: service starts `z0d` and `z0-dashboard` independently; `z0d` starts `z0-voter`
  and re-spawns it when it exits (2 s pause if it ran ≥ 60 s, otherwise 30 s).
- **Watchdog**: restarts missing processes, kills duplicate
  `z0d` / `z0-voter` / `z0-dashboard` / `z0-miner` processes keeping the oldest process by
  start time (never one younger than 5 s), restarts
  `z0d` if RPC has not answered for ~3 min while the process exists, or if the height has not
  moved for 15 min while the network is up **with a peer**: the restart needs outbound ≥ 1,
  or outbound unknown and at least one peer in total (otherwise — 0 outbound, or outbound
  unknown and no peers at all — the throttled log `STALL: height … waiting for peers` is
  written and the 15-min clock is reset; the log names peers and height). **WP2 C2:** every
  z0d stop (stall, RPC-unreachable, ctl stop/restart, low storage) goes through
  `gracefulStopZ0d` / `WatchdogPolicy.requestStop(pid, starttime)`: a z0d process (pid +
  `/proc/<pid>/stat` starttime, so a recycled pid is never mistaken for it) receives **a single
  SIGTERM** (a second signal would exit at once and risk a half-written store); `tick()`
  services the stopping state once per tick wherever the stop came from, so a process still
  stopping is logged every 5 min (`z0d pid N still stopping … s after SIGTERM (reason) —
  waiting, no second signal`, `WatchdogPolicy.takeWaitLog`, shared with `gracefulStopZ0d`).
  Automatic z0d restarts are limited to **5 automatic restarts per 10 min** with no
  clear shortcut (the old `n % 30` clear is gone); the initial start, a manual Start/Restart
  (ctl) and the low-storage resume consume no budget and are not counted; `restarts_z0d` is the
  monotonic **watchdog restart count since service start** (manager.state, status and UI labels
  say "since service start"; it resets only when a new Service instance starts). A rate-limited
  z0d logs once on entering the limit (`z0d restart rate limit reached (5 automatic restarts in
  10 min) — waiting N s; …`) and once when it clears; the start log keeps the `started z0d`
  substring (`started z0d (AUTO|INITIAL|MANUAL|RESUME)`). The dashboard's own restart path
  (`z0-dashboard` rate list) is unchanged.
- **Service start/stop state machine (WP2 C2, F085)**: `loopLock` + `stopped` + the `loop`
  reference + the `startGen` generation counter. `onStartCommand` (ACTION_START) bumps
  `startGen`, sets `stopped = false` and starts `runLoopEntry` only when no loop is alive;
  `runLoopEntry`'s `finally` clears the reference and restarts the loop while `!stopped`
  (after 2 s for an abnormal exit) unless the loop parked terminally on an unsupported CPU
  architecture (`loopTerminal`): that branch keeps the thread parked until stopped, writes the
  keeper heartbeat every 2 s and the `unsupported_arch` `manager.state` every 30 s instead of
  returning into an endless restart; a later ACTION_START clears `loopTerminal` unconditionally
  under `loopLock` before the loop-liveness branch, so an exiting parked loop restarts a fresh
  one in its `finally` and a running one simply keeps parking. The 15-min
  alarm start is tagged `EXTRA_ALARM`; a racing alarm or `START_STICKY` restart never clears
  `run/user-stopped` and stops itself (it cannot cancel "Stop all services"). `ACTION_STOP`
  and ctl `stop-all` capture `startGen` synchronously under `loopLock`; the teardown
  (`killAll`, terminal state, keeper-file deletion, `stopForeground`/`stopSelf`) re-checks
  `stopped && gen == startGen` once it holds `SUPERVISE_LOCK`, after `killAll` and in the
  `finally`; the worker's final check and `stopForeground(true)`/`stopSelf(startId)` are
  posted to the main looper (serialized with `onStartCommand`) and `stopSelf(startId)` only
  stops the worker's own start, so an ACTION_START that arrives while the worker waits or
  right after its last check is never undone. ctl `stop-all` snapshots `startGen` and sets
  `stopped` before any side effect: it writes `run/user-stopped`, cancels the watchdog alarm
  and runs `killAll` only while still stopped with the same generation, and its main-looper
  runnable either stops the service or, when a newer ACTION_START won, removes the marker
  and re-arms the alarm (a running service is never left marked user-stopped).
  `writeKeeperHeartbeat()` and `deleteKeeperFiles()` are both serialized under `loopLock` and
  the writer checks `stopped` inside the lock, so no heartbeat can be re-created after the
  keeper files are deleted. `tick()` re-checks `stopped` before every spawn (the `z0d`,
  `z0-dashboard`, `z0-updater` and app-updater sites, and `tickMiner()`/`startMiner()` for
  `z0-miner`, which also returns at entry when stopped). Opening the app
  (`MainActivity` / `DashboardActivity` `maybeStartServiceOnOpen` on resume / new intent, or
  `KeeperHeartbeat.shouldStartOnOpen`) restarts a user-stopped or dead service; the dashboard
  reloads 1.5 s later only when the page was down/errored or the migration panel was showing.
  Retries and reloads keep the page's `#/<tab>/<sub>` route: the WebView's loopback URL (or
  the last loopback URL seen, e.g. the route carried by "Reload control panel") is reloaded,
  and `ORIGIN + "/"` is used only when nothing loopback was loaded.
- **Migration wait (WP2 C2, F032)**: the slow migration path writes the pending
  `manager.state` and refreshes `run/keeper.heartbeat` before it stops the services, during
  the stop wait (every 2 s, up to 45 s), between staged files and — throttled to one refresh
  every 2 s — through the rename/fsync phase, inside a single large file copy and inside the
  post-update verification hashes (`refreshMigrationProgress`, which honours the stopped
  rule). Every retry attempt starts with a clean pending state: the previous attempt's
  blocked flag, reason and deferral note are cleared before the slow path, so "Update
  blocked" with a stale reason is never shown while files are in fact being replaced; the
  log dedup for identical repeated blocks / deferrals lives in separate last-logged fields
  (the same block is logged once, not every 60 s; a deferral/finalize in between logs again).
  While the v3 migration is
  pending or blocked the loop still answers `run/ctl` (`serviceWhileMigrationPending` →
  `handleCtl`), keeps writing `run/keeper.heartbeat` every 2 s, updates the notification
  ("Updating app files…" / "Update blocked - open the app for details") and `manager.state`
  (migration_pending, migration_blocked, migration_reason only when blocked, migration_note
  only when deferred, migration_retry_in_secs, restarts_z0d, pids 0, user_stopped,
  stopped:false). It retries every 15 s (deferred) / 60 s (blocked); a later deferral clears
  any earlier blocked flag/reason. After a successful migration the wait-loop iteration count
  is not carried into the tick numbering and `manager.state` is rewritten at once (a
  non-terminal `writeState` is skipped once the service is stopped, so it can never overwrite
  the terminal stopped state). The
  dashboard trusts the `migration_*` fields only while `manager.state` is fresh (D-spec, 90 s)
  and no `z0d` is running (`migration_view`), so a leftover payload can never report a pending
  or blocked update after the node is back. `MainActivity` shows an "Updating app files…" /
  "Update blocked" node card (the storage card follows it) decided from the state's own
  freshness/pending/stopped fields, so it still renders while `run/stopped` exists; and
  `DashboardActivity` shows a
  native migration panel with Retry instead of the WebView error page (polling every 1.5 s,
  also on the token-wait screen where Retry refreshes the migration state at once and opens
  the dashboard as soon as the token exists; the start screen's own Open node screen button
  is removed while the panel is shown; the panel is hidden and the dashboard reloaded on resume /
  unlock when the migration finished; after 12 failed retries (the 13th failed load) a native
  "Dashboard not reachable yet" panel with Retry / Open node screen, only a successful load
  resets the retry budget). `stopForMigration()` still blocks the loop up to 45 s while already-running
  processes exit (documented limitation; the heartbeat/state stay fresh during it).
  **WP2 C3 (F146):** `stopForMigration()` no longer defers silently for a leftover
  wallet/prover process: it stops the supervisors first (updater, old `z0-dashboard` — whose
  wallet CLI finalizer can respawn `z0-wallet-rpc` — miner, z0d, z0-voter), then sends each
  `z0-wallet-rpc`, `z0-wallet`, `pa2-prover` and `sa2-prover` pid one SIGTERM per attempt (the
  wallet file and the staking journal are crash-safe), re-scans for newly appeared wallet/prover
  pids inside the bounded 15 s wait and the service shutdown wait, resets its per-attempt state
  on every retry (a retry gives new pids the full 15 s and signals a reused pid again) and keeps
  the heartbeat and pending state fresh through `refreshMigrationProgress()`. If one is still
  alive the migration is blocked (`blockMigration`) with a visible reason naming the processes
  and the recovery action ("tap Stop all services in the Gabara Z0 Node app (web dashboard:
  System -> Services -> Stop all services), or restart the device, then open the app again;
  nothing was changed"), `manager.state.migration_action` is `stop-all-or-reboot` (else `wait`),
  the native sync card shows "Update migration waiting: <reason>" and the dashboard shows the
  update-migration banner with the same note. **WP2 C3 (F024/F055):** the migration
  fresh-install decision comes from persisted files (`AssetSync.freshV3Origin` over
  `run/install.json` `origin:"fresh"`/`origin:"upgrade"`, a bare `fresh:true` only with a 3.x
  version, and `run/migration-v3.json` `complete:true`+`fresh:true`; a fresh 2.2.0/rc11 install
  is an upgrade, a versionless `fresh:true` is not proven fresh), the marker records that origin
  (`fresh`), `BackupManager` derives a restored backup's origin only from the files the backup
  carried (`AssetSync.restoredBackupOrigin`), `run/replay-pending.json` is written for a core
  update on any pre-existing installation (`!freshInstall`), and `ensureOnboardingSeed()` writes `run/onboarding.json`
  `{done:true,profile:"existing",seeded:true}` once for an existing installation that lacks it
  (after the ABI check, before the migration; never for a fresh install), so the first-run
  wizard is not shown after an upgrade. A `run/ctl` restart is deferred once during a replay (also in its first ~1 % before any
  loading line: the service refreshes the replay state before handling `run/ctl` and waits
  until the current z0d confirms its store is open) and applied when the node is open and the
  replay ends.
- **Optional miner guard (WP2 C2, F034/F090)**: `MinerGuard` (pure Java) owns the miner state
  machine. No battery/thermal sample yet → wait only (an adopted miner is left running, never
  stopped; nothing starts). Guards: thermal status ≥ 3, battery temperature ≥ limit (hard
  ceiling 45 °C), charging-only while not on USB/AC. A guard pauses (reason/detail in
  `manager.state.miner_state`), stops a running miner once per pid (single SIGTERM) and, once
  the condition clears, the 10 s **guard-resume cooldown** starts (first clear after a pause,
  once per pause) before the miner is started again; guard resumes never consume the crash
  budget. Crash budget: 5 automatic restarts in 10 min (an unexpectedly vanished miner or a
  failed spawn), one crash stamp per attempt (a crash exit followed by a failed spawn is one
  attempt); a healthy run of 10 min clears the budget; a manual Start/Restart (ctl
  `miner-start` / `miner-restart`) clears the budget and cooldown; the sixth crash within
  10 min pauses with reason `rate_limited` and a "next automatic start in W s; press Start to
  retry now" detail. Every SIGTERM to a `z0-miner` pid tells the guard the exit is expected
  (`noteExpectedStop`: guard stop, want removed, manual stop/restart, restore quiesce,
  migration stop, duplicate cleanup, stop-all, `onDestroy`): a pid told to stop that is still
  alive is reported as `stopping` (never a healthy resume, never a second miner) and its exit
  is never counted as a crash. The expected-stop pids are kept in a small bounded set, so a
  multi-pid stop loop keeps every pid's record (each entry is dropped when that pid is seen
  gone or another pid runs healthy), and the records survive a manual Start/Restart while the
  pid may still be exiting (the manual-stop wildcard, used when no pid is recorded yet, is
  dropped at a manual start). Transitions are logged once (no SIGTERM every 2 s).
  `onDestroy` stops `z0-miner` (single SIGTERM + log). **Parent-process watch (F090, Phase 1):**
  `native/z0-Miner` is built with `patches/miner-parent-watch.patch` (`scripts/build_android.sh`;
  companion `patches/miner-parent-watch.md`) and `NodeService.spawn` sets
  `Z0_MINER_PARENT_WATCH=1` for `z0-miner` only (argv unchanged). With the variable the miner
  records its parent pid at startup (an already re-parented start, ppid 0/1, stops at once) and
  a 1 s `getppid()` watch thread calls `std::process::exit(0)` after logging
  `parent process exited; miner stopping` to `logs/miner.log` as soon as the parent pid changes
  (the app process died: crash / OOM; the kernel re-parents the child at that moment, so pid
  reuse cannot confuse it, and the thread is independent of the hashing threads). The
  no-telemetry wait is bounded: `tick()` samples battery/thermal telemetry on ticks
  `n % 15 == 1` (the second tick, ~2 s after the loop starts) and `batterySample()` always sets
  `stateUptime`, so an adopted miner is evaluated by the guards within about 2 s; the
  thermal/battery/charging guards themselves remain in `NodeService` (every 2 s, battery/thermal
  sampled every 30 s). Residual limits: force-stop kills the app UID's processes (hard stop);
  a miner started outside the app (manual / host runs without the variable) has no watch; the
  watch fires on the next poll after the process is scheduled again (during deep sleep nothing
  runs). The Android runtime behaviour (process death → miner exit) is not exercised on a
  device yet (WP5 acceptance).
- **Wallet lifecycle**: the dashboard spawns `z0-wallet-rpc` (and CLI jobs / the staking daemon)
  as its own children while the wallet is unlocked and sends them `SIGTERM` on lock. **v2.2
  restricted signing:** starting the staking daemon needs `consent:true` + fresh auth; after the
  daemon reports ready the dashboard stops `z0-wallet-rpc` and wipes the passphrase
  (`staking_locked:true`) while the daemon (holding only K_s) keeps attesting; auto-lock while
  the daemon runs locks spending only. When the dashboard starts it terminates orphaned
  `z0-wallet-rpc`/`z0-wallet` processes that reference this base's wallet file (from a previous
  crash) — except a running `z0-wallet … staking-daemon` in full wallet mode, which it **adopts**
  (tracks its pid, reports `daemon_running:true`, `staking_locked:true`, can stop it with
  SIGTERM), so automatic attestations continue across a dashboard restart while spending stays
  locked. Stopping the service kills wallet processes before node/voter/dashboard/updater/miner.
- **Process death of the app**: `START_STICKY` brings the service back (~2 s in testing); the
  watchdog alarm (15 min, inexact) is the safety net if the OS does not restart it.
- **Network loss**: `ConnectivityManager` callback logs `network lost` / `network available`;
  `z0d` keeps running and reconnects peers when the network returns (RPC and voter are loopback).
- **Storage protection**: free space is sampled every 30 s; tier warnings at 30/20/10/5 GiB (once
  per crossing, re-armed 1 GiB above the tier); below 5 GiB a `low_storage.flag` is written and
  `z0d` receives one `SIGTERM` (its graceful stop: peers dropped, node lock taken, vote journal
  flushed). `z0d` stays down while the flag exists and free space is below 8 GiB; it starts again
  automatically once free ≥ 8 GiB.
- **Controls**: the dashboard writes `start` / `stop` / `restart` / `miner-start` / `miner-stop` /
  `miner-restart` / `stop-all` to `run/ctl`; the service consumes it within 2 s (stop writes
  `run/stopped` and sends `SIGTERM`; start removes it; legacy `wallet-enable`/`wallet-disable`
  are ignored). Wallet mode is controlled in Settings (`run/wallet.mode`), not through `run/ctl`.

## Telemetry and the 24-hour record

`run/manager.state` is rewritten every 30 s by `NodeService` (atomically, `writeTextAtomic`, to
a `.v3tmp` file renamed over it): pids, `rpc_ok`, height, `net`,
restart count, thermal status, battery temperature, free MB, the storage estimate (`data_mb`,
measured `mb_per_day`, `days_left`, `days_to_stop`, timestamps; StoragePolicy v2 physical
estimator: `allocated_mb`, `available_mb`, `physical_mb_per_day`, `days_to_stop_physical`,
`forecast_state`, `physical_samples`, `physical_window_min`, `stop_threshold_mb`), `app_version`,
node CPU %, battery level/status/power source, system uptime and per-process uptimes; rc11 adds
`peers`, `peers_out`, `tip_age_secs`, `stalled` and `device` (System → Device).
**WP2 C1 additions:** `sync_state` (the D1 state), `progress_stalled`, `height_unchanged_secs`,
`tip_age_secs` (top-level `getstallreport` tip age), `stalled` (lanes late / finality conflict),
`peers_out`, `rpc_sample_at` (epoch seconds of the last good `getinfo`), `low_storage_stop`,
`replay_kind` (`first_after_update` or `restart` while replaying, else null) and `stopped`.
The structured RPC samples come from `NodeRpcJson` (strict pure-Java JSON reader, WP2 D2) which
reads only the top-level `version`/`height`/`peers.*` of `getinfo` and `tip_age`/`stalled`/
`reasons`/`lanes` of `getstallreport` (z0d sorts keys, so nested `anchors[].tip_age` /
`finality.params.version` come first); every sample is written as an explicit `null` when that
RPC failed, cleared on `z0d` exit, and never carried over. `ACTION_STOP` and `ctl stop-all`
write a terminal stopped state (`z0d_pid` 0, `rpc_ok:false`, `stopped:true`, `sync_state:"offline"`)
and delete `run/keeper.pid` and `run/keeper.heartbeat` (also deleted in `onDestroy`); `tick()`
checks `stopped` inside `SUPERVISE_LOCK`, so nothing is spawned after a stop. `ACTION_STOP` sets
the stop flag, writes `run/user-stopped` and cancels the watchdog alarm synchronously, then runs
`killAll` / `writeFinalStoppedState` / `deleteKeeperFiles` under `SUPERVISE_LOCK` on a
`z0-stop-all` worker thread (never the main thread) and ends with `stopForeground(true)` /
`stopSelf()` in a `finally` block — skipped, together with the whole teardown, when an
ACTION_START bumped `startGen` in the meantime (see the state machine below);
`writeMigrationState` and the
unsupported-architecture state write are skipped once stopped, and every `manager.state` writer
is serialized under `SUPERVISE_LOCK` (`writeTextAtomic` also uses a per-call unique `.v3tmp`
name). **WP2 C2:** `NodeService` writes `run/keeper.heartbeat` (`"<epoch_secs> <pid>\n"`,
atomically, every 2 s tick — also every 2 s while the v3 migration waits/stops services and
while the loop is parked on an unsupported CPU architecture, under `loopLock` with the
`stopped` check so no write can follow `deleteKeeperFiles()`) and keeps `run/keeper.pid` as
diagnostics only. The dashboard's
`keeper_state()` reads the heartbeat first: fresh (≤ 10 s, `KEEPER_HEARTBEAT_MAX_AGE_SECS`) →
`keeper_alive:true`, stale/unparseable → `false`, plus `keeper_heartbeat_age_secs` (number or
null); only when no heartbeat file exists does the desktop fallback read `run/keeper.pid` and
probe `/proc/<pid>` — never on Android. `MainActivity` / `DashboardActivity` read the same file
through `KeeperHeartbeat.parse` (10 s freshness) for the Background card (running / stopped /
not detected yet) and the open-app start rule.
`run/replay-pending.json` is written by the v3 migration when it actually replaces the
bundled core (`bin/z0d` or `run/core-version`) on an existing installation and is removed when
that replay completes (the store opens / RPC answers); a replay that starts with the marker
present is `replay_kind:"first_after_update"`, any other replay is `restart`. A first replay
that finishes before the first 10 s RPC sample is not shown as an active replay; the service
logs "first replay finished before the first RPC sample — run/replay-pending.json consumed".

The dashboard's status builder combines its own reads with `manager.state` (because the Android
16 app sandbox cannot read `/proc/stat`, `/proc/uptime`, `/proc/loadavg` or run `dumpsys`), and
appends one full status JSON object per minute to `logs/soak.jsonl` (rotated at 5 MB):

```json
{"now":…, "app_version":"3.2.0 (36)", "upstream_z0_version":"v3.0.2", "keeper_alive":true,
 "node":{…,"height":…,"peers":{…},"uptime_secs":…,"rpc_ok":true,…},
 "voter":{…,"uptime_secs":…,"votes_reported":…},
 "finality":{…}, "system":{"cpu_percent":…,"mem_available_kb":…,"battery_level":…,
 "battery_temp_c":…,"thermal_status":…,"storage_avail_kb":…,"uptime_secs":…},
 "storage":{"chain_logical_bytes":…,"chain_allocated_bytes":…,"reclaimed_bytes":0,
 "fs_type":"f2fs","punch_supported":true,"prune_depth":40320,"eligible_height":…,
 "finalized_height":0,"whole_blocks":…,"digest_blocks":…,"growth_mb_per_day":…,"days_left":…, …}}
```

v2.1.0-rc1 adds `"wallet"` (mode, wallet_exists, unlocked, rpc_running, daemon_running,
daemon_uptime_secs, busy_job, lock_minutes, idle_secs, watch_only, cached balance, prover flags),
`"staking"` (node `getstakinginfo` summary), `"miner_config"`, `"onboarding"` and detailed miner
counters (`shares_sent/ok/bad`, `z0_blocks`) to the same status object; the legacy `wallet`
object was renamed `"wallet_legacy"` for the `/classic` page.

**One synchronisation state (WP2 C1, D1).** `sync_state()` in `main.rs` (mirrored by
`SyncPolicy.evaluate` in the Android app and `syncEvaluate` in `ui.js`) decides `paused` /
`offline` / `replaying` / `starting` / `no_peers` / `stalled` / `unknown` / `catching_up` /
`synced` from: low-storage stop, running z0d, `rpc_ok`, height, replay, outbound peers (missing =
unknown, never implicit 0), the top-level stall `tip_age` and `stalled` flag (missing or
non-finite = unknown) and the progress-stall clock. First match wins; rule 1 is `low_storage_stop
-> paused` BEFORE `!running -> offline` (the low-storage hold stops z0d, so offline is only
returned when `low_storage_stop` is false), then replaying, starting, no_peers, stalled, unknown,
synced, catching_up. `synced` needs a running node answering RPC at height > 0, not replaying or
paused, >= 1 outbound peer, stall data present with `stalled:false` and `tip_age <= 600` s
(`SAVER_SYNC_TIP_MAX_AGE_SECS`, replacing the old 120 s web rule; the `/classic` page uses the
same 600 s rule and shows the state) and no progress stall. A stalled tip older than 600 s while
catching up is `catching_up`; missing stall data is `unknown` (never "0 s"). The 31-row truth
table is shared by the Rust and Java tests (`sync_tests` / `SyncPolicyTest`) and is now also
exercised on the JS mirror by the UI selftest (`tests/ui/selftest.js` feeds the same rows
directly to `syncEvaluate` and checks the labels against a literal map). The 900 s progress
clock is kept by `Base.progress` (`HeightProgress`: last height + `Instant` per z0d pid, kept
across RPC hiccups, reset on pid change/disappear); a fresh `manager.state` (<= 90 s,
`MANAGER_STATE_FRESH_SECS`) describing the same running height may supply
`height_unchanged_secs`, and the longer clock wins. The status builder emits
`node.sync_state`, `node.caught_up` (`== synced`), `node.progress_stalled`, `node.tip_age_secs`,
`node.tip_lanes_late`, `node.stall_reasons`, `node.height_unchanged_secs` (alongside the kept
`node.tip_lane_age_secs` and `node.stalled`) and top-level `core_replay_kind`
(`first_after_update` / `restart` / null; the replay flags are trusted only from a fresh
`manager.state`). `storage.sync_phase` (`synced` iff the state is synced, else `syncing` when
running and RPC answers, else `offline`), `saver_caught_up()` and the wallet summary
(`wallet.sync.node_sync_state`, `node_catching_up == (state != "synced")`) all derive from the
same state. `MainActivity` renders `manager.state.sync_state` (`SyncPolicy.evaluate` fallback
for an older state) and ignores a state older than 45 s, the stopped state or the
`run/stopped`/`run/user-stopped` markers (showing Stopped/offline with zero PIDs). While the
low-storage hold is active (`paused`, z0d stopped) the native node card reads "Paused — low
storage" with the low-storage explanation instead of "z0d is not running"; while a
first-after-update replay is running (`replay_kind == "first_after_update"`) the native sync
card headline reads "First replay after the core update N%" (or "…" when no percentage is
known); `SyncPolicy.label` stays the default label. The state is diagnostic only.

**WP2 C2 status and manager.state additions.** `run/manager.state` is written atomically
(`writeManagerState`; a failed write is logged at most every 5 min) and now also carries
`z0d_pid` / `voter_pid` / `dashboard_pid` / `miner_pid` (the pid each uptime sample belongs
to), `z0d_uptime_at` / `voter_uptime_at` / `dash_uptime_at` / `miner_uptime_at` (epoch seconds
of the sample), `miner_state` (`{want, running, paused, reason, detail, paused_since,
rate_limited, restarts}`) and `restarts_z0d` from the monotonic watchdog counter. The dashboard
uses a manager.state uptime only when its pid equals the live process pid and the sample is at
most 45 s old (`MSTATE_UPTIME_MAX_AGE_SECS`), so a respawned process shows an honest gap
instead of the old uptime. Status adds `keeper_heartbeat_age_secs`, `system.cpu_source`
(`"device"` for the desktop all-cores `/proc/stat` value, `"z0d"` for the Android app's
z0d-only CPU where one core = 100 %, or null when neither is available; the CPU chart axis
scales from the plotted history values so a value above 100 % is never clipped, whatever the
live source is, and the label follows the live source), `voter.stopping` (voter pid alive
while z0d is absent), the miner guard fields (`want`, `paused`, `paused_reason`,
`paused_detail`, `paused_since`, `rate_limited`) and top-level `migration_pending` /
`migration_blocked` / `migration_reason` / `migration_note` (trusted only from a fresh
manager.state with z0d not running, `migration_view`).
The history line records `cpu_source` next to `cpu`, keeps an unknown keeper (`keeper_alive`
null) as null — the Reliability "Keeper-down samples" counter counts only explicit `false` —
and the UI renders keeper true/false/null as running / NOT running / unknown (not reported).
`run/storage.history` is rewritten atomically only when its content changed; the miner's
`miner_state` `paused_since` is epoch seconds (or null); the terminal stopped state reports
`miner_state.running:false`. Orphaned `run/*.v3tmp` temp files (the unique per-call
`writeTextAtomic` names) older than 60 s are removed on service create (`cleanupRunTmps`).

`storage.mb_per_day` (manager.state, logical), `system.storage_est.physical_mb_per_day`
(manager.state, physical) and `storage.growth_mb_per_day` (dashboard, logical `blocks.z0`) are
measured, never modelled. The app samples the data directory every 10 min: the v2 physical
estimator (`run/storage.alloc.history`, `StoragePolicy`) forecasts the allocated bytes of
stable samples; only when the trend is steady (3 stable samples spanning at least 20 min over
up to 6 h) does it report `forecast_state:"estimate"` with `physical_mb_per_day` and
`days_to_stop_physical` (otherwise `insufficient`, `stale`, `temporary write`, `variable`,
`flat or shrinking` or `unavailable`). The logical estimator uses `run/storage.history` over up
to 6 h. The dashboard's `growth_mb_per_day` uses per-minute `blocks.z0` size samples (up to
6 h, seeded from `soak.jsonl`, so it warms up after a restart). Since v2.2.0 there is no
6,500 MB/day default: until enough samples exist `mb_per_day` is null and `rate_src:"pending"`,
and the UI shows “Calculating after synchronisation” / “Collecting samples”.

**v2.2.0-rc1 (Phase 18) additions.** The dashboard writer thread appends one compact sample per
minute to `logs/history.jsonl` (`insights::history_point`; counters/flags only, no addresses,
tokens or txids; seeded from the existing `soak.jsonl` on first start; rotated to `.1` at 2 MB).
`GET /api/history?hours=N` (1–168, default 24, downsampled to ≤ 480 points) feeds the charts;
`GET /api/logs?file=&q=&level=&limit=` reads the tail (≤ 1.5 MB) of whitelisted logs; bonds
output is cached in `run/wallet.bonds.json`; contacts live in `run/addressbook.json`. Status
adds `node.genesis_time`, `node.block_target_seconds`, `system.restarts_z0d`,
`system.network_up`, `system.storage_est` and wallet `staking_locked`, `fresh_secs_left`,
`last_backup_at`, `daemon_starting`.

**Dashboard HTTP layer (v2.2).** `main.rs` holds `Base` with the in-memory session map
(`sessions`: SHA-256 of each 256-bit random session id → created/last-used, idle 12 h, absolute
24 h; persisted hash-only to `run/dashboard-sessions.json`), a per-process CSRF token
substituted into the page (`compose_ui`: `ui.html` + `ui.css` + `ui_icons.svg` +
`gabara-wallet-eye.js` + `ui.js`), and a login failure window. All non-GET `/api/*` requests must
carry `X-Z0-CSRF` and pass the loopback Origin check. Sensitive wallet operations go through
`wallet::require_fresh` (120 s window opened by unlock or `/api/auth/fresh`). The UI polls
`/api/status` every 5 s by default (3–60 s depending on the Settings → Performance profile) and
fetches `/api/history` at most every 60 s; both are paused while the page is hidden.

**Dashboard themes (v3.2.0 theme pack).** `ui.js` embeds the `GabaraLooks` module (at the top,
after `"use strict";`): it owns the five theme names (`dark`, `light`, `eclipse`, `nineveh`,
`kyoto`), maps each to its base (`data-theme` stays `dark`/`light` for charts, contrast helpers
and existing rules) plus `data-gabara="<theme>"` on `<html>` for custom themes, renders the
Settings → Appearance picker (three illustrated preview cards + classic Dark/Light toggles),
paints the procedural hero scenes/previews on local canvases and mounts the large Eclipse kit eye
(`canvas.gz-real-eye`, 924×528, per-scale pigment cache and per-host instance WeakMap guard). The
theme choice lives in the existing `z0ui` preferences cookie (`loadPrefs` validates with
`GabaraLooks.valid`; invalid values fall back to Dark) and `?theme=<name>` overrides it in memory
for captures/tests only. `ui.css` appends the picker CSS and `:root[data-gabara="..."]` token
blocks (Eclipse / Nineveh / Kyoto, with WCAG AA status-token overrides for Nineveh and Kyoto)
plus `[data-gabara]` hero/scenery/eye rules; no external assets, fonts, network or storage are
used. `syncWalletEye` mounts the kit eye only for `eclipse` (falling back to the classic
`window.GabaraWalletEye.mount(host)` on error, contained by the Eclipse `.gabara-iris` CSS) and
keeps the classic `gabara-wallet-eye.js` component (canvas `.gabara-iris`, 104 px slot) for
Dark/Light/Nineveh/Kyoto; Nineveh and Kyoto show it in a round 55 px accent ring. The confirmed
spending-state mapping `walletEyeStateFor` is unchanged in every theme. Theme switches only
re-render, repaint charts and remount the eye — no request and no change to balances, locks,
staking data or previews.

**Storage Saver backend (rc11, `main.rs`).** `Base.saver_lock` serialises one evaluation
(`saver_tick`) per `/api/status` call; observations come from `run/install.json` (fresh vs
existing installation, written once by `NodeService`), the node RPC (`getstallreport` top-level
tip age and stalled flag, height, peers.outbound as an Option), `wallet.busy_job`, the voter
process and the mtime of `data/voter/votes`, the D1 sync state and its `progress_stalled` flag,
and the configured/running prune policies already parsed for the storage status. Decision state
persists in `run/saver.auto.json` (atomic). Caught up means the D1 state is `synced`
(`saver_caught_up`); the evaluation verifies a
sustained caught-up sync (600 s, advancing height, gaps ≤ 180 s) before merging the saver
profile into `data/z0d.json` and requesting at most two graceful restarts via `run/ctl`
(deferred on wallet/voting activity and while the node is replaying, 300 s confirmation
window, 120 s minimum interval).
**Storage-key ownership (v3.1.0 safety patch).** `SaverAuto` also persists `fingerprint`
(canonical fingerprint of the storage keys Storage Saver wrote: `archive`, `prune_depth`,
`prune_without_finality`, `statements_cache_mb`; v2 file) and a one-shot `claim`.
`SaverConfigOwner` (`saver_config_owner`) classifies the configured `data/z0d.json` storage
policy as `Saver` (keys equal to the recorded fingerprint), `StockDefault` (no storage keys on
a state without fingerprint), or `Owner` (archive, custom depth/cache, or any edit that differs).
`saver_tick` never writes `data/z0d.json`, never requests a restart and calls `saver_stand_down`
for an `Owner` configuration unless it matches a claim recorded by an explicit confirmed
ON/profile POST; the claim is consumed by that one write. Legacy states without a fingerprint
adopt a Storage Saver profile without rewriting; a 2.2.0 legacy-stock configuration is only
re-targeted after an explicit ON. Under OFF, `saver_off_managed` limits conversion (to the 2.2.0
stock profile) to Storage Saver's own profiles and to configurations matching the recorded
fingerprint; a keyless stock default is left unwritten (one restart drops a running node that
still loads another policy to the default), and a `data/z0d.json` read/parse error is reported as
`Error` before any ownership branch. `/api/status` exposes `storage_saver` (including
`custom_policy` and `saver_managed`) and `storage.sync_phase`; `POST /api/storage/saver`
records the user's ON/OFF decision (ON/Seven days/One day replace an owner-managed configuration
once via the one-shot claim; OFF switches a Storage Saver-managed configuration to the 2.2.0
stock retention profile and restarts once if the running node still differs; a custom/archive
configuration is kept unchanged and never restarted for); `run/storage-saver.json` is the
compact copy for the native startup screen. `NodeService` writes `run/install.json` on first start and rewrites an existing `fresh:true` entry to `fresh:false` when the app version changes (in-place update: upgraded installations are never fresh; `BackupManager` writes `fresh:false` after a restore; a missing file is treated as fresh) and no longer fabricates a 6,500 MB/day
growth fallback; `MainActivity` renders status cards, and `app/res/` supplies the adaptive
launcher icon and `AppTheme` compiled by `scripts/build_apk.sh`.

**Retention profiles (v3.0.0, F048/F079).** `status().storage_saver.profile` reports the configured
profile; Settings → Storage renders its `prune_depth` / `prune_without_finality` /
`statements_cache_mb` row from the actual profile (never a hardcoded string).
`POST /api/storage/profile` with `{"profile":"one-day"|"seven-day"|"stock"}` selects one of the
three retention profiles: **one-day** (`prune_depth` 2880 + 256 MiB cache — the upstream z0 3.0.0
default), **seven-day** (= Storage Saver ON, 20160 + 256 MiB cache) or **stock** (= Storage Saver
OFF, 40320 blocks, `prune_without_finality` false, unbounded statements cache, `statements_cache_mb`
removed). Each choice goes through the same ownership / one-shot-claim rules as the ON/OFF switch
and requests at most one graceful restart. Automatic mode (`saver.auto.json`, `user:"auto"`) arms
the **one-day** profile on a fresh installation after the first caught-up sync; existing
installations keep the 2.2.0 stock profile until the owner picks a profile or turns Storage Saver
ON. The one-day profile is a shorter reorganisation window (deeper reorgs are not followed) and its
confirmation says so (see [PRUNING.md](PRUNING.md)). `GET /api/wallet/busy` is the tiny
authenticated install-guard probe for the native installer and the PC deploy script: it answers
from the in-memory wallet summary state (`busy`, `busy_job`, `busy_name`, `update_pending`) with no
node or wallet RPC, so it responds in milliseconds even while `/api/status` waits on a slow z0d.

## Build and patches

- `native/` holds pristine upstream snapshots: z0 `v3.0.2` (`634501b`; v3.0.1 `db20455` in app
  3.0.3–3.1.0, v3.0.0 `0647314` in 3.0.0–3.0.2; `Z0D_GIT_DESCRIBE=g634501b` embeds the core
  version in `z0d`), z0-Miner `v1.0.0`
  (`f8e739e`), z0-Wallet `v3.0.1` (`db20455`), z0-Voter (docs-only upstream materials; the
  `z0-voter` binary is built from `native/z0`'s z0-wallet crate). The eleven patches below are
  listed in the CI / test order of `tests/host/run_native_tests.sh` and `.github/workflows/ci.yml`:
  `android-lock-fallbacks`, `upstream-wallet-rpc-owner-binder`, `upstream-wallet-dry-run-safety`,
  `upstream-wallet-rpc-flush-save`, `android-v3-storage`, `android-statements-cache`,
  `android-v3-storage-tests`, `android-journal-safety`, `android-log-privacy`, `upstream-wallet-claim-binding-pairing` and
  `upstream-wallet-stake-json`. `scripts/build_android.sh` applies the eleven patches in
  a different order: the three older `upstream-wallet-*` patches (`upstream-wallet-rpc-owner-binder`,
  `upstream-wallet-dry-run-safety`, `upstream-wallet-rpc-flush-save`) first, then
  `android-lock-fallbacks`, `android-v3-storage`, `android-statements-cache`,
  `android-v3-storage-tests`, `android-journal-safety`, `android-log-privacy`,
  `upstream-wallet-claim-binding-pairing` and last `upstream-wallet-stake-json` (both orders apply cleanly to the pristine snapshot:
  the Android build uses the `build_android.sh` order and the host native tests / CI use the
  CI order).
- `patches/miner-parent-watch.patch` (companion
  [`patches/miner-parent-watch.md`](../patches/miner-parent-watch.md); F090, Phase 1) applies
  to `native/z0-Miner` (upstream z0-Miner v1.0.0), not to `native/z0`, and is not part of the
  eleven-patch stack: `scripts/build_android.sh` applies it with the same idempotent `apply_patch`
  helper (reverse-check, then apply). It adds `src/miner/parent_watch.rs` (`pub mod
  parent_watch;` in `src/miner.rs`, `spawn_from_env()` at the top of `cli::main()`, integration
  tests in `tests/parent_watch.rs`): with `Z0_MINER_PARENT_WATCH=1` (set by `NodeService.spawn`
  only for `z0-miner`; argv unchanged) the miner records its parent pid (`getppid()`) at
  startup, stops at once if already re-parented (ppid 0/1), and a dedicated thread polls
  `getppid()` every second and ends the whole process with `std::process::exit(0)` after
  logging `parent process exited; miner stopping` when the parent changes (the app process
  died). Without the variable — and on non-Unix hosts — the miner is unchanged. Client-side
  only: no consensus, network, RPC, hash or argument-parsing change.
- `patches/android-lock-fallbacks.patch` adds file-lock fallbacks for Android to the z0-wallet
  crate (used by `z0-voter`, `z0-wallet` and `z0-wallet-rpc`): `os_lock` calls `flock(2)` on the
  open file descriptor on unix (Android and Linux; Rust's `File::try_lock` is unsupported on
  `aarch64-linux-android`) and the std file lock elsewhere; the kernel releases the lock on
  close, crash or SIGTERM and no sidecar files are written (`lib.rs` lint `forbid` → `deny`
  with one audited `#[allow(unsafe_code)]` module).
- `patches/android-v3-storage.patch` (rebased on z0 v3.0.1; replaces the retired
  `android-prune-punch` / `android-prune-hardening` patches, whose journal recovery and
  digest-form replay are upstream) adds the Android hole-punch branch (`fallocate` on whole
  file-system blocks), the runtime capability probe gate, truthful reclaimed-byte accounting,
  legacy `z0d.json` keys (`prune_without_finality`, `statements_cache_mb`),
  `--prune-checkpoint-only`, the refusal of `--epoch-roots` unless the effective policy is
  archive mode, and the `epochs::produce_final` pruned-block skip reason (see
  [PRUNING.md](PRUNING.md)).
- `patches/android-statements-cache.patch` (companion
  [`patches/android-statements-cache.md`](../patches/android-statements-cache.md)) adds the
  bounded statements cache (`--statements-cache-mb N` / `statements_cache_mb`; off by default)
  to `z0-node` (`z0d`): `put` only appends, a background `statements-compact` thread compacts
  every 10 s off the node lock (new file built and its bulk synced without the file mutex,
  appends made meanwhile merged and synced under it, atomic rename; a stale compaction temp file
  is removed on open), and a startup compaction failure is not fatal (the limit is reset and
  z0d continues with the unbounded index; the next start retries).
- `patches/android-v3-storage-tests.patch` adds the punching-gate regression test to
  `crates/z0-node/tests/prune.rs`, `crates/z0-node/tests/pruning_staking.rs` (pruning with
  staking and the witness RPCs, replay of the pruned store, bounded statements cache, the
  bond exit at epoch 46 as an `#[ignore]`d test, and z0d refusing `--epoch-roots` without
  archive mode) and `crates/z0-node/tests/epoch_roots.rs` (`produce_final` names a pruned
  block and still produces the next final epoch's root).
- `patches/android-journal-safety.patch` (applied after the storage/wallet stack and before
  `android-log-privacy`; companion
  [`patches/android-journal-safety.md`](../patches/android-journal-safety.md)) adds to the
  `z0-wallet` crate: `vote_duty::machine_id()` reads `Z0_MACHINE_ID` first (Android per-install
  host id `run/machine-id`; only its SHA3 hash goes into the journal `host` field, otherwise the
  upstream chain is unchanged), the `voter.json` `ever_issued` marker (`Option<bool>`:
  `Some(true)` once a key was issued — set on the first key issue or seeded from a legacy
  `voter.json`'s non-empty `issued`/`counted` lists — never cleared by ageing/pruning;
  `Some(false)` for an identity created by this build; `None` = legacy file, unknown, kept
  absent on save),
  `StakeHistory::create_new_with_barrier` (HEADER + restore-barrier record in ONE fsynced write)
  used by the staking daemon's creation path, plus a barrier added before signing when a
  reopened journal has none, and the moved-aside journal carry-over (R3):
  `VoteJournal::open_on` parses an existing journal with the shared `parse_journal` rules and,
  when the journal file is absent (a new installation), reads a sibling `<path>.old` (read-only,
  never deleted or rewritten, 8 MiB cap; `data/voter/votes.old` / `z0-wallet.votes.old`) with
  the same rules: a valid `.old` contributes its records and floor to the new journal, which
  gets a new random installation id and this machine's `host` in the single atomic write that
  creates it; an unreadable, oversized or damaged/wrong-format/version/chain `.old` is refused
  fail-closed. Cross-installation/registration-period matching uses the bond tag carried by
  records written by current versions; legacy untagged records contribute only their floor
  across installations (and a stale other-chain `.old` stays refused until moved aside by hand).
  Both `data/voter/votes` and the staking daemon's `<wallet>.votes` use
  `open_or_create`. No consensus, ledger, network, RPC or prover rule changes.
- `patches/upstream-wallet-stake-json.patch` (eleventh of eleven, v3.2.0 Phase 3; companion
  [`patches/upstream-wallet-stake-json.md`](../patches/upstream-wallet-stake-json.md)): wallet
  CLI `stake --plan-json PATH --result-json PATH --max-fee-atoms ATOMS` (exact integer atoms,
  atomic 0600 files, no secrets), shared planner/executor (`next_queue_step`), same-wallet
  preparation/fee/merge preview, runtime fee cap enforced before every proof, lost-`submitbond`
  expected stake id and result write-through. Wallet-only; no z0d/ledger/stake/consensus change.
- `patches/android-log-privacy.patch` (ninth of eleven patches, after `android-journal-safety`;
  `upstream-wallet-claim-binding-pairing` and `upstream-wallet-stake-json` are applied after it; companion
  [`patches/android-log-privacy.md`](../patches/android-log-privacy.md)) touches only
  `crates/z0-node/src/bin/z0d.rs`: `hide_code_value(Option<&str>)` is the pure value rule (unset
  or blank → show; any non-empty value → hide), `pairing_note_with(code, created, dir, hide_code)`
  is the pure note builder and `pairing_note` reads `Z0_NO_PAIRING_CODE_LOG` (non-empty after
  trim → hide). Hidden, the `--voter` start line never carries the pairing code (`z0v1:…` and
  its 80-hex pairing secret), not even when the voter key was just created — only
  `voter fingerprint <fp> (pairing code hidden from logs; show it in the dashboard in full wallet mode: Staking & Voting -> Voting -> Show pairing code)`;
  without the variable the output is unchanged (`pairing code …` for a new voter key, the
  fingerprint text otherwise). The Android NodeService sets `Z0_NO_PAIRING_CODE_LOG=1`; the code
  stays in the pairing file `data/wallet/z0-wallet.voter` and the fresh-auth-gated dashboard
  flow (full wallet mode: Staking & Voting → Voting → Show pairing code). Three `z0d` bin unit
  tests cover the pure builder, the value rule and the real environment-variable path.
- `patches/upstream-wallet-rpc-owner-binder.patch` attaches the payment suite's d2 owner binder
  in `z0-wallet-rpc`; `patches/upstream-wallet-dry-run-safety.patch` makes every wallet dry-run
  preview read-only on disk and side-effect free (send/send_many/consolidate/stake/unstake/
  stake-denomination: no wallet file, staking keystore, claim-key, address-book or stake-queue
  write, no prover-slot wait for sends, no submit; opening a pre-v3 legacy wallet file still runs
  upstream's one-time v1→v2 file-format upgrade before the preview), adds `stake --resume` and
  `--reconcile-existing`/`--resume-existing`, refuses a new `--amount` or single `--denomination`
  over a non-empty stake queue unless `--resume`, refuses an ambiguous resume whose queued entry
  matches a live bond already in the wallet unless one of the two resolution flags is given
  (the queue is printed by `bonds` and the `stake` output, and `recover-bonds` / `stake` /
  `staking-daemon` drop one queued entry per newly recovered registry bond of the same
  denomination; `recover-bonds --reconcile-existing` drops entries matching bonds already held);
  `patches/upstream-wallet-rpc-flush-save.patch`
  makes an explicit `refresh` RPC save the wallet file unconditionally (the 300 s save throttle
  stays on the background sync) and adds `crates/z0-wallet/tests/rpc_refresh_save.rs` (each of
  the three has a `.md` companion); the dashboard sends that refresh and waits for its answer
  before it stops `z0-wallet-rpc`. The dashboard wallet bridge derives a job's dry-run mode only
  from the `--dry-run` flag it hands to `z0-wallet` (send, stake, unstake, consolidate), refuses
  `dry_run` requests for any other command before anything runs (no job, daemon start or
  temporary file), and requires fresh authentication for the CLI `consolidate` like the RPC
  method.
- `patches/upstream-wallet-claim-binding-pairing.patch` (WP3 F022, applied last — after
  `android-log-privacy`; no consensus change) makes the staking daemon load the paired voter's
  keys at start (`StakingDaemon::start_with_rng`), refresh them at the top of every
  `step_until` before attesting/claiming, and load a pairing that was not loaded yet inside
  `claim_binding` instead of treating it as "no voter key"; the first attestation after a
  (re)start therefore chooses the claim-binding key with the paired voter's weekly key, and it
  adds the unit test `the_first_step_binds_the_claim_to_the_paired_voters_weekly_key` (the
  `pairing-stale` case drives a real `step_until` after the pairing file was rewritten with the
  voter's key following daemon start, so removing the `step_until` refresh fails the test).
- **WP3 dashboard/service notes:** `/api/status` `miner` now carries `want` (read from the live
  `run/miner.want` file, one-shot: Stop miner / stop-all / service destroy delete it), `active`
  (the spawn args from `run/miner.active.json`, null when no miner runs), `pending_restart` /
  top-level `miner_config_pending_restart` (saved `run/miner.json` differs from the active
  argv), `effective_workers` / `perf_cap` / `perf_profile`, `temp_limit_effective` (45 °C hard
  ceiling), `hashrate_fresh` and a freshness-bounded `hashrate_mh` (≤ 60 s status-line age
  while the miner runs). `write_miner_config` validates the documented z0 mainnet address
  format (Bech32m `z01…`, 2873 characters) and an `https://`-only pool site. In the page,
  `window.z0Back()` is the Android Back bridge called by `DashboardActivity.onBackPressed`
  (menu → dialog → wizard step back → previous tab → Overview; false only at the top level);
  in the Android app the Log out / classic-dashboard links are hidden and in-app `/logout` is
  intercepted as a reload, with the device cookie re-applied on resume when it is missing.
- `scripts/build_android.sh` applies the patches (idempotently) and cross-compiles every binary;
  `scripts/build_apk.sh` links the manifest, compiles the Java sources, converts with `d8`,
  aligns and signs the APK (`docs/BUILD_GUIDE.md`).

### Android SDK levels — targetSdk 28 (decision D3, F117)

`app/AndroidManifest.xml` declares `minSdkVersion="28"` (Android 9) and `targetSdkVersion="28"`,
while the APK is compiled and linked against the Android 16 platform (`android-36`; build-tools
37.0.0; `scripts/build_apk.sh`). `targetSdkVersion 28` is deliberate (owner decision D3): the app
relies on legacy target-SDK behaviour for its 24/7 supervision — starting the foreground service
from `BootReceiver` on `BOOT_COMPLETED` and `MY_PACKAGE_REPLACED` and from the 15-minute
`AlarmManager` watchdog re-arm, notification behaviour without the Android 13 runtime
notification-permission gate, and background battery-exemption handling. The network rules do not
rely on that legacy mode: the loopback-only network security config
(`app/res/xml/network_security_config.xml`, cleartext only to `127.0.0.1` and `localhost`, never
app-wide) is referenced by the manifest and checked by `scripts/build_apk.sh`. On Android 16 the
app therefore runs in target-SDK compatibility mode. Raising `targetSdkVersion` to 34/35/36 is a
separate, compatibility-tested change (foreground-service types, exact/inexact alarms, the
`POST_NOTIFICATIONS` runtime prompt, storage model) and is **not** part of v3.1.0; runtime
behaviour after such a bump is unverified. `scripts/build_apk.sh` prints the badging
`minSdkVersion` / `targetSdkVersion` lines of every built APK. See also
[COMPATIBILITY_MATRIX.md](COMPATIBILITY_MATRIX.md) and [BUILD_GUIDE.md](BUILD_GUIDE.md).

## Security posture (summary)

- By default only the P2P port is exposed on network interfaces; dashboard, node RPC, wallet RPC
  and voter listen on loopback unless the owner sets `run/voter.addr` to the tablet's LAN address.
- Default mode is voting-only: no spending keys or wallet data on the tablet. Wallet modes
  (full / external watch-only) are opt-in; the passphrase is memory-only, zeroized on lock, never
  logged; the optional Keystore vault stores ciphertext only, and new seals are protected by an
  auth-bound (time-bound) Keystore key usable for 30 s after a device-credential confirmation
  (legacy non-auth-bound v1 seals still open and migrate); unsealing also always requires
  confirming the device lock in the app first. Changing the screen lock invalidates only the
  vault (the wallet file is unaffected). Residual: within the 30 s window any code in the app
  UID can use the key, hardware binding depends on the device, and device acceptance is a WP5
  item.
- Tokens and keys live in app-private files; see [SECURITY.md](SECURITY.md). Log tails, the log
  viewer, /api/wallet/logs and /api/status redact the current dashboard/RPC/wallet-RPC tokens
  plus z0dash=, Bearer, token=<hex>, "token":"<hex>" and z0v1: pairing-code patterns (including
  bracketed IPv6 literals and zone ids) at the API boundary; the prune lines
  (last_prune_event / last_prune_error, and the storage_saver detail derived from them), the
  wallet busy_progress / last_error fields and wallet log excerpts embedded in error strings are
  redacted too, and job tails are redacted before truncation. On Android `NodeService` also
  passes `Z0_NO_PAIRING_CODE_LOG=1` to z0d so the voter pairing code is no longer written to
  `logs/z0d.log` (z0d prints only the voter fingerprint and a pointer to the full-wallet
  Staking & Voting → Voting → Show pairing code flow; logs written by earlier versions are
  scrubbed in place by `NodeService` before z0d starts: every `z0v1:…` code becomes
  `z0v1:[redacted]`, via the pure-Java `LogScrub`). The ordinary dashboard stays capturable
  while one-time secrets, the locked screen and the background (`onPause`/`onStop`, so the
  Recents snapshot is protected — best effort on API 28–32, deterministic on API 33+) set
  FLAG_SECURE. Cleartext HTTP is allowed only to 127.0.0.1/localhost by the network security
  config (targetSdk stays 28).
- Encrypted app backup (Android): the export gate is pure-Java policy (`BackupPolicy`) evaluated
  in the native bridge (`DashboardActivity`) and re-checked in `BackupManager` after the picker:
  device lock + Keyguard confirmation, 12-character passphrase minimum for new exports, and for
  a full-mode signing wallet an unlocked wallet with a fresh passphrase window (voting-only and
  external wallet files need the Keyguard confirmation only; the wallet state is read off the
  UI thread; the pre-Keyguard and post-Keyguard gates are separate); `BackupZip` holds the
  allowlist (no tokens, P2P identity, `run/voter.addr`, `run/app-lock.json` or `run/machine-id`)
  and the freshness rules (install.json fresh:true — rewritten fresh:false on an in-place app
  update; legacy voter.json without `ever_issued` only with a floor-less single header line;
  data/voter/* is signing state; every archive entry read through a 128 MiB decompressed cap).
  Restore is two-phase (`readRestorePlan` → `NodeService.quiesceForRestore`
  under the watchdog lock → `applyRestore`), quarantines journals/staking keystore/LAN pairing
  (the pairing file's own address, or `run/voter.addr` in older backups) under
  `run/previous-device/restore-<stamp>/backup/` (this device's own voter identity
  `voter.key`/`voter.json`, journals, lock files and wallet journals under `.../local/`), plants
  `run/restore.pending.json` before any live file and requires a device-credential activation
  (`activateRestore`) before signing; activation copies the quarantined backup vote journals to
  `data/voter/votes.old` / `data/wallet/z0-wallet.votes.old` (from the backup's live journal
  name, or from `backup/<live>.old` when a backup was taken from a restored device; never
  overwriting an existing live journal or `.old`) so the new journals import the previous vote
  history (R3); `recovery.json` records the `.old` files actually present after activation.
  Backups also carry `run/migration-v3.json` (the install origin record; no secrets); a restore captures the restored backup's install/migration records before rewriting `run/install.json` (`{"fresh":false,"origin":"fresh"|"upgrade"}`) and applies the legacy config rules only when the backup does not prove a fresh v3 origin (`BackupManager.applyLegacyConfigRules(b, v3Origin)`). Backups include `data/voter/votes.old` when present (kept quarantined on restore like the
  wallet `.old`), and exporting a backup is refused while a restore is pending (the restored
  vote journals are still quarantined). While the marker exists `NodeService` starts `z0d`
  without `--voter`, stops any `z0-voter`, and the dashboard (`wallet.rs`) reports
  `restore_pending` and refuses the staking daemon (both the daemon action and the
  `staking-daemon` command, without leaving `daemon_starting` set). One-time sensitive job outputs use the native
  `copySensitive` clipboard helper (`EXTRA_IS_SENSITIVE` on Android 13+, cleared after 45 s; on
  pause only when readable, otherwise the 45 s timer clears it) instead of generic
  Copy/Download; the browser fallback is an armed two-click confirm on the same button.
  One-time secret overlays (recovery phrase, backup + recovery key, view key, voter setup,
  pairing code) request native screen protection (`Z0Native.setSensitiveScreen`) while open.
  The voter pairing code requires the unlocked wallet and a fresh passphrase confirmation; the
  in-memory passphrase confirmations are throttled (5 free failures, progressive delays, 300 s
  lockout after 10, persisted in `run/wallet.authguard.json`) and serialized (the delay sleeps
  with the wallet state mutex released; the throttle/lockout is re-evaluated after the sleep
  before comparing, so concurrent requests cannot bypass it). Request bodies are capped (16 KiB
  for `/login`, 2 MiB otherwise) and JSON nesting is bounded at 64 containers.

## v3.2.0 additional scope (release-checks backend wiring)

- **Automatic staking — approval mode only.** `dashboard/src/autobond.rs` is wired into
  `main.rs` (`/api/autostake/*`, persisted state `run/autostake.json`). Unattended bond-only
  signing while spending is locked is **not** supported: the owner ML-DSA-87 spending keys are
  sealed by the passphrase, the restricted attestation keystore key cannot spend and
  `z0-wallet-rpc` has no bond method or scoped capability, so no locked signer exists and
  restricted mode stays disabled. While locked, the engine evaluates conservative inputs (a
  watch-Live full-view snapshot, or only an unlocked wallet with a synced node, zero lag, no
  sync error and the balance at the current node tip; a locked wallet without a live snapshot is
  never fresh) and queues **one** durable proposal (`Approval required`) when confirmed
  spendable ≥ 110 Z0. The threshold uses confirmed spendable only (≥ 110 Z0 triggers; the bond
  is always exactly 100 Z0 with a zero-fee plan, the fee limit is capped at 10 Z0, and the
  remainder and fee disclosure rules are unchanged).
  After owner fresh authentication and an unlocked wallet, `approve/prepare` refreshes the plan
  with a read-only `stake --dry-run` preview and records the prepared flags; `approve/commit`
  rebuilds the inputs, refuses with `inputs changed; fresh authentication and confirmation
  required` if the digest (spendable, fee limit, term, wallet identity or chain tip) changed,
  persists the durable Submitting intent **before** starting the normal wallet stake job
  (`stake --amount 100 --max-bonds 1 --fee 0 --send-fee 0 --max-fee-atoms <approved limit>` with
  server-fixed `--plan-json`/`--result-json` files; same-wallet preparation and merges only when
  the validated plan requires them, client `send_fee`/fee/path fields refused), and relocks the
  wallet when the job ends. A job exit never confirms a bond: the result JSON classifies the
  outcome (bond submitted → Pending; preparation paid without a bond → `prep_paid_bond_missing`;
  clean refusal before broadcast → Failed; ambiguous/missing → Unknown) and `status` /
  `reconcile` mark it Confirmed only when the cached `bonds` list, fetched at/after the
  approval, shows exactly one new exact 100 Z0 bond versus the baseline recorded at commit;
  multiple new bonds stay Pending, and an unresolved intent can be dismissed only with
  server-computed verified evidence (late bonds are archived).
  Authorisations are bound to the stable wallet identity (SHA-256 prefix of the public v2 wallet
  header salt, persisted to `run/wallet.identity` on first unlock; cleared on create/restore
  and after a completed wallet journal recovery, which also pauses automatic staking until
  re-authorised) and fail closed on mismatch, restore pending, recovery or a corrupt state file.
- **Live locked-wallet balances (read-only, full view key).** `dashboard/src/viewwatch.rs` is
  wired into `/api/watch/*` and the additive `status.watch` object (`run/watch.json` settings,
  `run/watch.snapshot.json` device snapshot interface documented in `main.rs`). The dashboard
  never receives the view key through the HTTP API and never signs or spends in this path; the
  Android read-only scanner + Keystore-sealed view material (`ViewVault`) own the secret. The
  status machine exposes Live/Stale/Unavailable/Cached, Green/Yellow/Red indicators, eye rules
  (open only when Live, spending unlocked, screen unlocked, foreground), exact integer atoms
  with per-field provenance, and fails closed on identity mismatch (disabled copy; the sealed
  file is not touched by the dashboard). Enabling/changing the interval requires the fresh-auth
  window; disabling is immediate. **Phase 1 wiring:** `POST /api/watch/enroll` exports the full
  view key into the isolated watch-only wallet `data/watch/z0-wallet.json` and the bridge
  (`Z0Native.watchEnrol`/`watchRevoke`) seals/revokes the watch-wallet passphrase envelope in
  `run/watch.sealed`. `NodeService` owns `WatchMonitor.java`, which drives the pure
  `WatchScanner.java` state machine (`WatchPolicy`, `WatchRpcJson`, `WatchBonds`,
  `WatchLedgerBuilder`, `WatchSnapshotBuilder`, `WatchRpcClient`) and an isolated watch-only
  `z0-wallet-rpc` on 127.0.0.1:9941 (`--sync-every 0`, no prover/auto flags) that reads the
  watch-only wallet and writes `run/watch.snapshot.json` + `run/watch.scan.json` atomically;
  z0d `getinfo.tip` + `getheaders {from:h,count:1}` prove the scan tip (z0d has no
  `getblockhash`; `getheaders` is used only by the scanner over the authenticated local port and
  is not in the dashboard RPC proxy allowlist). The snapshot carries additive `bonds_known` /
  `bond_cache_at` / `bond_cache_height`, `rewards` and `transfers` fields; the status withholds
  bond-derived figures as unavailable when the verified bond cache is missing. The scanner's
  command line is excluded from the hot-wallet process checks (`hotWalletPids`) so restore
  quiesce never mistakes it for a signing operation; `killAll`, migration, `onDestroy` and
  restore quiesce stop the monitor first and `resumeAfterRestore` wakes it.
- **Wallet alert policy and engine.** `dashboard/src/alerts.rs` provides the pure
  private-by-default policy (generic lock-screen text, 10 kinds, dedupe, permission-denied
  in-app history) and the pure detection/outbox state machine (ledger deltas between consecutive
  Live watch snapshots, autostake proposal/confirmed/failed watermarks, monitor
  interruption/recovery with a 600 s yellow grace, bounded outbox with monotonic sequence ids,
  idempotent ack accounting). `main.rs` persists the engine state in `run/alerts.json` (version
  2, 0600, atomic under `ACC_LOCK`, silent baseline on enable/corrupt state) and runs the tick
  from `/api/alerts/outbox`, `/api/alerts/status`, `/api/watch/status` and after
  `/api/autostake/status`; the tick evaluates automatic staking first (outside `ACC_LOCK`) so a
  warranted 100 Z0 proposal is queued and becomes an alert with no UI open. `/api/alerts/status`
  returns history only as generic public title/body per kind (redacted; no amounts, addresses,
  txids or identifiers); `/api/alerts/outbox` (token-authenticated loopback poll) returns the
  deliverable records `seq,id,kind,at,amount_z0`; `/api/alerts/ack` is the idempotent cursor /
  permission-report endpoint. Enabling notifications requires the fresh-auth window; disabling
  and per-category toggles are immediate.
- **Android wallet-alert delivery (v3.2.0 Phase 2).** `WalletAlertsPolicy.java` (pure Java,
  host-tested by `WalletAlertsPolicyTest` 453 checks and `WalletAlertsDeliveryTest` 433 checks)
  parses the bounded `GET /api/alerts/outbox` reply (`parseOutbox`: whitelisted fields only,
  unknown kinds kept and counted `skippedUnknown`, invalid events dropped and counted
  `skippedInvalid`, amounts capped at 40 chars, ≤64 events) and decides delivery (`deliver`):
  per-category toggles, cursor skip (`seq <= lastSeq`), delivered-id dedupe (`DeliveredSet`,
  ≤256 ids), permission-denied events kept in-app only and never retro-posted, poster failure
  counted as not delivered, cursor stops at the last processed event while `more` is true and
  otherwise jumps to `out.seq`; `ackBody` builds the integer/enum-only ack JSON and
  `outboxPath` the poll URL. `NodeService.java` runs the `z0-alerts` poller thread inside the
  foreground service: loopback `GET /api/alerts/outbox?after=<cursor>&limit=16` with the
  `run/dashboard-token` cookie (1.5 s connect / 15 s read timeout, 256 KiB reply cap), posts via
  `WalletAlerts.post`, commits cursor + delivered ids + queued ack seqs to SharedPreferences
  `z0_alerts` BEFORE acknowledging, then `POST /api/alerts/ack` with the device-token cookie and
  the per-dashboard-process `X-Z0-CSRF` token (read from `/` and cached in memory, refreshed
  once on 403; `VoteJournalRecovery.csrfTokenFromHtml`) whenever a delivery/cursor/permission
  change or the 60 s heartbeat requires it. Cadence: 2 s busy, 10 s idle, 30 s without network,
  exponential backoff 10/20/40/60 s on failure with static-only log lines; woken by service
  start (`onStartCommand`), app resume (`DashboardActivity.onResume` → `NodeService.alertsWake`),
  network return, restore resume, migration completion and the `z0-dashboard` spawn; paused by
  `stopForMigration`/restore quiesce and stopped cleanly on `ACTION_STOP`/`onDestroy` without
  losing the cursor. `WalletAlerts.java` keeps the `z0-wallet-alerts` channel
  (`IMPORTANCE_DEFAULT`, `VISIBILITY_SECRET`), adds `systemBlocked`/`canPost`/`permissionState`,
  posts each notification `VISIBILITY_SECRET` with a generic `setPublicVersion`
  (`WalletAlertsPolicy.publicVersion`), generic text when locked at post time, unlocked detail
  otherwise, and a PendingIntent to `DashboardActivity` with `EXTRA_OPEN_ALERTS`. The dashboard
  applies that route only while unlocked (`applyPendingAlertsRoute` via `openTab('settings',
  'alerts')` or the `#/settings/alerts` hash; applied from `onPageFinished`, `hideLock` →
  `recheckMigrationOnResume` and `onNewIntent`; never before the app lock is dismissed).
  UI: Settings → Alerts → Wallet Notifications adds the ten per-category `aswitch` switches
  (`alertCat_<kind>`, grouped Payments / Rewards / Automatic staking / Monitoring; the legacy
  three `.switch` toggles are untouched), the `#alertsBlocked` banner with **Allow
  notifications** (`requestNotifications`) and **Android settings** (`openSecuritySettings`)
  buttons, and the lock-screen privacy note; `window.z0PermRefresh` re-reads
  `/api/alerts/status` so the banner follows the permission reported by the poller ack.
- **Storage Saver contract view.** `/api/storage/forecast` and
  `status.storage_saver.forecast.contract` are mapped by `forecast::contract_eval` from the same
  forecast inputs `/api/status` evaluates (measured physical allocation only in the measured
  estimate state, exact 2-decimal strings, separate conditional projection, never substituted
  for a measurement, no unconditional days left). Existing Storage Saver fields are unchanged.
