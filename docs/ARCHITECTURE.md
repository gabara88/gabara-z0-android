# Architecture

> **v3.0.3 note:** `native/z0` is Z0 v3.0.1 (commit `db20455`; Z0 v3.0.0 `0647314` in app 3.0.0–3.0.2); Android storage changes live in `patches/android-v3-storage.patch` and `android-statements-cache.patch`. `NodeService` runs the resumable, hash-verified asset/config migration (`AssetSync`, `run/migration-v3.json`) before starting the node, reads `z0d: loading blocks N%` for replay progress (`ReplayLog`) and suppresses RPC/stall restarts during a healthy replay; the network bundle ships `network-manifest.txt` (114 files) and `network-legacy.txt` (90 files of the 2.2.0 bundle).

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
│        every 10 s: RPC getinfo (health, height, chain-stall)  → kill z0d if broken             │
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
| `z0d` | `native/z0` + `patches/android-prune-punch.patch` + `patches/android-prune-hardening.patch` + `patches/android-statements-cache.patch` | official node (z0 v2.0.0, patched): P2P `0.0.0.0:9931`, JSON-RPC `127.0.0.1:9930` with bearer token `data/rpc-token`, chain store in `data/`; starts and re-spawns `z0-voter` (loopback endpoint by default) |
| `z0-voter` | `native/z0` (z0-wallet crate) + `patches/android-lock-fallbacks.patch` + `patches/android-journal-safety.patch` | finality voter daemon: `data/voter/voter.key` (0600), vote journal `data/voter/votes` with lock file `votes.lock` (`flock(2)`, kernel-released; no owner file) bound to this installation's `run/machine-id` via `Z0_MACHINE_ID`, `voter.json` with the never-aged `ever_issued` marker, watcher over `z0d.log` |
| `z0-dashboard` | `dashboard/src/` (`main.rs`, `wallet.rs`, `insights.rs`, `ui.html`, `ui.js`, `ui.css`, `ui_icons.svg`, `gabara-wallet-eye.js`, `ui_logo.jpg`; Rust std + `qrcodegen = 1.8.0`) | loopback HTTP server: login (token cookie), `GET /api/status`, `POST /api/control`, v7 UI at `/` (legacy v5 at `/classic`), wallet/staking/voting/rewards/mining endpoints; wallet bridge (`wallet.rs`) orchestrates official `z0-wallet` / `z0-wallet-rpc` / staking daemon; appends one full status JSON line per minute to `logs/soak.jsonl`; storage monitor |
| `z0-wallet`, `z0-wallet-rpc` | `native/z0` (z0-wallet crate) + `patches/android-lock-fallbacks.patch` + `patches/upstream-wallet-rpc-owner-binder.patch` + `patches/upstream-wallet-dry-run-safety.patch` + `patches/upstream-wallet-rpc-flush-save.patch` + `patches/android-journal-safety.patch` | official wallet CLI and hot-wallet JSON-RPC (loopback `127.0.0.1:9940`, token in `run/wallet-rpc-token`), spawned by the dashboard only while the wallet is unlocked; `z0-wallet-rpc` gets PA2 keys/prover when the node offers a payment-air suite; the staking journal (`z0-wallet.json.stakesign`) is created with its restore barrier in one fsynced write and a barrier-less journal gets a barrier on reopen |
| `z0-miner` | `native/z0-Miner` (CPU build) | optional pool miner (`z0-pool/1`), started by `NodeService` only when `run/miner.want` + `run/miner.json` exist and thermal/battery/charging guards allow; off by default |
| `pa2-prover`, `sa2-prover` | `native/z0/circuits/*/pqzk` | payment/stake proving binaries used by `z0-wallet`/`z0-wallet-rpc` (`Z0_PA2_PROVER`/`Z0_SA2_PROVER`, prover slot `run/prover.slot`) |
| `z0-updater` | `dashboard/updater/` | checks GitHub release Atom feeds for z0 / z0-Miner / z0-Wallet every 6 h → `run/updates.json`; `--app` reads the Gabara app release from `run/app-update-source.txt` (a missing file means the default repository `gabara88/gabara-z0-android`; an empty file means cleared) → `run/app-updates.json`, run every 12 h by `NodeService` |
| `NodeService` | `app/src/.../NodeService.java` | foreground service and supervisor (see above); owns storage protection, telemetry, asset extraction, log rotation, control file handling |
| `BootReceiver` | `app/src/.../BootReceiver.java` | starts the service on boot and after an app update |
| `WatchdogReceiver` | `app/src/.../WatchdogReceiver.java` | periodic re-arm alarm |
| `MainActivity` | `app/src/.../MainActivity.java` | native Node screen (the dashboard sidebar entry "Node screen", below System; on phones System → Services → Open node screen): dark cards for node status, synchronisation, storage (with Storage Saver status), battery temperature and background operation; buttons Open control panel / Start node service / Stop all services / Reload control panel; collapsed Advanced section (device, ABIs, PIDs, RPC, loopback URL, hidden-token note, `adb forward`, log paths); reads `run/manager.state` and `run/storage-saver.json`; never shows the dashboard token |
| `DashboardActivity` | `app/src/.../DashboardActivity.java` | in-app WebView control panel: sets `z0dash` cookie from `run/dashboard-token`, loopback-only navigation, `window.Z0Native` bridge (vault + QR scan callbacks via `evaluateJavascript`); device-lock screen (screen off / device lock / leaving the app from the dashboard, the Node screen or the QR scanner; R1: returning from any app-launched system prompt — SAF picker, Keyguard confirmation, Settings, notification permission dialog, the Node screen's battery-optimisation prompt, the QR scanner's camera permission dialog (both report back through `notePromptReauth()`) — re-locks through `RelockPolicy.shouldLockAfterPrompt` unless a Keyguard confirmation just returned RESULT_OK (result delivered before onResume; a ROM delivering it later causes an extra prompt only); the app's own Node screen and QR scanner return without an extra lock; the locked state and the pending-prompt marker (`prompt_pending`) are persisted across an activity relaunch or process restart; recorded even before the WebView exists), scoped `FLAG_SECURE` while locked, while a one-time secret overlay is on screen (`setSensitiveScreen`) or while in the background (`backgroundSecure` set in `onPause`/`onStop` before the super call, R5), Recents snapshot also disabled on API 33+, single-use unseal arming after a verified Keyguard result, `REQ_SEAL` Keyguard prompt before sealing the passphrase |
| `WalletVault` | `app/src/.../WalletVault.java` | optional Android Keystore AES-256-GCM sealing of the passphrase (`run/wallet.sealed`): new `v2:` seals use the auth-bound time-bound Keystore key `z0-wallet-unlock-v2` (usable 30 s after a device-credential confirmation; API 30+ `setUserAuthenticationParameters(30, AUTH_DEVICE_CREDENTIAL \| AUTH_BIOMETRIC_STRONG)`, API 28–29 `setUserAuthenticationValidityDurationSeconds(30)`), legacy `v1:` seals with the non-auth-bound key `z0-wallet-unlock-v1` still open, are labelled as the old format (the bridge exposes `sealedFormat()`) and are upgraded to v2 on the next device-lock unseal or save (a failed migration keeps the v1 file and still returns the passphrase; a screen-lock change does not invalidate v1); a screen-lock change deletes only the unusable v2 sealed file and v2 alias and asks the owner to re-save, a transient Keystore error while unsealing keeps the saved file, and an unusable v2 alias is regenerated on the next save; the app also enforces `armUnseal()` only after RESULT_OK (single-use; `disarmUnseal()` on exit); forget deletes the file and both aliases (`VaultPolicy` holds the pure-Java format/alias rules used by `WalletVault`) |
| `QrScanActivity` | `app/src/.../QrScanActivity.java` | optional camera QR scanner (platform camera NV21 preview + ZXing core 3.5.3 on a background thread), runtime CAMERA permission; when the camera permission dialog actually paused the scanner it reports back through `DashboardActivity.notePromptReauth()` so the dashboard re-locks on return (R1) |

## Data layout (app-private `files/z0/`, i.e. `/data/user/0/com.gabara.z0node/files/z0`)

```text
bin/     z0d z0-voter z0-dashboard z0-updater z0-wallet z0-wallet-rpc z0-miner pa2-prover sa2-prover
         (extracted from APK assets when the APK's lastUpdateTime changes, tracked in run/assets.stamp)
data/    blocks.z0 blocks.z0.statements blocks.z0.prune checkpoint.z0
         genesis.json peers.txt p2p-identity rpc-token installed-releases.json
         voter/{voter.key, voter.json, votes, votes.lock}
         wallet/ (absent in voting-only mode; z0-wallet.json, optional .voter pairing file, export/)
         verifier-cache/ epoch-roots/ payment-suites/ stake-suites/ witness/ archive/
         (genesis.json, payment-suites/, stake-suites/, epoch-roots/ are extracted from the APK
          network bundle only where missing)
logs/    z0d.log service.log dashboard.log updater.log miner.log (trimmed in place when large)
         wallet-rpc.log wallet-daemon.log soak.jsonl (+ soak.jsonl.1 at 5 MB)
         history.jsonl (+ .1) — minute telemetry samples (seeded from soak.jsonl, 2 MB rotation)
run/     dashboard-token dashboard-sessions.json (remembered browser sessions, hashes only)
         manager.state keeper.pid app-version assets.stamp updates.json app-updates.json
         app-update-source.txt app-update-auto app-lock.json perf.json
         storage.history storage.stat storage.alloc.history storage.warn volumes.txt
         [ctl, stopped, user-stopped, low_storage.flag, voter.addr, z0d.json in data/]
         [wallet.mode, wallet.lock_minutes, wallet-rpc-token, wallet.sealed, prover.slot,
          miner.json, miner.want, miner.args, onboarding.json, temporary voter-pairing files]
         [wallet: wallet.want, wallet.sync.json, wallet.opstats, walletjob, job.done, job-<id>.out|.err]
         [v2.2: wallet.bonds.json (cached bonds output), wallet.last-backup, addressbook.json]
         [rc11: install.json (fresh vs existing install), saver.auto.json (Storage Saver decision
          state), storage-saver.json (compact copy for the native screen)]
```

`z0d.json` (operator configuration, read by `z0d` from the data directory) is optional. Gabara
Storage Saver writes its three profile keys (`prune_depth` 20160, `prune_without_finality` true,
`statements_cache_mb` 256) and removes `archive` if it was set on activation or switch ON; switch
OFF removes the three keys (earlier custom values of those keys are not restored). All other
keys are preserved. `run/storage.sim-mb` is an acceptance-test-only hook (see
[USER_GUIDE.md](USER_GUIDE.md#storage-simulation-test-hook)).

## Supervision and recovery

- **Start order**: service starts `z0d` and `z0-dashboard` independently; `z0d` starts `z0-voter`
  and re-spawns it when it exits (2 s pause if it ran ≥ 60 s, otherwise 30 s).
- **Watchdog**: restarts missing processes (rate limit 5 per 10 min per process), kills duplicate
  `z0d` / `z0-voter` / `z0-dashboard` / `z0-miner` processes keeping the oldest process by
  start time (never one younger than 5 s), restarts
  `z0d` if RPC has not answered for ~3 min while the process exists, or if the height has not
  moved for 15 min while the network is up. The optional miner (`run/miner.want` + `run/miner.json`)
  is started only when thermal status < 3, battery temperature < limit (hard ceiling 45 °C) and,
  if charging-only, the device is on USB/AC power; pauses and restarts (rate-limited) are logged.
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
`z0-stop-all` worker thread (never the main thread) and always ends with
`stopForeground(true)` / `stopSelf()` in a `finally` block; `writeMigrationState` and the
unsupported-architecture state write are skipped once stopped, and every `manager.state` writer
is serialized under `SUPERVISE_LOCK` (`writeTextAtomic` also uses a per-call unique `.v3tmp`
name). With this cluster only the native `MainActivity` reads `run/keeper.heartbeat`
(`<epoch_secs> <pid>`, 10 s freshness) for its Background card; the heartbeat writer and the
dashboard `keeper_alive` / `keeper_heartbeat_age_secs` reader arrive with the keeper cluster
(WP2 C2). Until then the dashboard keeps its `run/keeper.pid` + `/proc` probe for
`keeper_alive`, and the native card says "Foreground service not detected yet."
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
{"now":…, "app_version":"2.2.0 (29)", "upstream_z0_version":"v2.0.0", "keeper_alive":true,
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

## Build and patches

- `native/` holds pristine upstream snapshots: z0 `v2.0.0` (`20fab19`), z0-Miner `v1.0.0`
  (`f8e739e`), z0-Wallet `v2.1.0` (`722c0cb`), z0-Voter (`40889d7`).
- `patches/android-lock-fallbacks.patch` adds file-lock fallbacks for Android to the z0-wallet
  crate (used by `z0-voter`, `z0-wallet` and `z0-wallet-rpc`): `os_lock` calls `flock(2)` on the
  open file descriptor on unix (Android and Linux; Rust's `File::try_lock` is unsupported on
  `aarch64-linux-android`) and the std file lock elsewhere; the kernel releases the lock on
  close, crash or SIGTERM and no sidecar files are written (`lib.rs` lint `forbid` → `deny`
  with one audited `#[allow(unsafe_code)]` module).
- `patches/android-prune-punch.patch` adds the Android hole-punch branch, the runtime capability
  probe, truthful reclaimed-byte accounting and tests to `z0-node` (see
  [PRUNING.md](PRUNING.md)).
- `patches/android-prune-hardening.patch` finishes a pending prune journal at the start of every
  pass, retries transient hole-punch probe errors, restores pruned losing-branch bodies from
  stored digests on reorg replay and adds the default-off `--prune-without-finality` option
  (`z0-node`, `z0-ledger`).
- `patches/android-statements-cache.patch` adds the bounded statements cache
  (`--statements-cache-mb N` / `statements_cache_mb`; off by default) to `z0-node` (`z0d`).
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
- `patches/android-log-privacy.patch` (applied last, after `android-journal-safety`; companion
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
- `scripts/build_android.sh` applies the patches (idempotently) and cross-compiles every binary;
  `scripts/build_apk.sh` links the manifest, compiles the Java sources, converts with `d8`,
  aligns and signs the APK (`docs/BUILD_GUIDE.md`).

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
  Backups include `data/voter/votes.old` when present (kept quarantined on restore like the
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
