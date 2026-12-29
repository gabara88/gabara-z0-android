# Architecture

Gabara Z0 Node is an Android app that supervises the unmodified official Z0 node software plus
this project's dashboard and updater. Everything runs as the app's own Linux user (uid of
`com.gabara.z0node`) from the app's private storage; no root is needed.

```text
┌──────────────────────────── Android app process (com.gabara.z0node) ───────────────────────────┐
│  MainActivity (status screen, battery exemption, open control panel / dashboard)               │
│  DashboardActivity (WebView → http://127.0.0.1:8080, cookie set in-process, loopback only)     │
│    └─ window.Z0Native bridge → WalletVault (Android Keystore) · QrScanActivity (ZXing camera)  │
│  BootReceiver (BOOT_COMPLETED, QUICKBOOT_POWERON, MY_PACKAGE_REPLACED → start service)         │
│  WatchdogReceiver (AlarmManager every 15 min → re-arm service)                                 │
│  NodeService  (foreground service, START_STICKY, partial wake lock + high-perf Wi-Fi lock)     │
│    └─ watchdog loop, every 2 s:                                                                │
│        run/ctl (start|stop|restart|miner-start|miner-stop|miner-restart) · kill duplicates     │
│        start missing z0d / dashboard / (optional) z0-miner with thermal/battery/charge guards  │
│        every 10 s: RPC getinfo (health, height, chain-stall)  → kill z0d if broken             │
│        every 30 s: thermal / battery / free space / CPU / uptimes → run/manager.state          │
│        storage tiers 30/20/10/5 GB · graceful stop < 5 GB · resume ≥ 8 GB                      │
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
| `z0d` | `native/z0` + `patches/android-prune-punch.patch` | official node (z0 v2.0.0): P2P `0.0.0.0:9931`, JSON-RPC `127.0.0.1:9930` with bearer token `data/rpc-token`, chain store in `data/`; starts and re-spawns `z0-voter` (loopback endpoint by default) |
| `z0-voter` | `native/z0` (z0-wallet crate) + `patches/android-lock-fallbacks.patch` | finality voter daemon: `data/voter/voter.key` (0600), vote journal `data/voter/votes` with lock file and owner pid, watcher over `z0d.log` |
| `z0-dashboard` | `dashboard/src/main.rs`, `src/wallet.rs`, `src/ui.html` (Rust std + `qrcodegen`) | loopback HTTP server: login (token cookie), `GET /api/status`, `POST /api/control`, v6 UI at `/` (v5 at `/classic`), wallet/staking/voting/rewards/mining endpoints; wallet bridge (`wallet.rs`) orchestrates official `z0-wallet` / `z0-wallet-rpc` / staking daemon; appends one full status JSON line per minute to `logs/soak.jsonl`; storage monitor |
| `z0-wallet`, `z0-wallet-rpc` | `native/z0` (z0-wallet crate) | official wallet CLI and hot-wallet JSON-RPC (loopback `127.0.0.1:9940`, token in `run/wallet-rpc-token`), spawned by the dashboard only while the wallet is unlocked; `z0-wallet-rpc` gets PA2 keys/prover when the node offers a payment-air suite |
| `z0-miner` | `native/z0-Miner` (CPU build) | optional pool miner (`z0-pool/1`), started by `NodeService` only when `run/miner.want` + `run/miner.json` exist and thermal/battery/charging guards allow; off by default |
| `pa2-prover`, `sa2-prover` | `native/z0/circuits/*/pqzk` | payment/stake proving binaries used by `z0-wallet`/`z0-wallet-rpc` (`Z0_PA2_PROVER`/`Z0_SA2_PROVER`, prover slot `run/prover.slot`) |
| `z0-updater` | `dashboard/updater/` | checks GitHub release Atom feeds for z0 / z0-Miner / z0-Wallet every 6 h → `run/updates.json` |
| `NodeService` | `app/src/.../NodeService.java` | foreground service and supervisor (see above); owns storage protection, telemetry, asset extraction, log rotation, control file handling |
| `BootReceiver` | `app/src/.../BootReceiver.java` | starts the service on boot and after an app update |
| `WatchdogReceiver` | `app/src/.../WatchdogReceiver.java` | periodic re-arm alarm |
| `MainActivity` | `app/src/.../MainActivity.java` | status text from `run/manager.state`, token display, buttons (open control panel / browser) |
| `DashboardActivity` | `app/src/.../DashboardActivity.java` | in-app WebView control panel: sets `z0dash` cookie from `run/dashboard-token`, loopback-only navigation, `window.Z0Native` bridge (vault + QR scan callbacks via `evaluateJavascript`) |
| `WalletVault` | `app/src/.../WalletVault.java` | optional Android Keystore AES-256-GCM sealing of the passphrase (`run/wallet.sealed`), Keyguard device-credential gate for unseal, forget |
| `QrScanActivity` | `app/src/.../QrScanActivity.java` | optional camera QR scanner (platform camera NV21 preview + ZXing core 3.5.3 on a background thread), runtime CAMERA permission |

## Data layout (app-private `files/z0/`, i.e. `/data/user/0/com.gabara.z0node/files/z0`)

```text
bin/     z0d z0-voter z0-dashboard z0-updater z0-wallet z0-wallet-rpc z0-miner pa2-prover sa2-prover
         (extracted from APK assets when the app version changes)
data/    blocks.z0 blocks.z0.statements blocks.z0.prune checkpoint.z0
         genesis.json peers.txt p2p-identity rpc-token installed-releases.json
         voter/{voter.key, voter.json, votes, votes.lock, votes.lock.owner}
         wallet/ (absent in voting-only mode; z0-wallet.json, optional .voter pairing file, export/)
         verifier-cache/ epoch-roots/ payment-suites/ stake-suites/ witness/ archive/
         (genesis.json, payment-suites/, stake-suites/, epoch-roots/ are extracted from the APK
          network bundle only where missing)
logs/    z0d.log service.log dashboard.log updater.log soak.jsonl
         wallet-rpc.log wallet-daemon.log miner.log (+ .1 rotations)
         history.jsonl (+ .1) — Phase 18 minute telemetry samples (seeded from soak.jsonl, 2 MB rotation)
run/     dashboard-token manager.state keeper.pid app-version updates.json storage.history storage.stat
         storage.warn volumes.txt [ctl, stopped, low_storage.flag, voter.addr, z0d.json in data/]
         [wallet.mode, wallet.lock_minutes, wallet-rpc-token, wallet.sealed, prover.slot,
          miner.json, miner.want, onboarding.json, temporary voter-pairing files]
         [v2.2: wallet.bonds.json (cached bonds output), wallet.last-backup, addressbook.json]
```

`z0d.json` (operator configuration, read by `z0d` from the data directory) is optional and not
created by the app. `run/storage.sim-mb` is an acceptance-test-only hook (see
[USER_GUIDE.md](USER_GUIDE.md#storage-simulation-test-hook)).

## Supervision and recovery

- **Start order**: service starts `z0d` and `z0-dashboard` independently; `z0d` starts `z0-voter`
  and re-spawns it when it exits (2 s pause if it ran ≥ 60 s, otherwise 30 s).
- **Watchdog**: restarts missing processes (rate limit 5 per 10 min per process), kills duplicate
  `z0d` / `z0-voter` / `z0-dashboard` / `z0-miner` processes keeping the lowest pid, restarts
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
- **Storage protection**: free space is sampled every 30 s; tier warnings at 30/20/10/5 GB (once
  per crossing, re-armed 1 GB above the tier); below 5 GB a `low_storage.flag` is written and
  `z0d` receives one `SIGTERM` (its graceful stop: peers dropped, node lock taken, vote journal
  flushed). `z0d` stays down while the flag exists and free space is below 8 GB; it starts again
  automatically once free ≥ 8 GB.
- **Controls**: the dashboard writes `start` / `stop` / `restart` / `miner-start` / `miner-stop` /
  `miner-restart` to `run/ctl`; the service consumes it within 2 s (stop writes `run/stopped` and
  sends `SIGTERM`; start removes it). Wallet mode is controlled in Settings (`run/wallet.mode`),
  not through `run/ctl`.

## Telemetry and the 24-hour record

`run/manager.state` is rewritten every 30 s by `NodeService`: pids, `rpc_ok`, height, `net`,
restart count, thermal status, battery temperature, free MB, the storage estimate
(`data_mb`, measured `mb_per_day`, `days_left`, `days_to_stop`, timestamps), `app_version`, node
CPU %, battery level/status/power source, system uptime and per-process uptimes.

The dashboard's status builder combines its own reads with `manager.state` (because the Android
16 app sandbox cannot read `/proc/stat`, `/proc/uptime`, `/proc/loadavg` or run `dumpsys`), and
appends one full status JSON object per minute to `logs/soak.jsonl` (rotated at 5 MB):

```json
{"now":…, "app_version":"2.0.0-rc1 (10)", "upstream_z0_version":"v2.0.0", "keeper_alive":true,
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

`storage.mb_per_day` (manager.state) and `storage.growth_mb_per_day` (dashboard) are measured:
the app from 10-minute data-dir samples over up to 6 h, the dashboard from per-minute
`blocks.z0` size samples (up to 6 h, seeded from `soak.jsonl`, so it warms up after a restart).
Before enough samples exist a default of 6,500 MB/day is reported as `rate_src:"default"`.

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
(`sessions`: random 128-bit id → created/last-used, idle 12 h, absolute 24 h), a per-process CSRF
token substituted into the page (`compose_ui`: `ui.html` + `ui.css` + `ui_icons.svg` + `ui.js`),
and a login failure window. All non-GET `/api/*` requests must carry `X-Z0-CSRF` and pass the
loopback Origin check. Sensitive wallet operations go through `wallet::require_fresh`
(120 s window opened by unlock or `/api/auth/fresh`). The UI polls `/api/status` every 5 s and
`/api/history` every 60 s and pauses while the page is hidden.

**Storage Saver backend (rc11, `main.rs`).** `Base.saver_lock` serialises one evaluation
(`saver_tick`) per `/api/status` call; observations come from `run/install.json` (fresh vs
existing installation, written once by `NodeService`), the node RPC (`getstallreport` tip age
and stalled flag, height, peers), `wallet.busy_job`, the voter process and the mtime of
`data/voter/votes`, and the configured/running prune policies already parsed for the storage
status. Decision state persists in `run/saver.auto.json` (atomic). The evaluation verifies a
sustained caught-up sync (600 s, advancing height, gaps ≤ 180 s) before merging the saver
profile into `data/z0d.json` and requesting at most two graceful restarts via `run/ctl`
(deferred on wallet/voting activity, 300 s confirmation window, 120 s minimum interval).
`/api/status` exposes `storage_saver` and `storage.sync_phase`; `POST /api/storage/saver`
records the user's ON/OFF decision (disable removes the profile keys and restarts once if the
running node still prunes); `run/storage-saver.json` is the compact copy for the native startup
screen. `NodeService` writes `run/install.json` once and no longer fabricates a 6,500 MB/day
growth fallback; `MainActivity` renders status cards, and `app/res/` supplies the adaptive
launcher icon and `AppTheme` compiled by `scripts/build_apk.sh`.

## Build and patches

- `native/` holds pristine upstream snapshots: z0 `v2.0.0` (`20fab19`), z0-Miner `v1.0.0`
  (`f8e739e`), z0-Wallet `v2.1.0` (`722c0cb`), z0-Voter (`40889d7`).
- `patches/android-lock-fallbacks.patch` adds file-lock fallbacks for Android to the z0-wallet
  crate (used by `z0-voter`).
- `patches/android-prune-punch.patch` adds the Android hole-punch branch, the runtime capability
  probe, truthful reclaimed-byte accounting and tests to `z0-node` (see
  [PRUNING.md](PRUNING.md)).
- `scripts/build_android.sh` applies the patches (idempotently) and cross-compiles every binary;
  `scripts/build_apk.sh` links the manifest, compiles the Java sources, converts with `d8`,
  aligns and signs the APK (`docs/BUILD_GUIDE.md`).

## Security posture (summary)

- Only the P2P port is exposed on network interfaces; dashboard, node RPC, wallet RPC and voter
  listen on loopback.
- Default mode is voting-only: no spending keys or wallet data on the tablet. Wallet modes
  (full / external watch-only) are opt-in; the passphrase is memory-only, zeroized on lock, never
  logged; the optional Keystore vault stores ciphertext only and requires the device lock to
  unseal.
- Tokens and keys live in app-private files; see [SECURITY.md](SECURITY.md).
