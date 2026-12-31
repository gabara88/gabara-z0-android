# Troubleshooting

> **v3.0.3 (Z0 core v3.0.1) — one replay after an update.** After a core update (for example 3.0.2 → 3.0.3, or from 2.2.0) the node shows **First replay after the core update N%** in the app and dashboard (recorded once by `run/replay-pending.json` when the update bundles a new core) and does not answer RPC until the replay finishes; a replay after an unclean stop shows **Replaying saved blocks N%** instead. The node reopens the stored chain from the last usable checkpoint (or the whole store when no checkpoint is usable); proofs already verified are not checked again. `logs/z0d.log` shows `z0d: loading blocks N%` and `z0d: checkpoint not used (…); replaying the block store` (a restart checkpoint is bound to the build that wrote it). This is normal once after an update and can take a long time on a tablet; the watchdog does not restart a replay that makes progress. Do not force-stop the app; if Android stops it the replay starts again. The bundled core is the official Z0 v3.0.1 build (`db20455`, reported as `3.0.1 (gdb20455)`; `0647314` / `3.0.0 (g0647314)` in 3.0.0–3.0.2). In v3.0.1 blocks up to 53,000 are checkpoints, so the replay of the stored range is short.
>
> **v3.0.0 — storage settings.** Storage Saver ON = seven days (20,160 blocks); OFF = 2.2.0 stock retention (40,320 blocks, checkpoint only); the one-day profile (2,880) is an explicit choice for fresh installs and in the Storage retention profiles card. A pruning setting alone does not prove space was reclaimed: check **Actual space reclaimed** (measured allocated bytes).

First stop: read `files/z0/logs/service.log` (the app watchdog's decisions) and
`files/z0/logs/z0d.log` (node and voter output).

```bash
adb shell run-as com.gabara.z0node tail -n 60 files/z0/logs/service.log
adb shell run-as com.gabara.z0node tail -n 60 files/z0/logs/z0d.log
adb shell run-as com.gabara.z0node cat files/z0/run/manager.state
```

> These `adb run-as` commands need the debuggable test-signed/sideload build (`dist/apk/z0node.apk`). The
> non-debuggable release-signed APK refuses `run-as`; on it use the in-app screens and
> Settings → Backup & recovery instead.

## The app / service

| Symptom | Cause / fix |
|---|---|
| Service stops after a while, notification gone, node down | Battery optimisation killed the background service. Tap **Allow running in the background** or `adb shell cmd deviceidle whitelist +com.gabara.z0node`. Check One UI *Sleeping apps* does not list Gabara Z0 Node. |
| App says `The node service is starting. State appears here as soon as the first status is written.` | The service has not finished its first tick; wait a few seconds or tap **Start node service**. |
| `LOW STORAGE < 5 GB` in the notification / node stays down | Storage guard tripped: `run/low_storage.flag` exists and free space < 8 GiB. Free space on internal storage (for example, remove old logs, backups, downloads or unneeded files) — the node restarts automatically above 8 GiB. See [PRUNING.md](PRUNING.md) for the long-term fix. |
| Node stopped and will not start | `run/stopped` exists because the node was stopped on purpose (dashboard *Stop node* or `run/ctl stop`). Dashboard **Start node** or `adb shell run-as com.gabara.z0node rm -f files/z0/run/stopped`. Also check `data` directory exists (missing data dir guard: `data dir missing … waiting for the volume`). |
| `z0d restart rate limit reached (5 automatic restarts in 10 min) — waiting N s; manual Start/Restart is not limited` | `z0d` is dying repeatedly: at most **5 automatic restarts in 10 min** (no clear shortcut; the initial start, a manual Start/Restart and a low-storage resume consume no budget and are not counted). The line is logged once per rate-limit window and once when it clears (`z0d restart rate limit cleared — starting z0d again`). The line before in `service.log` tells why (`start z0d failed: …` = binary cannot run, e.g. wrong/partial install; store error in `z0d.log`). Tap **Start node** / **Restart** to retry immediately. |
| `STALL: height N unchanged for 15 min with P peer(s) (O outbound) -> restarting z0d pid N` | Height frozen while the network is up **with a peer**: the restart is peer-gated (outbound ≥ 1, or outbound unknown with at least one peer in total); the watchdog sends z0d one SIGTERM and logs the peers + height. Otherwise (0 outbound, or outbound unknown and no peers at all) the log says `STALL: height N unchanged for 15 min but peers out=… total=… — not restarting; waiting for peers` (at most every 10 min) and the 15-min clock restarts — check Wi-Fi/connectivity. |
| `z0d pid N still stopping … s after SIGTERM (reason) — waiting, no second signal` | A z0d that has not finished its graceful stop 5 minutes after the single SIGTERM (whichever stop sent it: stall, RPC unreachable, ctl stop/restart or low storage). By design z0d is never signalled twice (a second signal would exit at once and risk a half-written store); the watchdog keeps logging every 5 min (serviced once per tick) and does not start another z0d while this process exists. If it never exits, recover with **Stop all services** (or force-stop) and start the app again. |
| `RPC unreachable for 3 min -> restarting z0d pid N` | `z0d` hung; the watchdog sends it one SIGTERM (same single-SIGTERM rule). |
| Overview / native screen shows **Waiting for peers** | The node reports 0 outbound peers (`getinfo` peers.outbound 0): check Wi-Fi/connectivity and the Connected peers row. 0 outbound peers is never reported as synchronized. |
| **Catching up** / **Synchronising…** stays for a while | The local tip is older than 600 s or behind the network — normal after a replay, a cold start or a long outage. Check **Height progress**: if the height keeps advancing, wait. |
| **Sync state unknown** | `getinfo` answers but `getstallreport` failed or returned no top-level tip age / stalled flag (transient, e.g. the node is busy or restarting). The app shows "Sync state unknown" and never "0 s" or "Synchronized"; it clears on the next RPC sample. |
| **Stalled — no progress** | Either the height has been unchanged for 15 minutes (the restart is peer-gated: the watchdog restarts `z0d` only with a connected peer — outbound ≥ 1, or outbound unknown with at least one peer in total; otherwise it logs `waiting for peers`; see the `STALL:` line in `service.log`), or the stall report flags the tip as stalled with a tip age of at most 600 s (for example a finality conflict). Check **Tip older than expected** and the **Stall report detail** row. |
| **Tip older than expected** (`yes`) | `getstallreport.stalled` is true: lane timestamps are late or a finality conflict was reported. This is normal during catch-up (the state is then **Catching up**) unless the height is also frozen; a finality conflict within 600 s shows **Stalled — no progress**. |
| **Replaying saved blocks** after an unclean stop (crash / app killed / Android stopped it) | Unclean stop: z0d reopens the saved blocks from the last usable checkpoint (or the whole store when none is usable) and does not re-check proofs already verified. Wait for it to finish; restarts are paused while it makes progress. A graceful restart opens from the fresh checkpoint and shows no replay. |
| **First replay after the core update** | Shown once when an update bundled a new core (`run/replay-pending.json`, removed when the replay completes) while the replay is running at a 10 s RPC sample; a first replay that finishes before the first sample is not shown and is recorded in `logs/service.log`. Later replays show **Replaying saved blocks**. |
| **Paused — low storage** (node card "Paused — low storage", not "Stopped") | The low-storage hold is active: z0d is stopped to protect your data and the state is `paused` (this wins over offline). Free space to at least 8 GB and the node resumes automatically, or tap **Start node service**. |
| Node screen shows **Stopped** / **Node offline** after Stop all services | Expected: Stop all services writes a terminal stopped state (`stopped: true`, zero PIDs, `sync_state: "offline"`) and removes the keeper files. A `manager.state` older than 45 s, `run/stopped` or `run/user-stopped` is also shown as Stopped/offline and its PIDs are ignored. Tap **Start node service** to start again. |

## Dashboard

| Symptom | Cause / fix |
|---|---|
| Browser shows login page again / `/api/status` 401 | Token rotated, session expired (idle 12 h / absolute 24 h, or logged out), or cookie cleared. Enter the token from the app screen (`run/dashboard-token`). |
| Login is slow after several wrong tokens | Login throttle: each wrong token costs 350 ms, and after 8 failures in 10 minutes each attempt waits 1.5 s. Wait and retry with the right token. |
| Any action returns 403 `csrf` / "Security check failed — reload the page" | The page is stale (dashboard restarted → new CSRF token). Reload the page. Local scripts calling the API must send the `X-Z0-CSRF` token from `<meta name="csrf">` and a loopback Origin. |
| Action asks to re-enter the passphrase ("Confirm it's you") | Fresh authentication (120 s) is required for transfers, stake/unstake/withdraw, claims, backup, phrase/view-key export, pairing changes, showing the voter pairing code and starting the staking daemon. Enter the passphrase (or use device lock). |
| `too many failed passphrase attempts; try again in N s` | Wrong in-memory passphrase confirmations are throttled: 5 free tries, then 1/2/4/8 s delays; 10 failures within 10 minutes lock confirmations for 300 s, and the counter persists across dashboard restarts in `run/wallet.authguard.json`. Wait out the countdown, or lock the wallet and unlock it with the correct passphrase (a full Argon2id unlock clears the counter). |
| `connection lost` (classic page) or `Connection lost — wallet state unknown` (dashboard v7) | `z0-dashboard` restarted (watchdog brings it back in ~2 s); the page reconnects on the next tick. |
| From the PC `http://127.0.0.1:18080/` does not open | Recreate the forward: `adb forward tcp:18080 tcp:8080` and keep the tablet connected. |
| Load average `—` / no IP address | On Android 16 the app sandbox cannot read `/proc/loadavg` or run `ip`; this is expected. CPU %, battery, thermal and RAM are filled from the app's own telemetry. In dashboard v7 the Load average row reads "Not available on the Android app sandbox" and the IP address is omitted (the Network card shows Up/Reachable). |
| Growth shows `Calculating after synchronisation`, `Collecting samples` or `Growth varies` instead of a number | While the node is syncing, measured growth and lifespan are not calculated. Afterwards the Storage Saver card uses measured physical (allocated) growth only: 3 stable samples over at least 20 min are needed (10-minute samples), so it shows `Collecting samples` until then, `Growth varies` when the trend is not steady and `Not growing` when the allocation is flat. The dashboard's logical `blocks.z0` rate uses up to 6 h of per-minute samples (seeded from `soak.jsonl` when available), and the app's `manager.state` logical forecast uses 10-minute samples over up to 6 h. The classic page shows `— (warming up)` until it has enough samples. |
| Charts say "Collecting data" | Normal after the first start: `/api/history` is seeded from `soak.jsonl` and then grows one sample per minute (`logs/history.jsonl`). Hashrate samples exist only while the miner runs; some metrics (network interruptions, restarts) only get a data point when they occur. |
| Log viewer shows "no matching lines" | Clear the search text or set level to "All"; the viewer reads only the last 1.5 MB of the selected whitelisted log. |

## Wallet, staking, miner and QR scanner (v2.2.0)

| Symptom | Cause / fix |
|---|---|
| Wallet tab says "voting-only mode" and has no unlock/create controls | The default mode. Switch in **Settings → Wallet security → Wallet Mode** (full local wallet or external). Nothing is created until you do. |
| `z0-wallet-rpc exited (exit status: 1): … wrong passphrase` | Wrong wallet passphrase (or the wallet file was altered). Try again; the phrase is not recoverable from the app — use the recovery phrase or backup (§RECOVERY.md 5a). |
| `wallet is locked` after some idle time | Idle auto-lock fired (default 15 min; Settings → Automatic wallet lock, 0 = never). Unlock again. |
| `z0-wallet-rpc did not start listening within 25 s` | Another process holds port 9940 or the binary failed early — see `logs/wallet-rpc.log`. Restarting the dashboard stops orphaned wallet processes. |
| `payment prover NOT available` / `transfers disabled: no prover configured` | `pa2-prover`/`sa2-prover` or the `data/payment-suites` / `data/stake-suites` keys are missing, or the node does not offer a PA2 suite (e.g. a dev node). On mainnet the network bundle is extracted from the APK; check `files/z0/bin/pa2-prover` and `files/z0/data/payment-suites/`. |
| Unlock with device lock is missing | It appears after a successful passphrase unlock offers "Remember passphrase" (in-app panel only) and the device has a screen lock (PIN/pattern/password/biometric). Check Settings → Wallet security → Device Lock & Saved Passphrase. |
| Saved passphrase says `the screen lock changed since the passphrase was saved …` | Expected after the device screen lock (PIN/pattern/password, or a lock reset) changed for a `v2:` save: it is sealed by an Android Keystore key bound to the device lock and the change permanently invalidates that key. The app removes the unusable saved passphrase (the wallet file is unaffected); unlock with the wallet passphrase and save it again — if the **Remember passphrase** prompt does not appear, tap **Unlock with device lock** once (it reports the change and removes the unusable save) or **Forget saved passphrase** first. A save from an older version (`v1:`) is labelled as the old format and is not invalidated by a screen-lock change; it is upgraded the next time you unlock with the device lock or save it again. `the device lock was not accepted for the saved passphrase` means the device lock was confirmed but Android did not authorize the saved-passphrase key at that moment (for example the 30 s window expired before the unlock finished): confirm the device lock again or enter the passphrase; the saved passphrase is kept. A cancelled device-lock prompt shows `device lock was not confirmed` and nothing is unsealed. `the saved passphrase could not be opened by the device lock right now — try again, or enter the passphrase` is a temporary Keystore error: retry or type the passphrase (the saved file is kept). `the device-lock key is unusable — clear the saved passphrase and save it again` means the device-lock key could not be recreated: tap **Forget saved passphrase** (or **Unlock with device lock** once), unlock with the passphrase and save it again. Saving asks for the device lock first; when it is cancelled the passphrase is not saved. |
| "Could not start the camera: …" / Scan QR does nothing | CAMERA permission denied or no camera available. Grant it in Android Settings → Apps → Gabara Z0 Node → Permissions, or type/paste the address. Scanning a long address QR needs a close, sharp, steady view. |
| `miner paused: …` in `service.log` (also `miner paused: not charging (charging-only mining) (not running; it starts when the condition clears)`) | A guard paused the miner (thermal status ≥ 3, battery ≥ limit, or not charging with charging-only on), or `run/miner.json` has no reward address. Normal safety behaviour; the Mining page shows **Mining paused.** with the reason, and the miner starts again 10 s after the condition clears (the 10 s guard-resume cooldown is counted from the clear, once per pause). |
| `miner restart rate limit reached — miner exited 5 times in 10 min - next automatic start in W s; press Start to retry now` | The miner exited (or failed to start) 5 times in 10 min; automatic restarts stop for the rest of that window. Press **Start** / **Restart** on the Mining page to retry now (a manual start clears the crash budget and the cooldown). |
| Miner does not start | `run/miner.json` needs a reward address (Mining tab → Save configuration), `z0-miner` must exist in `bin/`, guards must allow it (the Mining page shows the pause reason: thermal, battery, not charging, no telemetry yet, not configured or rate limit) and the first battery/thermal sample must have been taken. Solo mining is not supported on Android. |
| **Update blocked** (node card / migration panel) or a deferred migration | The bundled-file update did not run (`manager.state` `migration_blocked:true`, `migration_reason` says why) and nothing was changed; the node stays stopped until it is resolved. The service is still alive (`run/ctl` works, **Stop all services** still works) and retries every 60 s (blocked) / 15 s (deferred); each retry starts with a clean pending state (the old blocked reason/note is dropped while the attempt runs; the same block is logged once), and it stays fresh (heartbeat and `manager.state` refreshed every 2 s) through the stop wait, staging, renames and verification. Deferred reasons (low storage, a wallet operation running, processes still stopping) carry `migration_note` only (a later deferral clears any earlier blocked flag/reason) and clear on their own. The dashboard ignores `migration_*` from a stale `manager.state` or while `z0d` is running. See [MIGRATION_V3.md](MIGRATION_V3.md). |
| Keeper watchdog shows **unknown (not reported)** | No keeper heartbeat (`run/keeper.heartbeat`) and no `run/keeper.pid` fallback: the dashboard and UI show "unknown (not reported)" in grey, and the Reliability keeper-down counter ignores those samples (it counts only an explicit NOT running). On the Android app the running service always writes a heartbeat every 2 s (also while a pending migration waits and while the loop is parked on an unsupported CPU architecture); "unknown" means an old/empty data directory or a service that has not started yet. An empty or unreadable heartbeat shows "last heartbeat unreadable" (never a null age). |
| After an abrupt app crash the miner keeps hashing | The service stops the miner only on a graceful destroy or Stop all services. After an OOM / native crash the miner may keep hashing until Android restarts the service (`START_STICKY` or the 15-minute watchdog alarm). **Force-stop the app** (Android Settings → Apps → Gabara Z0 Node → Force stop) to stop everything at once. |
| Staking daemon stops when the wallet locks (v2.1.0-rc1 only) | By design in v2.1.0-rc1: attestations need the stake key, the daemon ran only while the wallet was unlocked and auto-lock was suspended. **Since v2.2.0-rc1 (current in v2.2.0)** the daemon uses restricted signing: after start the spending session locks itself (`staking_locked:true`) while the daemon attests; auto-lock and the Lock wallet button apply to spending only and leave the daemon running; only Stop daemon (Stop automatic attestations), switching wallet mode, stopping the app service or an APK install stop it. |
| Wallet shows "Staking active · spending locked" | Expected while the staking daemon runs (since v2.2.0-rc1, current in v2.2.0): the daemon holds only K_s and `z0-wallet-rpc` is stopped. Unlock again to spend; stop the daemon for a full lock. |
| `starting automatic attestations needs explicit consent (consent:true): …` | The API call lacked `consent:true`. Use the consent dialog in Staking & Voting → Start automatic attestations (and complete the fresh-auth prompt). |
| `height NNNNN: bond #0 week 3: node: note is not in the tree at that anchor height (created later)` repeated in `wallet-daemon.log` | Expected for a bond created after the week-3 weekly-key snapshot: the official `z0-wallet staking-daemon` tries to register the week-3 weekly voting key, whose registration context is anchored at epoch 14 (first period height 40,380) — earlier than bond #0's stake note (epoch 15) — so the node correctly answers that the note did not exist yet at that anchor. Per-epoch attestations and rewards are unaffected; the bond is eligible at the next weekly window (week 4 opens at block 60,540). The daemon repeats the line each poll; nothing to fix. |
| `staking daemon did not become ready within 75 s (see the daemon log)` or `staking daemon exited (…)` | The official daemon did not reach its ready markers (`journal opened` / `new anti-double-sign journal` / `restore barrier`) in time or exited. The message includes the log tail; see `logs/wallet-daemon.log` in System → Diagnostics & Logs. Usual causes: wrong passphrase, or another staking daemon already running for this wallet (its anti-double-sign journal is locked; kernel locks cannot go stale after a crash or SIGTERM). |
| Voter pairing fails | Check the voter endpoint is loopback (`127.0.0.1:39771`) and `z0-voter` is running; the journal lock refuses a second voter. See `logs/z0d.log` / the job error. |
| `get_reward_account` shows `supported: false` | The local node does not support the reward-account RPC (seen on the dev node). Claiming is unavailable there; on mainnet check the job error. |

## Node and chain

| Symptom | Cause / fix |
|---|---|
| Height stays behind the tip, peers 0 | Wi-Fi down or no internet: `service.log` shows `network lost`/`available`. Check the Wi-Fi network; the node reconnects by itself when the network returns (no restart needed). |
| `peer … is full; trying the peers it named` in `z0d.log` | Normal peer discovery chatter when many peers are full. |
| `z0d: voter stopped (signal: 9 …)` then a pause | `z0-voter` was killed or crashed; `z0d` re-spawns it after 2 s (ran ≥ 60 s) or 30 s. The kernel released the dead voter's journal lock; the new voter takes it. |
| Voter not running although `z0d` is up | Wait a few seconds after a `z0d` start — `z0d` spawns the voter after the node is ready; on a slow store open this can take 10–20 s. Check `z0d.log` for `voter in …` and `z0-voter` errors. |
| `vote journal: locked: another voting duty uses this journal` | A second voter was started on the same directory. Only one is allowed; the watchdog also kills duplicates. |
| `z0d: proof pruning skipped: hole punching releases no space on this file system` | Expected on filesystems without hole punching (e.g. exFAT/FAT). The node does not rewrite records there. See [PRUNING.md](PRUNING.md). |
| `z0d: dropped the proofs of N stored blocks but the file system released no space` | Punching was refused at runtime (unexpected on F2FS/ext4). Records are now digest-form; space was not freed. Check `df` and the filesystem. |
| Store errors (`corrupt`, `bad data`, `panic`) in `z0d.log` | Stop restarting loops first; follow [RECOVERY.md](RECOVERY.md). Keep `blocks.z0` and `blocks.z0.prune` for diagnosis. |

## Updates

| Symptom | Cause / fix |
|---|---|
| **Update source not configured.** in Settings → Updates | The source was cleared (an empty `run/app-update-source.txt`). Enter `gabara88/gabara-z0-android` (the default) or another `owner/repo` or GitHub URL and tap **Save**. |
| `Signature verification failed` / `INSTALL_FAILED_UPDATE_INCOMPATIBLE` on install | The APK is signed with a different key than the installed app. Use the same keystore, or back up data and uninstall first (this deletes app data — see [RECOVERY.md](RECOVERY.md)). |
| `update_android.sh --deploy` returns 3 | Candidate was installed, failed the health checks, and the previous APK was restored automatically (`ROLLBACK OK` in the output, entry in `dist/apk/update-history.log`). The tablet runs the old version again. |
| Returns 4 | Rollback itself failed — the node did not come up after reinstalling the backup. Inspect `service.log`/`z0d.log`; the APK backup is in `dist/apk/backups/`, install it with `adb install -r -d`. |
| Returns 2 | `pm install` rejected the APK; the old version is still installed and running. |
| `GRACEFUL STOP FAILED` | `z0d`/`z0-voter` did not exit within 120 s of `run/ctl stop`; nothing was installed. Check for a stuck node and retry. |

## Logs and diagnostics to collect

```bash
adb shell run-as com.gabara.z0node cat files/z0/run/manager.state
adb shell run-as com.gabara.z0node tail -n 200 files/z0/logs/service.log
adb shell run-as com.gabara.z0node tail -n 200 files/z0/logs/z0d.log
adb shell run-as com.gabara.z0node tail -n 10 files/z0/logs/soak.jsonl
```

These raw files are app-private. Apart from the pairing-code scrub below, the app does not
rewrite raw log files on disk. On Android z0d no longer writes the voter pairing code to
`logs/z0d.log` (`NodeService` sets `Z0_NO_PAIRING_CODE_LOG=1`, so z0d logs only
`voter fingerprint <fp> (pairing code hidden from logs; show it in the dashboard in full wallet mode: Staking & Voting -> Voting -> Show pairing code)`
at voter-key creation; the pairing code is shown only through full wallet mode → Staking &
Voting → Voting → Show pairing code, which requires the unlocked wallet and a fresh passphrase
confirmation). Logs written by earlier versions may still contain a pairing code: before
starting z0d, `NodeService` rewrites `logs/z0d.log` in place replacing every `z0v1:…` code with
`z0v1:[redacted]`. Raw logs may still contain other diagnostic text (peer addresses, job errors,
wallet/daemon output); redact tokens (dashboard token, RPC token, session cookies, Bearer
headers), any pairing codes and personal addresses before sharing logs publicly. The in-app
**System → Diagnostics & Logs** viewer and its "Download log text" button only ever receive text
that is already redacted (the exact current tokens plus `z0dash=`, `Bearer`, `token=` and `z0v1:`
patterns, including bracketed IPv6 voter addresses) — raw files on disk are never exposed
through the dashboard APIs.
