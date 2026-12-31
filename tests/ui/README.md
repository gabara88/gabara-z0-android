# UI and API test harness

These tests exercise the **real** dashboard (the composed `ui.html` + `ui.css` + `ui.js` +
`ui_icons.svg` served by `z0-dashboard`) against a **fixture backend**, the real host-built
`z0-dashboard` binary, and the pure-Java helpers from `app/src`. They never touch the tablet,
the live node database, the wallet files or the real network; every financial action ends at the
fixture's canned job output.

| File | Purpose |
|---|---|
| `fixture_server.rs` | Single-file Rust (std only) HTTP server on `127.0.0.1:18120`. Serves the composed UI and a deterministic fixture API: `/api/status` (patched from `fixtures/status.json`), `/api/history`, `/api/logs`, `/api/wallet/*` (RPC reads, jobs, `cmd`, `fresh`, `unlock`/`lock`/`mode`), `/api/auth/fresh`, `/api/auth/token`, `/api/auth/regenerate`, `/api/app-lock`, `/api/app-update` (+ `/source`, `/auto`, `/check`), `/api/addressbook`, `/api/node/rpc` (getstakinginfo/getfinality/getvotekeys), `/api/miner/config`, `/api/onboarding`, `/api/perf`, QR SVGs, `/brand/logo.jpg`. `/api/wallet/cmd` mirrors the bridge and CLI rules: `dry` only for `send\|stake\|unstake\|consolidate`, `dry_run:true` on any other command (including `voter-code`, `create`, `create-watch`, `restore` and `staking-daemon`) refused before anything runs, `consolidate` needs fresh auth unless dry; stake flag validation (`resume` with `denomination`, `reconcile_existing`/`resume_existing` without `resume` or together) and a resume with no queue (`pass --amount or --denomination (no stake queue to resume)`); `GET /__state?stakequeue=1\|0` switches an unfinished stake queue on/off and `stakeambig=1\|0` makes the queue ambiguous with a live bond #0 of 100 Z0 (a plain `resume` is refused with the CLI's `already holds bond(s) of a queued denomination` error, `reconcile_existing` previews the removal and a real job clears the queue without a bond, `resume_existing` previews/creates the queued bond anyway); the `bonds` output gains `pending stake queue: 1 bond(s) not created yet: 1 x 100.00000000 Z0` while queued; a stake without `resume` (amount OR single denomination) is refused with the CLI's stake-queue error; actions `cmd:stake:resume:dry` / `cmd:stake:resume`, `cmd:stake:resume:existing[:dry]` and `cmd:stake:resume:reconcile[:dry]`. WP2 C3 adds `phys=tiny|flat` (fractional measured physical forecast and a flat forecast), `punch=unknown|false` (tri-state hole-punch probe) and `migration=note` (a persisted run/migration-v3.json marker not complete with a recovery note). State is switched with `GET /__state?set=full\|locked\|restricted\|voting-only\|votingonlywallet\|external\|nowallet\|mining\|wizard\|fresh\|syncerror\|stale\|restoredpending\|empty&fresh=<seconds>&lock_minutes=N&history=empty`; rc11 adds `saver=active\|waiting\|pending\|error\|disabled-user\|disabled-on\|base` (synthetic `storage_saver` object and matching storage fields / `sync_phase`; `set=fresh` arms `waiting`), `POST /api/storage/saver` (`{"enabled":bool}` → 400 without the field, enables → `pending` + action `storage_saver:on`, disables → `disabled-user` + action `storage_saver:off`); rc10.1 adds `slow=0\|1` (a job that stays running and reports live stage/percent/bond progress until released), `busy=<id>&busyname=&busystage=&paused=1\|0` (synthetic busy/paused status), `GET /api/wallet/jobs`, live `/api/wallet/job` fields and the rc10.1 `/api/status` progress/`op_stats` fields. Enforces the same auth rules as the real dashboard: sessions, CSRF on POST, fresh-auth (120 s window) for sensitive RPC/CLI/daemon start, consent for `staking-daemon`, wallet-mode gating. |
| `fixtures/` | Fixture data for the fake backend. Wallet addresses, balances, transfers and bonds are **synthetic placeholders** (addresses contain `fixture`; **no real wallet data, tokens, keys or passphrases** — the fixture tokens are obviously fake `f1c7…` test values): `/api/status` snapshots (wallet flags patched per state), compact history points (synthetic device-health telemetry — CPU, memory, battery, storage; no wallet data), `z0-wallet bonds` output (5 × 100 Z0 bonds: 3 active, 2 pending), `z0-wallet-rpc` / `z0d` RPC responses with the same shapes as the real outputs, and sample logs for the log viewer. |
| `selftest.js` | **473-step** UI self-test injected through the page with `?selftest=1&shot=1`. Drives navigation, every sub-tab, wallet (receive/request QR, address modal — **rc6:** Copy full address label, Copy short address button, Show full QR code → "Full QR code" view, Hide QR button and clicking the QR code itself both close it and return to "My address" — send modal + **rc7:** Send Z0 shows the "Available balance" strip with the spendable 10.00000000 Z0 (not the 13.46000000 total) and "—" when the balance is unknown — send dry-run → confirm → fresh-auth wrong/right, address book add/delete, backup, lock, unlock), staking (donut, 5 bond cards, unbond/stake/manage previews — **rc7:** the Stake Z0 modal shows the same available spendable balance — voting, network, advanced log, daemon stop + consent start + restricted-mode unlock), rewards, mining (real hashrate formatting), node/storage/pruning/updates, system resources/services/diagnostics search + level + file filter, all 13 Settings sub-tabs incl. **Access & security** (token show/hide/copy/regenerate, device-lock toggle, Stop All Services), **Updates** (cleared source → save GitHub source → check → version/notes/download size → wallet-busy install guard → auto toggle), **Full App Backup**, theme toggle, alert toggles, lock minutes, the **5-step first-run wizard** on an existing installation and on a fresh installation (with a stubbed `Z0Native` bridge), and every state variant (locked, restricted, voting-only, external, no-wallet, empty history, fresh). **rc10 (238 steps, +11 vs rc9's 227):** wallet sync error/stale/last-success banner, prover readiness card, Send/Stake confirm disabled with a stated reason until Preview succeeds, input-change invalidates the preview and re-enables after a new Preview, inline invalid-amount preview errors, single-denomination dry-run safety warning, and Send button stays clickable when locked (opens the unlock flow). **rc10.1 (260 steps, +22 vs rc10's 238):** persistent wallet-operation card with stage chips, live elapsed timer, device-history ETA, genuine progress bar (multi-bond stake and upstream `~42%` send), all six multi-bond counters, Hide/navigation/browser-refresh restore via `/api/wallet/jobs`, paused-daemon label instead of Stopped, no duplicate red busy warning, clean completion without red banner (log folded into details), no duplicate stake command, automatic balance/transfer/bonds refresh, and stale-busy preview → Confirm enable for both Send and Stake. **rc10.2 (293 steps, +33 vs rc10.1's 260):** animated wallet status eye inside the Verified Holdings/hero rings (black interior, white G closed-only, open on confirmed unlock, closed locked/failed-unlock/attest-only/busy-paused, repeated polls without rAF, rapid changes, lost connection + reconnect, background close + refresh-before-reopen, fresh mount without animation, teardown, low-profile/reduced-motion snap, state mapping) and **Gabara Storage Saver** (stock Disabled card, Active without finality + separate Network finality · Inactive, Active with finality, Restart required, partial cache mismatch, Cache only, unavailable telemetry, real prune failure, unsupported filesystem, stopped, paused, waiting for eligible blocks, insufficient/variable samples with projection labels, accessible labels, expandable How pruning affects recovery with exact flags/keys/eligible height, Pruning tab, restore). **v2.2.0 (301 steps; rc11 added +7 vs rc10.2's 293 and rewrote the storage/saver steps; v2.2.0 adds the simulated v2.2.1 release with download size and the wallet-busy install guard):** five-state Storage Saver card (`data-saver-state`/`data-saver-dot`/`data-saver-sub`, 🟢 Active, 🔵 Waiting for initial sync with "Calculating after synchronisation" and no 6.5 GB copy, 🟡 Activation pending, ⚪ Disabled, 🔴 Error), permanent switch in Node & Storage → Storage, Node & Storage → Pruning and Settings → Storage (aria-checked, confirm dialog text, cancel sends nothing, enable → pending `storage_saver:on`, disable → disabled `storage_saver:off`), fresh-install waiting default, ten labelled metrics (physical blockchain size, actual space reclaimed, measured daily growth, projected growth labelled as projection, logical growth separate), wizard flicker guard (same `.wiz-modal` DOM node across status polls, skip-confirm cancel restores the single wizard, progress cookie `z0wiz`, completed-setup cookie), mobile Settings navigation class, version strings 2.2.0 (29) and simulated v2.2.1, device sizing and settings storage. **WP2 cluster C1 (44 new steps in total, 433 steps: 25 from C1 + 19 from its adversarial review):** one D1 sync state — the Overview Node Sync tile and the Node panel chip agree for catch-up / tip conflict / progress stall / no peers / unknown / paused and never say Synchronized; catch-up detail rows (Tip older than expected, Freshest tip lane age, Stall report detail); frozen-height progress stall; finality-conflict stall; Waiting for peers with 0 outbound; unknown stall data never "0s"; Storage card stays Calculating after synchronisation; wallet banner catching-up ("Wallet scan OK") then Wallet synced; voting-only hero "Local chain height"; plain vs first-after-update replay banner (version from core_running_version, last checkpoint wording) and the Overview replay tile; the existing replay, voting-only and node-panel steps updated. **C1 adversarial-review steps (+19):** the 31-row D1 truth table fed directly to the global syncEvaluate() (paused before offline rows, non-finite tip ages = unknown), the literal label map (incl. "Paused — low storage" asserted literally), nodeSyncState() fallback without node.sync_state, every &sync= fixture payload evaluated through syncEvaluate(syncInputsOf()) (paused carries storage_est.low_storage_stop, offline clears the node fields, replaying sets the flag), the &sync= loop now also covers replaying and offline, state-specific wallet banner tails for seven states, state-neutral Height progress wording (never "moving"), and the Reliability "No-progress stall samples" row counting only progress_stalled points (&histprogress=1). **WP2 cluster C2 (24 new steps, total 457):** keeper watchdog tri-state (default running with "3s ago" on the Node panel and Services; `&keeper=unknown` → "unknown (not reported)" in grey and never "NOT running", Keeper-down samples 0; `&keeper=false` → red NOT running + 37s ago; `&keeperhist=down` → Reliability counts the false samples; `&keeperhist=unknown` → 0), "Watchdog restarts (z0d, since service start)" and "0 watchdog restart(s) since service start", CPU source labels (`&cpu=device` "device CPU (all cores)" vs z0d "z0d CPU (one core = 100 %)") and non-clipped charts (`&histcpu=180` → syCpu and ovHealth leftMax ≥ 200), paused miner (`&minerpaused=charging|rate_limited|thermal`: Mining paused banner, "paused · not charging" Miner Process card, rate-limit note, Thermal Protection "Paused (app)"), migration banners (`&migration=pending|blocked` amber "Updating app files" / red "Update blocked" with the note/reason on Node & Storage and Overview, none in the normal state) and the stop-all dialog "bring it back to the screen" wording. **WP2 cluster C3 (12 new steps, total 469):** fractional measured growth and lifespan (`&phys=tiny` → measured growth "Below 1 MB/day" and lifespan "Less than a day", never "Collecting samples" or 0; `&phys=flat` → "Not growing"), tri-state hole-punch probe (`&punch=unknown` → "hole punch unknown (checking)" in the saver details and Database & Filesystem rows while the saver stays Active, never unsupported; `&punch=false` → "hole punch unsupported"), `punchText`, `saverGrowthPhysical`, `saverLifespan` and `saverInfo` function checks (definite false → Error unsupported, null → never unsupported), the 'How pruning affects recovery' equivocation-evidence paragraph, and the update-migration marker banner (`&migration=note` → "Update migration: <note> — Recovery: System → Services → Stop all services, then reopen the app." on Overview and Node & Storage). Writes a JSON report into `<pre id="selftestReport">`. |
| `run_selftest.ps1` | Drives headless Chrome over the DevTools protocol (WebSocket) against the fixture server and saves `selftest-report.json`. Usage: `$sb = [scriptblock]::Create((Get-Content -Raw -Encoding UTF8 tests/ui/run_selftest.ps1)); & $sb -Url 'http://127.0.0.1:18120/?selftest=1&shot=1' -OutFile tests\ui\selftest-report.json`. |
| `capture_screens.ps1` | Captures the **69** application screens into the local, git-ignored `screenshots\v2.2.0\app\` folder (not published) (the 63 rc5 images — desktop dark/light, modals, tablet landscape/portrait, phone portrait/landscape, state variants, Access & security, updates unconfigured/available, wizard steps 2–5, phone access/updates/mining, 8 extra viewport sizes — plus **rc6 shots 64–66**: My address modal desktop, Full QR code view desktop, My address modal phone — and **rc7 shots 67–69**: Stake Z0 modal desktop (Available balance strip), Send Z0 modal phone, Stake Z0 modal phone), checks horizontal overflow at every size and writes `capture-summary.txt`. Pass `-OutDir screenshots\v2.2.0\app` (the first positional argument is `-OutDir`). Wizard/fresh shots clear browser cookies first so the wizard always starts at step 1. |
| `capture_rc10_2.ps1` | rc10.2 focused capture/layout driver (kept for reference): writes 12 sanitized fixture screenshots (eye unlocked/locked tablet landscape dark/light, phone portrait/landscape, Storage Saver active desktop dark/light + tablet portrait, Pruning active desktop dark + phone portrait light) to `screenshots/v2.2.0-rc10.2/`, a 30-check `layout-checks.txt` (5 viewports × dark/light × locked/unlocked eye + active Storage card; zero horizontal overflow, ring/host geometry, black interior, G visibility), 24 captured transition frames in `eye-frames/` and a local `eye-transition-preview.html`. These outputs are generated locally and are not shipped in this repository. Usage: start the fixture server, then `pwsh`/PowerShell `.\tests\ui\capture_rc10_2.ps1`. |
| `capture_rc11.ps1` | rc11 focused capture/layout driver: **33 screenshots + `34-icon-adaptive-preview.png`** into the local, git-ignored `screenshots\v2.2.0\` folder (not published) (overview/saver active states, waiting/pending/error/disabled/off, switch confirm dialog, pruning details, Settings → Storage, mobile Settings navigation at 390/360 + tablet landscape + desktop, wizard fresh welcome + step 2, overview waiting on phone) and **48 layout checks** (settings nav 7 viewports × dark/light: mobile list rows full-width/46 px/19 px icons/one per row + last row scrolls clear of the bottom nav, tablet landscape/desktop pill wrap preserved; Storage Saver card 6 viewports × active/waiting + light + pending/error/disabled: state, chip, dot code point, no overflow, switch 56×48 px touch area, "measured physical" wording, "Calculating after synchronisation", no numeric growth while waiting; wizard live poll check: same `.wiz-modal`/`.overlay` DOM nodes after 6.5 s with ≥ 1 status poll, step kept, cookie `step:1, done:0`; fresh-install waiting). Renders `icon_preview.html` from the same vector paths as `app/res/drawable/ic_launcher_*.xml`. Usage: start the fixture server, then `powershell -File tests\ui\capture_rc11.ps1`. |
| `icon_preview.html` | Static preview page for the launcher icon geometry (circle/squircle/rounded masks, 108 dp canvas + 66 dp safe zone, monochrome layer, 48/32 dp sizes). Preview only, not a device screenshot. |
| `api_smoke.sh` | Black-box HTTP smoke test of the real host-built `z0-dashboard` (debug) in a temporary base directory plus the real host-built `z0-updater`: **328 checks** (+15 from WP2 cluster C3: latest prune line decides `last_prune_error` (error then success clears, success then error keeps it, 'released no space'), and the C3-fix check that the startup statements fill line `z0d: statements index: 3 blocks added` does not clear a standing prune error, `storage.punch_supported` is bool|null (never a string), `punch_supported_unknown`, `prune_running_known:false` and `prune_running_source:"unavailable"` without a z0d, `prune_running_cache_failed:false`, `eligible_height:null` and `core_replay_active:false` without a z0d, `last_prune_error:null` with no prune lines, `storage_saver.state` one of the five states; +24 from WP2 cluster C2: status shape gains `"keeper_alive":null`, `"keeper_heartbeat_age_secs":null`, `"cpu_source":`, `"migration_pending":false`, `"migration_blocked":false`, `"paused":false`, `"stopping":false`; section 6e heartbeat tri-state (fresh → `"keeper_alive":true` + age 2-3 s, stale → `false` + age 30-32 s, no heartbeat + live `keeper.pid` on unix hosts, dead keeper.pid → `false`, none → `null` + null age), a `manager.state` z0d CPU of 138.4 is reported and labelled `z0d` on hosts without `/proc`, while a unix host with readable `/proc/stat` reports the device CPU value labelled `device` (both branches run 2 checks), a pid-mismatched voter uptime sample → `"uptime_secs":null`, `restarts_z0d:0`, `paused_reason`/`paused_detail`/`rate_limited`, and `migration_pending`/`migration_blocked`/`migration_reason`/`migration_note` echoed then default false; +13 from WP2 cluster C1: status fields `node.sync_state`/`caught_up`/`progress_stalled`/`tip_age_secs`/`height_unchanged_secs`/`stalled`, `core_replay_kind`, `wallet.sync.node_sync_state`/`node_catching_up`, `storage.sync_phase:"offline"` without a node, and fresh vs stale (> 90 s) `run/manager.state` replay flags; +41 from the WP1 security hardening cluster and its review fixes: 34 log-redaction checks — `/api/logs` and `/api/status` mask the device token, `z0dash=` cookies, Bearer tokens, `token=<hex>`, hostname and bracketed IPv6 / zone-id `z0v1:` pairing codes, and prune-keyword lines carrying secrets (`last_prune_event`, `last_prune_error`, `storage_saver` detail), keep line numbers/total_lines and return 0 matches for raw-token, IPv6-pairing-secret and prune-bearer searches; 7 body-size/JSON-depth checks — 200-level nested `/login` JSON 400, 17 KB `'{'+'['` body 413 with the server still alive, 2.1 MB `/api/auth/fresh` 413, malformed JSON 400, normal JSON login 303; +7 from the backup/restore and journals cluster: `restore_pending` status field, false/true/false marker checks and the staking-daemon start refusal on a restored installation; rc11: +22 — status fields `sync_phase`, `storage_saver` state/switch_on/profile and 18 checks in section 6b for `POST /api/storage/saver` 400/ok, enable/disable, `storage_saver` shape; rc10.2: +15 — bundled eye component, no demo markup, 13 new storage-policy status fields) covering auth, fresh 64-hex token, login session cookie (64-hex sid), remembered session across a dashboard restart with hash-only persistence, token regeneration invalidating old token + sessions without echoing the new token, CSRF + Origin enforcement (including `/classic` and the legacy WebView token cookie), `/api/auth/token`, `/api/app-lock`, `/api/app-update` (default `gabara88/gabara-z0-android` on a fresh base → source validation/normalisation → auto toggle → check via the real updater → clear), `stop-all` control, status v7 fields, `/api/history`, `/api/logs`, address book validation, bonds cache, fresh-auth refusals, daemon consent/mode/unlock refusals, node RPC whitelist refusal (`getblockinfo`), `/brand/logo.jpg` (Phase 21 branding), `/api/perf` (performance profiles) and the rc10 additive status fields (`wallet.sync`, prover readiness/active suites, `busy_name`). |
| `selftest-report.json` | Checked-in self-test result: **the 457-step WP2 C2 report** (regenerated from the C2 tree, 2026-12-31, UTF-8 with BOM as the writer emits it; not regenerated by C3 or its fix round) (`ok:true, total:457, passed:457, failed:0`; see the C2 note below). For history: the WP1 follow-up report was `ok:true, total:389, passed:389, failed:0` — v3.0.3 baseline 314 + 72 steps added by the WP1 safety-branch clusters (wallet auto-lock/sync/honest refresh, previews/stake queue, backup/restore/activation, F066 pairing-code gate, F038 setSensitiveScreen, and the review fixes). The WP1 follow-up fix adds 3 steps (format-aware v1/v2 vault wording in Settings → Wallet security, the v1 save-again dialog after a manual unlock, no dialog for a sealed v2 passphrase) and extends the restored-pending step with the disabled backup export + quarantine note: **total 389, passed 389, failed 0**. **WP2 cluster C1** adds 44 steps (D1 sync states, replay kind/wording, wallet catch-up banner, voting-only hero "Local chain height", storage phase, plus 19 adversarial-review steps: JS truth table, literal labels, fallback, per-variant payload consistency, wallet banner tails, Height progress wording, Reliability no-progress stall samples): the self-test run on the C1 tree (after the review fixes) reports `ok:true, total:433, passed:433, failed:0`; the checked-in `selftest-report.json` is that regenerated 433-step report (the fixture stub's `sealedFormat()` defaults to "v2" when `hasSealed()` is true). **WP2 cluster C2** adds 24 steps: the self-test run on the C2 tree (after the review fixes) reports `ok:true, total:457, passed:457, failed:0`; the checked-in `selftest-report.json` is that regenerated 457-step report. **WP2 cluster C3** adds 12 steps (469 total; report wp2/C3-selftest-report.json) and the **C3 fix round** adds 4 more (473 total: Active one-day cache-failed profile shows the one-day explanation and "running node matches the saved profile", pending-unconfirmed shows "not confirmed yet" instead of the saved profile, device sizing 2 MiB/day shows "2.10 MB/day (measured physical)"), with the selftest narrowed to the Database & Filesystem card's own row; the selftest run on the C3-fix tree reports `ok:true, total=473, passed=473, failed=0` (report wp2/C3-fix-selftest-report.json). The checked-in `selftest-report.json` stays the 457-step C2 report until the lead regenerates it. |
| `update_sim_test.sh` | Isolated host update-flow test (v2.2.0): real host-built `z0-dashboard` + real `z0-updater --app` in a temporary base directory with a loopback mock releases API and simulated standard releases — **45 checks**: fresh installation defaults to `gabara88/gabara-z0-android`; newer v2.2.1 offered with version 2.2.1, release name, notes, download size 57,733,000 B, package `GabaraZ0Node-v2.2.1-release.apk` and `.sha256` sidecar (not pre-release); equal v2.2.0 and older v2.1.0 are not offered (no downgrade); v2.2.2 and v2.3.0 are offered; custom repository honoured; cleared source disables checks with no request; fake wallet/voter/chain/Storage Saver files unchanged. Nothing is downloaded or installed. |
| `update_mock_server.rs` | Single-file Rust (std only) loopback mock of the GitHub releases API for `update_sim_test.sh`; answers each GET with the current releases JSON file and logs request lines. The updater accepts `Z0_UPDATER_API_BASE` only for `http://127.0.0.1:` / `http://localhost:` (test override; anything else falls back to `https://api.github.com`). |
| `../host/run_java_tests.sh` | Host tests for the pure-Java helpers in `app/src`: `JavaHelpersTest` (`AppUpdate`, `BackupCrypto`, `BackupPolicy`, `BackupZip`, `LogScrub`, `RelockPolicy`, `VaultPolicy`) — **367 checks** (the follow-up fix adds `LogScrub`, `data/voter/votes.old` collect/quarantine/carry + retry-safe `recovery.json` cases and `.old`-fallback carry cases): SHA-256, checksum sidecar/SHA256SUMS parsing, update URL allowlist, versionCode/signer/busy-job update guards, backup seal/open/tamper/wrong passphrase, archive allowlist/exclusions/hostile-zip restore, plus the backup/restore cluster: 12-character export passphrase minimum with legacy 8-character restore compatibility, export gate truth table (device lock, Keyguard, a full-mode signing wallet needs unlock + fresh window while voting-only/external/unknown-mode rows are handled, `exportPrePromptError` never returns the Keyguard message), `installJsonForStart` (first start, in-place app update rewrites fresh:true to fresh:false, same version/corrupt left unchanged), `jsonString` parsing, `voter.addr` LAN classification, allowlist exclusions (dashboard/RPC tokens, P2P identity, `run/voter.addr`, `run/app-lock.json`, `run/machine-id`), freshness (ever_issued marker incl. absent/null rows, floor/host/exact header, 0-byte/whitespace/malformed journals, `install.json` fresh:false, wallet sidecars, pending restore, key-only), restore plan/quarantine (`run/previous-device/restore-<stamp>/backup` and `/local`, pending JSON, LAN pairing from the pairing file's own address — current and legacy name — kept aside, invalid pairing text fails closed, loopback pairing live, `data/voter/*` signing state preserved locally), decompressed-size cap on skipped/directory/voter.addr entries, freshness re-check before writing, activation (`recovery.json`, pending removed, missing archive/second call/traversal with an existing target refused) and settings-only restore — and `StoragePolicyTest` (`StoragePolicy`) — **63 checks**: versioned history parsing, allocated-growth forecast and the states that withhold a number. and `AssetSyncTest` (`AssetSync`, `ReplayLog`) — **106 checks**: v3.0.0 network-bundle planning (fresh, upgrade, resume, unknown modification, genesis verification), legacy config-migration policy, core version parsing, z0d replay-log parsing and the staging-space / replay-health rules; plus the WP2 cluster C1 mains `SyncPolicyTest` (`SyncPolicy`, D1 rule) — **102 checks**: the 31-row truth table (paused before offline) shared by the Rust `sync_tests` and the JS selftest, caught-up/tones, the nine native labels and replay percents, the 45 s state liveness and 60 s sample freshness, the 900 s progress clock — and `NodeRpcJsonTest` (`NodeRpcJson`, D2 reader) — **97 checks**: real-shaped sorted-key `getinfo`/`getstallreport` replies (nested `anchors[].tip_age`/`.height`, `finality.params.version` before the top-level fields), top-level error rejection, malformed/empty replies, escapes/unicode/numbers/nested arrays, duplicate keys, and the size (1 MiB chars), depth (32) and value-count (200,000) bounds; plus the WP2 cluster C2 main `C2HelpersTest` (`KeeperHeartbeat`, `WatchdogPolicy`, `MinerGuard`) — **204 checks**: keeper heartbeat parse (ages 0/9/10 alive, 11 stale, absent null, garbage false, future epoch age 0) and the open-app rule; policy start kinds INITIAL/MANUAL/AUTO/RESUME, the 5-per-10-min budget with no clear shortcut and window expiry, monotonic restarts (6 after 6 AUTO), manual/low-storage-resume consume no budget or count, rate-limited log-once, single SIGTERM per (pid, starttime) with pid-reuse detection and the 5-min wait log; miner guard no-telemetry wait (an adopted pid is never stopped), not-configured stop, guard pause/resume with the 10 s cooldown counted from the clear (once per pause), 6 guard cycles never rate-limited, 5 crash restarts then rate limit (one log), manual Start clears, a healthy 10 min clears the budget, binary_missing, want removed, failed spawns limited, a stopped pid still alive is "stopping" and not a crash, an expected stop for another pid never hides a crash, and a crash followed by failed spawns allows 5 automatic attempts with one stamp each; a C2 verification fix round 2 adds guard STOP → manual Start → exit without a crash (6 cycles, never rate-limited), the stopped pid still "stopping" after a manual Start, `noteExpectedStop` across `onManualStart`, and the multi-pid expected-stop set (tracked pid gone / still alive / a different healthy pid clearing the record). Needs a JDK 17 (`Z0_JDK_BIN`). |
| `../host/run_native_tests.sh` | Native patch-stack tests on a clean copy of `native/z0` (`git archive HEAD`): applies the nine patches in CI order and runs the `z0-wallet` suites — `--lib` and `--test os_lock --test stake_journal --test stake_signer --test stake_history --test vote_duty` with `--test-threads=1` (on Linux/macOS the cfg(unix) flock(2) and CLI tests run as in CI; on Windows the cross-platform tests run). `--all` runs every `z0-wallet` test target. Needs git, tar and cargo (rustup 1.96.0). |

## Rebuild and run

```bash
# 1. fixture server (Windows host; WSL cannot reach the Windows loopback)
rustc --edition 2021 -O tests/ui/fixture_server.rs -o tests/ui/fixture_server.exe
tests/ui/fixture_server.exe            # listens on 127.0.0.1:18120, Ctrl+C to stop

# 2. UI self-test (PowerShell; Chrome at "C:\Program Files\Google\Chrome\Application\chrome.exe")
$sb = [scriptblock]::Create((Get-Content -Raw -Encoding UTF8 tests/ui/run_selftest.ps1))
& $sb -Url 'http://127.0.0.1:18120/?selftest=1&shot=1' -OutFile tests\ui\selftest-report.json

# 3. screenshots (local only; git-ignored, not published)
$sb2 = [scriptblock]::Create((Get-Content -Raw -Encoding UTF8 tests/ui/capture_screens.ps1))
& $sb2 -OutDir 'screenshots\v2.2.0\app'
# focused capture + layout checks (writes screenshots\v2.2.0\)
powershell -NoProfile -ExecutionPolicy Bypass -File tests\ui\capture_rc11.ps1

# 4. API smoke against the real host dashboard binary (+ real host z0-updater)
bash tests/ui/api_smoke.sh

# 4b. isolated update simulation (real dashboard + real updater + loopback mock v2.2.x releases)
bash tests/ui/update_sim_test.sh

# 5. pure-Java helper tests
Z0_JDK_BIN=/path/to/jdk17/bin bash tests/host/run_java_tests.sh

# 6. release secret scan (tree + git history + APKs; add --adb for the live device secrets)
bash scripts/secret_scan.sh [--adb]
```

`fixture_server.exe` / `.pdb` and `logs/host-java-tests/` are local build outputs and are
git-ignored. Screenshot captures are local-only as well: the capture scripts write into a
git-ignored `screenshots/` folder and the full capture set is not published in this repository;
only the small curated set of balance-free screens shown on the README main page is included. The
fixture server and headless Chrome are stopped after the runs; the production
tablet is never contacted (only `secret_scan.sh --adb` reads secrets from it, read-only, and
never prints them).

## What the tests can and cannot prove

- They prove the UI wiring: every button exists, calls a real endpoint name, handles the
  response/error, and asks for confirmation where required; they prove layout at many viewport
  sizes with no horizontal overflow and with synthetic data shapes modelled on real responses
  (34 transfers, 5 bonds, 188 history points, a fictitious 2873-character address, staking/finality/votekeys RPC payloads).
- They prove the backend auth/session/token/app-update/app-lock behaviour against the real host
  binary (328 API checks, including the Storage Saver stand-down and OFF-on-custom checks added by the v3.1.0 safety patch, the security hardening log-redaction — incl. bracketed IPv6 pairing codes and prune-keyword lines with secrets — and body-cap checks, the WP2 C1 D1 status/replay-freshness fields and the WP2 C3 Storage Saver/punch/cache checks), and the pure-Java verification/backup logic, StoragePolicy forecast, D1 SyncPolicy rule and D2 NodeRpcJson reader on the JDK (367 + 63 + 106 + 102 + 97 + 204 checks).
  rc11 adds 22 API checks (`storage_saver` status object, `sync_phase`, `POST /api/storage/saver`
  400/enable/disable), the rewritten 300-step self-test (five-state saver + switch flows, wizard
  DOM identity/progress cookies, mobile Settings nav) and `capture_rc11.ps1` (33 fixture
  screenshots + 48 layout checks incl. the wizard live-poll check and switch touch target); the
  Storage Saver state machine itself is covered by dashboard Rust unit tests with a temporary
  root (no device or wallet): 48 at v3.0.3 plus 8 Storage Saver ownership/stand-down regression
  tests and 3 custom-policy UI steps added by the v3.1.0 safety patch; the wallet auto-lock/sync/busy-window cluster brings the self-test to 333 steps, the previews/stake-queue cluster adds 9 more and the previews review fixes add 11 more (353 steps: **Unfinished stake** banner with the pending queue line, refused new-amount preview with Confirm disabled and the **Resume pending stake** button, resume dry-run preview and confirm recording `cmd:stake:resume:dry` / `cmd:stake:resume`, banner cleared after the resumed stake's bonds refresh; a valid empty `bonds` list parsing as valid; an ambiguous resume refused with the two resolution buttons, **Create the queued bond(s) anyway** preview/confirm recording `cmd:stake:resume:existing:dry` / `cmd:stake:resume:existing`, **Drop stale queued entries** preview/confirm recording `cmd:stake:resume:reconcile:dry` / `cmd:stake:resume:reconcile`, banner cleared after each) plus 6 cross-platform dashboard Rust tests (dry-run flag/fresh-auth table, CLI `consolidate` fresh auth, refused `dry_run` on non-preview commands, the top-of-command `dry_run` refusal before side effects for create/create-watch/restore/voter-code/staking-daemon/read-only commands, preview commands reaching the locked-wallet check, `reconcile_existing`/`resume_existing` validation) and 2 `cfg(unix)` argv tests (consolidate `--dry-run`; stake `--resume`/`--reconcile-existing`/`--resume-existing`/`--dry-run` and recover-bonds `--reconcile-existing`; 73 dashboard tests on the Windows host, 78 on unix); no new API smoke checks (228). The fixture server adds `stakequeue=0\|1` and `stakeambig=0\|1` (pending line in `bonds`, refusal of a new stake without `resume`, ambiguous-resume refusal and the two resolutions, a real resume clears the queue) and mirrors the bridge's `dry_run` refusal, stake flag validation and `consolidate` fresh-auth rules. The extended native patch adds 10 CLI tests (`tests/stake_dry_run.rs`, 19 total), 2 `stake.rs` unit tests (3 total) and 1 `address_book.rs` unit test (7 total) — file hashes before/after previews, no submit RPC, queue refusal/resume/recovery, single-denomination refusal, the `--reconcile-existing`/`--resume-existing` resolutions, unstake keystore, send_many, legacy address book and the `bonds` pending line (the patched lib has 188 tests on the Windows host, 200 with the unix-only ones). v2.2.0 adds the official release checks: version 2.2.0 (29) and a
  simulated standard newer release v2.2.1 (version, release notes, download size, update package,
  no pre-release chip) in the self-test (301 steps), a wallet-busy install guard step,
  `update_sim_test.sh` (isolated host installation + real updater + simulated releases), and 15
  host Java checks — the versionCode, signing-identity and busy-job update gates plus install/Storage
  Saver backup state: 367 checks incl. the pristine voter restore and quarantine/activation cases, the `.old` vote-journal carry and `LogScrub` redaction cases. The launcher icon/native startup screen are compile/link/badging
  verified only — their runtime rendering on Android is not exercised here. rc10 adds the sync/prover/preview-confirm flow checks (7 selftest steps, 7 status-field checks) and the wallet crate tests for the owner binder and dry-run safety. rc10.1 adds 22 selftest steps (operation progress/persistence/ETA/bonds/auto-refresh/duplicate guard/stale-busy preview) and 3 dashboard Rust tests (live job parsing, opstats history/medians, busy+paused summary); the ETA/progress values in the UI test come from the fixture's slow job and fake `op_stats`, not from live device history. rc10.2 adds 33 selftest steps (eye lifecycle/visual state and Storage Saver states/accessibility/recovery details), 2 dashboard Rust tests (z0d startup-banner policy parsing, configured-vs-running/pending-restart/config-preserving fixture), `capture_rc10_2.ps1` layout checks/screenshots/local animation frames, and API checks for the bundled eye and new status fields; eye/saver values in tests come from simulated fixture status, and Android WebView rendering remains untested until an approved install.
- rc6's My address modal changes (copy buttons, Full QR code view toggle and click-to-close) are
  covered by the 7 rc6 self-test steps only, and rc7's Available balance strips in the Send Z0 /
  Stake Z0 dialogs by the 3 rc7 self-test steps only; none of these have been exercised on the
  device.
- They do **not** replace on-device acceptance on the tablet: Android-native paths added in rc5
  (device-lock screen and Keyguard prompts, notification permission request, "Forgot access
  token?" recovery, app-update download/verification/PackageInstaller install, SAF backup/restore,
  Stop All Services, fresh-install setup wizard, launcher change, WebView rendering) are
  compile-checked and desk-checked only; real transaction proving/broadcast needs explicit user
  confirmation in the app and was not part of the host test suites.

## Backup, restore and journals cluster (v3.1.0 safety branch, +25 self-test steps → 378)

- **Self-test (TEST 20–22):** sensitive one-time outputs — the backup, recovery-phrase and
  view-key job dialogs show the sensitive banner, contain no generic Copy or Download button
  and no `copyText(`/`download(` handler, and their **Copy securely** button calls the stubbed
  `Z0Native.copySensitive(text, label)` with the output text and job title (the voter pairing
  code now uses the same secure copy); the browser fallback (no native bridge) arms the same
  button on the first click ("Click again to copy (general clipboard)"), keeps the one-time
  output dialog open, and copies on the second click within 8 s; the export modal asks for at
  least 12 characters
  (8- and 11-character passphrases are refused with "at least 12" and never reach the native
  bridge), a locked full wallet shows the unlock-first message, an unlocked full wallet with
  `fresh_secs_left` 0 opens the passphrase re-auth modal before the bridge call, a fresh
  window calls `Z0Native.exportAppBackup(pass)` directly, and a voting-only wallet file on disk
  does not dead-end on unlock-first; the offline voter key request result has a normal Copy
  and a Download of `voter-key-request.txt` (not only Copy securely); the restore modal warns
  about the preserved `run/previous-device/` journals, locked signing, stopping/wiping the old
  device and
  that the LAN voter address, tokens and P2P identity are not transferred; a restored-pending
  installation shows the **Restored from backup — signing locked** card with `#bkActivate`
  (restore button disabled), the activation modal calls the stubbed
  `Z0Native.activateRestoredSigning` (disabled right after the first click, re-enabled on a
  failure callback), `restoreActivate` success/failure callbacks show their
  toasts and `startDaemonFlow` refuses. The fixture server adds `restore_pending` to the status
  wallet block, the states `stale` (unlocked, fresh 0), `restoredpending` and
  `votingonlywallet` (wallet file exists in voting-only mode), refuses a
  daemon start and a `staking-daemon` command while restored-pending, and `/__reset` clears
  `restore_pending`; the TEST 21/22 stubs restore `S.perm` afterwards.
- **API smoke (TEST 23, +7 checks → 235):** `/api/status` carries `restore_pending` (false,
  true while `run/restore.pending.json` exists, false again after removal) and the staking
  daemon start is refused with "restored from a backup … signing is locked … Backup & recovery".
- **Dashboard Rust (TEST 15, 74 on Windows / 79 on unix):**
  `wallet::tests::restored_installation_refuses_the_staking_daemon_and_reports_restore_pending`
  also drives the `staking-daemon` command on a restored installation (refused before
  `daemon_starting` is set; a following command still works; `start_daemon` clears a marked
  start window).
- **Host Java (TEST 1–20 plus the follow-up cases; 367 checks):** freshness, allowlist, export gate, quarantine,
  activation, pairing-address quarantine, voter identity signing state, decompressed cap,
  settings-only restore cases and the F024 `installJsonForStart` origin expectations (incl. the
  fresh 2.2.0/rc11 update -> `origin:"upgrade"`, `LEGACY_STOCK`) in `JavaHelpersTest`.
  `AssetSyncTest` (106 checks: AssetSync/ReplayLog including the F024 `freshV3Origin`,
  `restoredBackupOrigin` and F055 `onboardingSeed` cases) and `StoragePolicyTest` (63 checks,
  incl. the F076 fractional forecast cases) are separate binaries.
- **Native (TEST 16–19, `patches/android-journal-safety.patch`):** `stake_journal` F143 tests,
  the `z0-voter` `Z0_MACHINE_ID` process test, the `voter.rs` `ever_issued` unit test (all
  five marker cases) and the `stake_daemon` reopen-limit unit test. The WP1 follow-up adds the
  moved-aside vote-journal carry-over tests (R3: four `vote_duty` unit tests and two `z0-voter`
  process tests, fail-closed on a damaged/oversized/wrong-chain `.old`) and, in the ninth patch
  `patches/android-log-privacy.patch`, the `z0d` `pairing_note_with` unit test (R4: the pairing
  code is hidden from z0d's log with `Z0_NO_PAIRING_CODE_LOG`).
- **WP1 safety follow-up (R1/R2/R5/R4 hook, TEST 20):** `RelockPolicy` truth table,
  `VaultPolicy` formats/aliases/completeness and the R3 vote-history carry-over in
  `JavaHelpersTest` (+34 checks); `test_android_hardening.sh` grew to 337 checks (re-lock after
  external prompts ordering, REQ_SEAL Keyguard-before-seal, v2 auth-bound key parameters,
  invalidated-vault cleanup guidance, background FLAG_SECURE ordering, Z0_NO_PAIRING_CODE_LOG,
  vote-history copy guards, updated docs wording).
- **Security hardening cluster (TEST 1–12, F066/F038/F092/F093/F094/F091/F067+F096):**
  `tests/host/test_android_hardening.sh` (337 source-contract checks: targetSdk 28 kept,
  loopback network security config referenced and no `usesCleartextTraffic`, FLAG_SECURE /
  `setRecentsScreenshotEnabled(false)` / `setSensitiveScreen` / selfNav background-lock hooks
  (DashboardActivity, MainActivity and QrScanActivity, incl. the camera-permission and
  battery-settings prompts), `noteAppBackgrounded` in MainActivity/QrScanActivity, the
  lock-before-the-WebView hooks (`lockWhenReady`/`pendingBgLock` consumed before the `web == null`
  return) and the persisted locked marker (`persistLocked`/`persistedLocked`, survives an
  activity relaunch or process restart, never cleared in onPause/onDestroy), the `WalletVault`
  unseal arm guard with the REQ_CRED branch order (pendingUnseal gate -> `RESULT_OK` check ->
  early return -> `armUnseal()` -> `unseal()`), the build_apk.sh guards matched on non-comment
  code (pre-link networkSecurityConfig/usesCleartextTraffic guards with their exit paths,
  post-sign `dump xmltree` guards), the ui.js lock/redaction wording and the narrowed
  SECURITY.md/USER_GUIDE.md/TROUBLESHOOTING.md claims; `method_body` is CRLF-safe and
  brace-depth based); dashboard Rust 74 → **88** on Windows (93 on unix) with
  `voter_code_requires_unlocked_wallet_and_fresh_auth`,
  `fresh_auth_throttle_state_machine`, `fresh_auth_and_reunlock_are_throttled_and_persisted`,
  `fresh_auth_concurrent_requests_are_serialized_by_the_throttle`,
  `wallet_log_excerpts_are_redacted_before_reaching_errors`,
  `redact_log_masks_bracketed_ipv6_pairing_codes`,
  `redact_wallet_status_fields_masks_log_derived_strings`,
  `prune_status_lines_are_selected_from_the_redacted_log`,
  `process_restart_starts_locked_and_sensitive_ops_need_unlock_and_fresh` (a recreated dashboard
  starts locked with no fresh window, refuses every sensitive operation, keeps the persisted
  throttle), `lock_and_auto_lock_keep_a_running_restricted_staking_daemon` (auto-lock and `lock()`
  wipe the passphrase and stop wallet-rpc while the restricted staking daemon keeps running),
  `json_parser_rejects_excessive_nesting`, `request_body_limit_and_login_malformed_json`,
  `logs_json_redacts_known_secrets_patterns_and_keeps_normal_lines` and
  `logs_json_redacts_before_filtering_and_keeps_line_numbers`; API smoke 235 → **276**; UI
  self-test 378 → **386** → **389** (the pairing code needs an unlocked wallet and a fresh
  confirmation, sensitive overlays request/release `Z0Native.setSensitiveScreen`, non-sensitive
  dialogs never do; the follow-up fix adds the format-aware v1/v2 vault wording, the v1
  save-again dialog and the backup export button disabled while a restore is pending). The manifest, resource and Java changes are compile-checked (aapt2/javac/d8) and
  grep-contracted only; Keyguard/Biometric behaviour is device acceptance (WP5).
- **WP2 cluster C1 (synchronisation truth and reporting, F009/F016/F045/F056/F018/F044/F017/F046/F107):**
  dashboard Rust 88 → **95** on Windows (**100** on unix): `sync_tests` (the 31-row D1 truth
  table shared with `SyncPolicyTest` and the JS selftest, paused before offline, `saver_caught_up` follows the D1 state, the 900 s
  `HeightProgress` tracker, fresh/matching `manager.state` progress evidence,
  `combine_progress`), `wallet::tests::node_sync_state_drives_node_catching_up` and
  `insights::tests::history_point_carries_sync_state_progress_and_outbound` (old samples read as
  null); `SyncPolicyTest` 102 and `NodeRpcJsonTest` 97 added to `tests/host/run_java_tests.sh`;
  `test_android_hardening.sh` 337 → **475** (a "C1 synchronisation truth and reporting (WP2)"
  section: NodeRpcJson/SyncPolicy existence and no Android/org.json imports, structured parsing
  in NodeService, no `intField`/`strField` and no substring error test, terminal stopped state
  and keeper-file deletion on ACTION_STOP / ctl stop-all / onDestroy, `tick()` checks
  `stopped`, SyncPolicy.evaluate/sync_state in `writeState`, the replay marker in the migration
  and `updateReplay`, MainActivity 45 s liveness / SyncPolicy fallback / heartbeat / no
  `validating stored blocks` / no `/proc` keeper probe, ui.js D1 helpers and removed 120 s /
  "Catching up / stalled" / "Node verified height" / hard-coded "z0 3.0.0 core" wording, doc
  wording); API smoke 276 → **289**; UI self-test 389 → **433** (+44 steps: 25 C1 + 19 adversarial-review steps) with the fixture
  server gaining `&sync=` (catchup/tipconflict/progress/nopeers/unknown/paused/replaying/offline)
  and `&replaykind=first|restart` and `fixtures/status.json` gaining the D1 node fields and
  `core_replay_kind`. Android runtime behaviour (MainActivity rendering, ACTION_STOP race, the
  replay marker across a real APK update) is compile-checked (aapt2/javac) and source-contracted
  only; device acceptance is WP5.
- **WP2 C1 adversarial-review fixes (G1–G12):** D1 rule order changed to `low_storage_stop ->
  paused` BEFORE `!running -> offline` (all three mirrors, 31-row truth table, Java 98 → 102
  checks); the JS mirror is exercised by the selftest truth table against a literal label map
  (no `syncLabel()` self-reference) and rejects non-finite tip ages like Rust; the `/classic`
  page uses the 600 s `tip_age_secs` rule and shows the D1 state (no 120 s rule left);
  `MainActivity` shows "Paused — low storage" with the low-storage explanation on the node card
  while the hold is active and the "First replay after the core update N%" headline for a
  first-after-update replay; `NodeService` ACTION_STOP runs `killAll` / terminal state /
  keeper-file deletion on a `z0-stop-all` worker under `SUPERVISE_LOCK` (not the main thread),
  `writeMigrationState` and the unsupported-arch state write skip once stopped, every
  `manager.state` writer is serialized under `SUPERVISE_LOCK` and `writeTextAtomic` uses a
  per-call unique `.v3tmp` name; a first replay finishing before the first RPC sample is logged;
  the wallet banner tail is state-specific and Height progress is state-neutral (never
  "moving"); fixture `&sync=paused`/`offline`/`replaying` are internally consistent and
  `&histprogress=1` feeds the Reliability no-progress stall counter; the hardening contract's
  `method_body`/`body_has` and the `stop-all` line-order check see comment-stripped code only
  (407 → **475** checks); the heartbeat doc now assigns the writer and dashboard reader to WP2
  C2 (only the native screen reads `run/keeper.heartbeat` in this cluster). UI self-test 414 →
  **433** (selftest run on the C1 tree after the fixes: `ok:true, total:433, passed:433,
  failed:0`); dashboard Rust 95, updater 4, API smoke 289 unchanged.
- **WP2 cluster C2 — watchdog reliability, background service stability (F043, F014, F030,
  F059, F082, F031, F085, F084, F032, F027, F057, F058, F080, F081, F104, F105, F108, F083,
  F034; F090 partially):** pure-Java `KeeperHeartbeat` (D3 heartbeat `<epoch_secs> <pid>`,
  10 s freshness, open-app start rule), `WatchdogPolicy` (single SIGTERM per z0d pid +
  starttime, 5 automatic restarts / 10 min with no clear shortcut, monotonic `restarts_z0d`,
  INITIAL/MANUAL/AUTO/RESUME kinds) and `MinerGuard` (no-telemetry wait, guard pause/resume
  with the 10 s cooldown counted from the clear, crash budget 5/10 min with one stamp per
  attempt, expected-stop/"stopping" accounting, manual Start clears, rate_limited) →
  `C2HelpersTest` **204**; `NodeService` writes the heartbeat every tick (under `loopLock`
  with the `stopped` check; `deleteKeeperFiles()` takes the same lock) and during the
  migration wait/staging and the parked unsupported-architecture loop (terminal, no hot
  restart), keeps the C1 `z0-stop-all` worker scheme and reuses `deleteKeeperFiles()`, protects
  the stop teardown with the `startGen` generation (an ACTION_START that races it is never
  undone), restarts the loop in `runLoopEntry`'s finally unless it parked on an unsupported
  CPU architecture, rejects a racing `EXTRA_ALARM`/`START_STICKY` start while `run/user-stopped`
  exists, serves run/ctl + notification + state + heartbeat during a pending/blocked migration
  (a deferral clears an earlier block; state flips at once on success), writes manager.state via
  `writeManagerState` and `storage.history` atomically only when changed (orphaned
  `run/*.v3tmp` older than 60 s removed on create), stops z0d through `gracefulStopZ0d` (stall
  restart is peer-gated: outbound ≥ 1 or outbound unknown with total ≥ 1; the 5-min wait line
  is serviced from `tick()` for every stop initiator), records `*_pid` + `*_uptime_at` with
  each uptime sample, clears the z0d CPU when z0d is absent, emits `miner_state` (terminal
  state: running false) and stops the miner in `onDestroy`; `MainActivity` /
  `DashboardActivity` use `KeeperHeartbeat.parse` (no "null" age; storage card follows the
  migration card; miner state only from a live state), show the "Updating app files…" / "Update
  blocked" card and a native migration panel + "Dashboard not reachable yet" panel with Retry
  (also on the token-wait screen, where Retry refreshes the migration state and opens the
  dashboard once the token exists and the start screen's own Open node screen button is
  removed while the panel is shown; hidden/reloaded on resume/unlock; only a successful load
  hides panels and resets retries; "Reload control panel" keeps the hash route, and failed
  reload retries keep it through `reloadKeepingRoute`/`lastLoopbackUrl`), and restart a
  user-stopped/dead service on open (`maybeStartServiceOnOpen` on resume/new intent, reload
  only when the page was down or the panel was showing); dashboard `keeper_state()` (heartbeat
  wins; stale → false; no heartbeat → desktop keeper.pid fallback only, never on Android),
  `mstate_uptime` (pid match + ≤ 45 s), `cpu_with_source`, `voter_stopping`,
  `miner_guard_view`, `migration_view` (fresh state, z0d not running) and the `/classic`
  tri-state keeper / CPU label; `ui.js` keeperStateHtml/keeperTone, "unknown (not reported)",
  "z0d CPU (one core = 100 %)", syCpu/ovHealth axes scaled from the plotted history values
  (never clipped), miner paused banner/cards, migration banner, "since service start" labels,
  "bring it back to the screen"; insights `cpu_source` + null keeper retention; fixture server
  `&keeper=` / `&cpu=` (device/none) / `&minerpaused=` / `&keeperhist=` / `&histcpu=` /
  `&migration=` and all 9 status fixtures updated. Adversarial review of C2 (37 confirmed
  findings) fixed in the same cluster; the hardening contract now uses comment-stripped
  checks and includes the draft-F assertions. **C2 verification fix round 2 (16 findings):**
  ctl stop-all snapshots `startGen`/`stopped` before its side effects (marker, alarm cancel,
  `killAll`), applies them only while still stopped and undoes the marker/alarm on the main
  looper when a newer ACTION_START won; `loopTerminal` is cleared unconditionally in
  ACTION_START; the ACTION_STOP worker's final check and `stopSelf(startId)` run on the main
  looper; `tickMiner`/`startMiner` re-check `stopped` before deciding/spawning; MinerGuard
  keeps a bounded expected-stop pid set that survives `onManualStart` (multi-pid stops; the
  manual-stop wildcard is dropped at a manual start); a migration retry clears the stale
  blocked/reason/note before the slow path while the block/defer log dedup lives in separate
  last-logged fields; non-terminal `writeState` is skipped once stopped; the heartbeat and
  pending migration state are refreshed (throttled 2 s) through staging, a large asset copy,
  renames and verification hashes; MainActivity shows the migration card from state freshness
  even while `run/stopped` exists; the migration panel Retry works on the token-wait screen
  and the start-screen button is removed while the panel is shown; `docs/ARCHITECTURE.md`
  says 12 failed retries (13 failed loads) and `tests/ui/README.md` states the 6e CPU
  assertion correctly. Counts: dashboard Rust 95 → **102** on Windows
  (107 unix expected), updater 4; Java 352 + 57 + 71 + 102 + 97 + **204**; hardening 475 →
  **777**; API smoke 289 → **313** (same on every host); UI self-test 433 → **457**
  (`ok:true, total:457, passed:457, failed:0`). Android runtime behaviour is compile-checked
  (aapt2/javac rc=0) and source-contracted only; device acceptance is WP5.
- **WP2 cluster C3 (Storage Saver reliability, database integrity and recovery), incl. its fix round:** dashboard Rust 102 → **117** on Windows (122 unix expected, not run here), updater 4; Java 367 + 63 + 106 + 102 + 97 + 204; hardening 777 → **958**; API smoke 313 → **328** (same on every host); UI self-test 457 → **473** (`ok:true, total=473, passed=473, failed:0`; report at `wp2/C3-fix-selftest-report.json`; the checked-in `selftest-report.json` stays the 457-step C2 report until the lead regenerates it). Native: regenerated `android-v3-storage` (586 lines, sha256 `d9d736a9667d416f88cfa77c6196911dfa60b398c42f731471cb4f12a97ef94f`), `android-statements-cache` (1069 lines, sha256 `09a50e83cb7b2b455ad0712afbd3c3b8fdc1899c34da3fd507a171d34f69324e`, companion `patches/android-statements-cache.md`) and `android-v3-storage-tests` (621 lines, sha256 `3a63d18392b308835f0aa6cfdc64f1252b115b459c6cef7d0b174445dbb584ff`); the nine-patch stack applies in CI order and in build order (both byte-identical to the regeneration tree); `run_native_tests.sh` OK; the `z0-node` statements unit tests (6), `statements_cache` (2), `pruning_staking` (2 default + 1 `#[ignore]`d ~66k-block bond-exit test, also run with `--ignored`), and the new `epoch_roots` produce_final pruned-block test ran on Windows. CI's `wallet-lock-tests` job runs `run_native_tests.sh --node-tests`. Not run here: unix-only tests, a real device, and the `--node-tests` flag of `run_native_tests.sh` end to end (the same targets ran directly in the patched tree).
- Not exercised here: the Android Keyguard prompt, `ClipboardManager` sensitive flag and
  45-second clear timer, `NodeService.quiesceForRestore` against real child processes and the
  SAF picker/restore on a device are compile-checked only; the Linux/Android `flock(2)` branch
  runs only in CI (`wallet-lock-tests`).
