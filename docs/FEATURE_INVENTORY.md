# Feature inventory — dashboard v7 (current app v3.1.0, versionCode 34, published 2027-01-01; Phase 18 / v2.2.0-rc1 baseline)

> **v3.1.0 note:** app 3.1.0 (versionCode 34) was production-signed and published 2027-01-01 (same production key as v3.0.3) from `main`. It keeps the embedded Z0 core at **v3.0.1** (commit `db20455`, no consensus change) and adds the v3.1.0 remediation work packages (WP1 safety + follow-up, WP2 C1–C4, WP3, WP4) on top of the ten client-side patches on Z0 v3.0.1 and the `miner-parent-watch` patch on z0-Miner v1.0.0; see [RELEASE_NOTES-v3.1.0.md](RELEASE_NOTES-v3.1.0.md).
>
> **v3.0.x notes:** v3.0.0 added the Z0 v3.0.0 core (suite 5 `PA2-MAIN-D2W` at block 60,480, free short-address registration, weekly voting keys, seven-epoch claim window, participation-weighted claims at 63,360, emission reset at 72,000), the safe asset/config migration, **Replaying saved blocks N%**, separate app/embedded-core/running-core versions, the Storage retention profiles card (seven days, one day, stock) and the read-only proxy methods `getparticipation`, `getfreeregistration`, `getstakepool` (see [MIGRATION_V3.md](MIGRATION_V3.md)). v3.0.1 (app 3.0.1, versionCode 31) added the **Node screen** entry directly in the dashboard sidebar below **System** (calling `Z0Native.openNodeScreen`; on phones also **System → Services → Open node screen**) and the portal **Reload** control; v3.0.2 (code 32) fixed the in-app update confirmation; v3.0.3 (code 33) embeds Z0 core v3.0.1 (faster multi-peer sync, checkpoints to block 53,000, no consensus change). The v3.1.0 remediation is recorded in CHANGELOG `[3.1.0]`; WP4 also updated the Updates card (download retry after failure, install-outcome banner, verified-download recovery after reload, automatic-attestations warning for a running staking daemon) and the Settings → Storage profile row (rendered from the active profile).
>
> **v3.2.0 note (local candidate on `feat/v3.2.0`, not published):** app 3.2.0 (versionCode 36) with embedded core Z0 v3.0.2 keeps the v3.2.0 draft features listed in the rows below (guided vote-journal recovery, truthful Storage Saver retention phase and forecast, five themes) and adds the release-checks scope in **§3d**: Automatic Staking (owner-approval mode only), live locked-wallet balances (read-only full view key; Android scanner not wired in this candidate), private wallet alerts (delivery not wired in this candidate) and the Storage Saver forecast contract view. All three new opt-in switches default to off.

> **WP3 (v3.1.0) note:** application functionality fixes — one-shot mining (Stop miner clears
> `run/miner.want`; enabled → paused state), saved-vs-active miner configuration
> (`run/miner.active.json`, pending-restart marker), documented z0 mainnet reward-address
> validation (an all-upper Receive-QR address is saved in lower case), https-only pool site,
> effective 45 °C guard limit and CPU-workers cap (reported only when it applies), honest
> Thermal Protection card and hashrate freshness/chart, bond status classification (Exitable /
> Exited / Unbond request submitted / Ejected), the empty bond list, the Android Back bridge,
> in-app sign-in kept on the device, unclipped Wallet More menu, wizard step 4 controls and the
> one-day fresh-install Storage Saver wording, semantic radio cards / touch targets / WCAG AA
> contrast, the missing circle icon, and the ten-patch native stack on `native/z0` plus the `miner-parent-watch` patch on `native/z0-Miner` (paired-voter claim
> binding). See CHANGELOG `[3.1.0]` and docs/USER_GUIDE.md.

This inventory maps every capability of the v2.1.0-rc1 dashboard (v6, 12 tabs) to its location
in the current dashboard (v7, 8 sections, plus the native **Node screen** entry) and lists what
is new. Each row was checked against the UI source (`dashboard/src/ui.js`), the API smoke test
(`tests/ui/api_smoke.sh`) and the UI self-test (`tests/ui/selftest.js`, 666 steps — 547 at v3.1.0: 478 at WP2
C4, +48 WP3 steps, +1 WP3 review-fix step and +15 WP4 steps; +46 v3.2.0 recovery steps; +31 v3.2.0 Storage Saver forecast steps; +42 v3.2.0 theme pack steps: five-choice picker and painted previews, `data-theme`/`data-gabara` mapping, cookie persistence/invalid fallback/independence, top-bar base toggle, `?theme=` boot parameter, Eclipse kit-eye pixel probes for unlocked/locked/attest-only/offline/background/return, classic eye in Dark/Light/Nineveh/Kyoto with the round 55 px badge, remount without orphan instances/leaked listeners/idle rAF, no-request/no-state-change switching, per-theme chart redraw, five-theme WCAG AA contrast probe, recovery and Storage Saver panels in the custom themes).

**Nothing was removed.** Endpoints, wallet modes, confirmations and safety rules are unchanged;
new requirements (CSRF header, fresh re-authentication for value-moving actions, explicit consent
for the staking daemon) are added on sensitive actions only.

## 1. Primary navigation

| v6 tab (12) | v7 section | Sub-tabs / where to find it |
|---|---|---|
| Overview | **Overview** | — |
| Wallet | **Wallet** | — |
| Staking | **Staking & Voting** | Overview · My Bonds · Advanced |
| Voting | **Staking & Voting** | Voting · Network · Advanced |
| Rewards | **Rewards** | Staking rewards · Mining credits · Reward account |
| Mining | **Mining** | — |
| Node | **Node & Storage** | Node |
| Storage & Pruning | **Node & Storage** | Storage · Pruning |
| Updates | **Node & Storage** | Updates (also Settings → Updates) |
| System | **System** | Resources · Services · Diagnostics & Logs · Device |
| Logs | **System** | Diagnostics (searchable viewer); also Staking → Advanced |
| Settings | **Settings** | Wallet security (incl. v3.2.0 Live balances while locked) · Access & security · Staking automation (incl. v3.2.0 Automatic Staking) · Node · Storage · Mining · Appearance · Alerts (incl. v3.2.0 Wallet notifications) · Updates · Backup & recovery · Advanced · Performance · About (13 sub-tabs) |
| — (native) | **Node screen** (sidebar entry directly below **System**, v3.0.1; on phones **System → Services → Open node screen**) | Native `MainActivity` screen: node/sync/storage/battery/background cards, Advanced details, Open control panel / Start / Stop all / Reload; calls `Z0Native.openNodeScreen` |

On screens ≤ 1023 px wide the eight sections are also in the fixed bottom navigation bar. The
desktop sidebar collapses to an icon rail; the state is remembered in the `z0ui` cookie.

## 2. Feature-by-feature mapping

### Overview (v6) → Overview (v7)
| Capability | v7 location |
|---|---|
| Node/KPI cards (height, sync, peers, uptime, storage, battery) | Topbar status chip + Overview KPI cards + Network & Epoch card |
| Total balance / wallet summary | Overview hero "Verified Holdings" with accounting breakdown + Wallet |
| Storage warning | Overview storage warnings card + Node & Storage → Storage |
| — (new) | Quick actions: Receive Z0 · Send Z0 · Stake Z0 · Manage Voting |
| — (new) | Charts: staking rewards per epoch, storage growth, system health (real history, "Collecting data" when empty) |
| — (new) | Recent activity from transfer history |

### Wallet (v6) → Wallet (v7)
| Capability (v6 function) | v7 location |
|---|---|
| Wallet mode states (voting-only / full / external / no wallet) (`renderWallet`) | Wallet page contextual hero; Settings → Wallet security |
| Unlock with passphrase (`doUnlock`, `deviceUnlock`) | Wallet → Unlock wallet (modal) + device-lock unseal via native bridge |
| Lock (`doLock`) | Wallet → Lock (now locks spending only when restricted mode is active; full lock otherwise via Staking → Stop daemon / Lock) |
| Balance (`get_balance`: unlocked/immature/staking/miner) | Wallet hero: spendable, immature, staking active; Overview breakdown |
| Receive address + QR (`showQr`) | Wallet → Receive (QR modal, Copy, Expand) |
| Payment-request QR (`makeRequestQr`) | Wallet → Receive → Request QR |
| Address shortening/copy (`copyText`) | Wallet → address chip (short + Copy + Expand modal with full 2873-char address) |
| Subaddresses list / new address (`newAddress`) | Wallet → **New subaddress** flow (modal "New subaddress" / "Create subaddress"); My addresses card |
| Transfer history (`get_transfers`) | Wallet → Transaction History: filters (All / Received / Sent / Rewards / Staking), search, time range (All time / Last 24 h / Last 7 days), Refresh, detail modal (new) |
| Send: preview → confirm → proof job (`previewSend`, `confirmSend`, `pollJob`) | Wallet → Send modal (same flow + fresh-auth step) |
| Backup export (`doBackup`) | Wallet → More → Backup; Settings → Backup & recovery |
| Show recovery phrase (`doShowPhrase`) | Wallet → More → Show recovery phrase (confirm + fresh-auth) |
| Export view key (`doExportViewKey`) | Wallet → More → Export view key (confirm + fresh-auth) |
| Create wallet (`doCreate`) | Wallet → Create wallet (no-wallet state) |
| Restore from phrase (`doRestorePhrase`) / backup (`doRestoreBackup`) | Wallet → Restore wallet → phrase or backup+recovery key |
| Watch-only import (`doCreateWatch`) | Wallet → Import view key (external mode) |
| Keystore vault: remember / forget passphrase (`forgetSealed`) | Unlock modal "Remember passphrase"; Settings → Wallet security vault status + Forget |
| Camera QR scan (`handleScan`, `scanTo`) | Send modal → Scan QR code (native bridge) |
| — (new) | Address book (server-side, validated): Wallet → Address book |
| — (new) | Fresh re-authentication modal for sensitive actions (passphrase or device lock) |

### Staking (v6) → Staking & Voting (v7)
| Capability (v6) | v7 location |
|---|---|
| Bonds list (`parseBonds`, `loadBonds`) | My Bonds (bond cards: id, amount, activation epoch, status, claims, missed, est. reward `≈`) + Overview preview; cached `/api/wallet/bonds` |
| Stake with dry-run + confirm (`previewStake`, `confirmStake`) | Staking → Stake modal (same flow + fresh-auth) |
| Unstake (`doUnstake`), Withdraw (`doWithdraw`), Recover (`doRecoverBonds`) | My Bonds → per-bond Unbond; Manage bonds modal (all / bond / amount / withdraw / recover) |
| Staking daemon start/stop (`startDaemon`, `stopDaemon`) | Overview daemon card: Start automatic attestations (consent dialog + fresh-auth → restricted mode) / Stop daemon (the Stop control lives on the Overview daemon card; Settings → Staking automation only sets the policy) |
| — (new) | Composition donut (active / pending / unbonding / exited), epoch window progress, next activation estimate |
| — (new) | Voting-readiness checklist & explanation |
| Raw daemon log (`wlog`) | Staking → Overview → Advanced Details (expandable daemon log); the full wallet/daemon logs are in System → Diagnostics & Logs |

### Voting (v6) → Staking & Voting (v7)
| Capability (v6) | v7 location |
|---|---|
| Voter process / pairing status | Voting → status rows and Voting readiness checklist |
| Finality state (`getfinality`) | Voting → Finality card (mode, stake floor, finalised/justified); Overview voting chip |
| Vote keys (`getvotekeys`) and registration schedule | Voting → Key registration table; Network → period keys / weekly schedule |
| Pair local (`pairLocal`), pairing code (`pairCode` / `showVoterCode`), paste code (`voterImport`), offline request (`voterRequest`), unpair (`unpair`) | Voting → Pairing card (each confirm + fresh-auth, including showing the voter pairing code — the code carries the pairing secret) |
| Raw `getstakinginfo`/`getfinality`/`getvotekeys` | Staking & Voting → Advanced (JSON) and Network (tables) |

### Rewards (v6) → Rewards (v7)
| Capability (v6) | v7 location |
|---|---|
| Staking reward notes, miner notes, received roles | Rewards → Staking rewards / Mining credits panels with per-epoch chart |
| Claimable / registered (`get_reward_account`) | Rewards → Reward account card |
| Claim (`claimRewards`) | Rewards → Claim (confirm + fresh-auth → `claim-rewards` job) |
| History / CLI view (`showRewardsCli`) | Rewards → Reward history + "Rewards CLI view" |
| — (new) | Lifetime recorded total, immature/mature split, maturity progress, explanation of attestation rewards vs finality voting |

### Mining (v6) → Mining (v7)
| Capability (v6) | v7 location |
|---|---|
| Miner status, start/stop/restart (`ctl`) | Mining → status card + Start / Stop / Restart |
| Config: reward address, pool, rig, workers, battery limit, charging-only (`saveMinerCfg`) | Mining → Pool & worker configuration |
| Hashrate and counters from miner log | Mining → Hashrate chart (history), accepted/rejected shares, pool status |
| Thermal/battery guards | Mining → Thermal protection card + status |
| Solo unsupported notice | Mining → note (unchanged) |

### Node (v6) → Node & Storage (v7)
| Capability (v6) | v7 location |
|---|---|
| Node status, height, sync, peers, uptime, version | Node & Storage → Node |
| — (new) | Sync state tile and the one sync-state vocabulary, the core replay banner (with the real running/embedded core version), the stall report wording, the keeper/watchdog tri-state and the migration banner (WP2). There is no separate progress bar (current vs network height); height, peers and tip age are shown as values and charts. |

### Storage & Pruning (v6) → Node & Storage (v7)
| Capability (v6) | v7 location |
|---|---|
| Logical DB size, allocated, reclaimed, free space, growth rate (`renderStorage`) | Node & Storage → Storage: capacity bar, logical vs physical, reclaimed, growth chart, forecast |
| Days to safe-stop (`storage_est`, StoragePolicy v2) | Node & Storage → Storage: the Storage Forecast & Safe-Stop card and the Storage Saver card show **Estimated remaining lifespan** — days to the 5 GiB safe-stop reserve from measured physical (allocated) growth (labelled estimate; "Calculating after synchronisation" / "Collecting samples" instead of a number) |
| Filesystem + hole punch | Storage → filesystem compatibility card |
| Pruning status and Storage Saver readiness | Node & Storage → Pruning: the Gabara Storage Saver card (five states, permanent ON/OFF switch with confirmation and irreversible-removal warning), policy details and "How pruning affects recovery" (rc11; see §3b) |
| — (new) | **Storage retention profiles** card (v3.0.0): **Seven days · 20,160 blocks** (Storage Saver ON), **One day · 2,880 blocks (upstream default)** (fresh-install automatic profile) and **Stock · 40,320 blocks, checkpoint only**; each button posts `POST /api/storage/profile` `{"profile":"one-day"|"seven-day"|"stock"}` after a confirmation dialog. Settings → Storage also shows a **Storage Saver profile** row rendered from the configured profile (`prune_depth`, `prune_without_finality`, `statements_cache_mb`). |
| — (new) | External storage (microSD/USB) card: explicitly "Not implemented in this build" |

### System (v6) → System (v7)
| Capability (v6) | v7 location |
|---|---|
| System metrics (CPU, RAM, battery, thermal, uptime) | System → Resources (current cards + history charts) |
| — (new) | Charts for CPU, available memory, battery temperature, battery charge and storage free (real history, "Collecting data" until enough samples), a Reliability (last 24 h) card for RPC/voter/keeper/network downtime and z0d restarts, and an "Unavailable on Android" list naming the metrics the app sandbox cannot read |
| Service processes and controls | System → Services (centralised controls) |

### Logs (v6) → System → Diagnostics & Logs (v7)
| Capability (v6) | v7 location |
|---|---|
| Log viewers (`renderLogs`, `loadWalletLogs`: dashboard, service, z0d, wallet, daemon logs) | System → Diagnostics & Logs: file selector (same whitelisted logs), level filter, search, limit, refresh |
| — (new) | Search highlighting and total/matched counts. The daemon log is expandable in Staking → Overview → Advanced Details; the full logs live in System → Diagnostics & Logs (there is no jump link from Staking → Advanced). |

### Updates (v6) → Node & Storage → Updates (v7)
| Capability | v7 location |
|---|---|
| Updater status / last check | Node & Storage → Updates; Settings → Updates summary |
| Gabara app updates (default source `gabara88/gabara-z0-android`, custom `owner/repo` override, Clear disables, automatic check every 12 h) | Settings → Updates and Node & Storage → Updates — installed version, source, Check for Updates, latest version, release notes, download & verify, install; v3.1.0 (WP4): Download re-enabled after a failed/successful download, Install blocked by every wallet job (incl. create/create-watch/restore), "Update not installed" banner from Android's install result, verified download re-validated after a page reload, automatic-attestations warning when the staking daemon runs (does not block the install) |

### Settings (v6) → Settings (v7)
| Capability (v6) | v7 location (sub-tab) |
|---|---|
| Wallet mode (`setMode`) | Settings → Wallet security (confirm dialog: the wallet session and staking daemon are stopped first; refused only while a wallet operation is in progress) |
| Auto-lock minutes (`saveLockMinutes`) | Settings → Wallet security (now also applies while the staking daemon runs — locks spending only) |
| Keystore vault status / Forget | Settings → Wallet security |
| QR scanner | Send Z0 → Scan QR code button (in-app only; CAMERA permission requested on first use; no dedicated Settings sub-tab) |
| Onboarding wizard reset / rerun (`startWizard`) | Settings → Advanced → Run setup wizard |
| About / version | Settings → About (About the Developer, donation) + Settings → Advanced + sidebar footer + topbar |
| — (new) | Access & security (token, device-lock protection, Stop all services), Appearance (five themes — Original Dark/Light, Eclipse, Nineveh, Kyoto — with illustrated preview cards and classic Dark/Light toggles, sidebar collapse), Alerts (toggles), Backup & recovery (last backup time), Node, Storage (Storage Saver card, retention profiles card, profile row, estimator), Mining, Staking automation (info), Updates, Performance (six profiles), About |

## 3. New capabilities in v2.2.0-rc1

| Feature | Where |
|---|---|
| Minute-resolution telemetry history (`logs/history.jsonl`, seeded from `soak.jsonl`; `/api/history`) | Overview, System, Mining, Node & Storage charts |
| Searchable log viewer API and UI (`/api/logs`) | System → Diagnostics & Logs |
| Address book (`/api/addressbook`) | Wallet → Address book |
| Bonds cache (`/api/wallet/bonds`, `run/wallet.bonds.json`) | Staking → My Bonds / Overview |
| Session login, logout, idle/absolute expiry, login throttle | Dashboard auth |
| CSRF token + Origin check on every non-GET API call (also on `/classic`) | All API clients |
| Fresh passphrase re-authentication (120 s window, `/api/auth/fresh`) | Send, stake, unstake, withdraw, claim, backup, phrase, view key, pairing, daemon start |
| Restricted signing: daemon start with explicit consent; once running the spending session is locked (wallet-rpc stopped, passphrase wiped: `staking_locked: true`) | Staking → Overview daemon card, Wallet hero, status API |
| Auto-lock while the staking daemon runs (locks spending only) | Settings → Wallet security; backend `tick_locked` |
| `last_backup_at`, `fresh_secs_left`, `daemon_starting`, `system.restarts_z0d`, `system.network_up`, `system.storage_est`, `node.genesis_time`, `node.block_target_seconds` in `/api/status` | Status API / Overview / Settings |
| Light theme, collapsible sidebar, mobile bottom nav, responsive layouts, reduced-motion support | Appearance / all sections |
| **v3.2.0 theme pack:** five themes — Original Dark (default), Original Light, Eclipse, Nineveh, Kyoto — five-choice Theme picker (three illustrated preview cards painted locally on 296×156 canvases + classic Dark/Light toggles, `aria-pressed`, focus returns to the chosen button), per-theme `:root[data-gabara]` tokens while `data-theme` stays dark/light, illustrated hero scenes + serif totals (Nineveh/Kyoto), large high-resolution kit eye for Eclipse vs the classic small eye in Dark/Light/Nineveh/Kyoto (round 55 px accent badge in Nineveh/Kyoto), choice saved in the existing `z0ui` cookie (invalid → Dark; older builds → Dark), top-bar button alternates the base Dark/Light pair, `?theme=` boot parameter accepts custom themes in memory only, WCAG AA contrast across all five themes, local procedural canvases only (no network/storage/external assets) | Settings → Appearance; Overview / Wallet heroes; `ui.js` GabaraLooks module, `ui.css` [data-gabara] blocks |
| `Z0_RELEASE=1` non-debuggable APK build path | `scripts/build_apk.sh`, `docs/BUILD_GUIDE.md` |

## 3b. v2.2.0 additions (automatic Storage Saver, switch, honest figures, launcher, native screen, mobile Settings, wizard)

| Feature | Where |
|---|---|
| Automatic Storage Saver for fresh installs (`run/install.json`, `run/saver.auto.json`; sustained caught-up verification, one graceful restart, deferral, loop guard) | Backend `dashboard/src/main.rs`; UI states on Storage/Pruning/Overview |
| Permanent Storage Saver ON/OFF switch with 🟢 Active / 🔵 Waiting for initial sync / 🟡 Activation pending / ⚪ Disabled / 🔴 Error and irreversible-removal warning (`POST /api/storage/saver`) | Settings → Storage, Node & Storage → Storage, Node & Storage → Pruning |
| Honest measured storage figures ("Calculating after synchronisation" during sync; no 6,500 MB/day fallback; physical growth/lifespan; projections labelled) | NodeService estimator, Storage Saver card, Settings → Storage, native screen |
| Gabara adaptive launcher icon + "Gabara Z0" launcher name + dark `AppTheme` | `app/res/`, `AndroidManifest.xml` |
| Native startup screen cards (node, synchronisation, storage, battery temperature, background operation; collapsed Advanced) | `MainActivity.java` |
| Mobile Settings navigation list (≤ 1023 px) with tablet/desktop pill row preserved | Settings, `ui.css` |
| Flicker-free first-install wizard (DOM-preserving render, `z0wiz` progress/done cookie, dialog restore) | `ui.js` wizard, `tests/ui/selftest.js`, `tests/ui/capture_rc11.ps1` |

## 3c. v2.2.0 official release

| Feature | Where |
|---|---|
| Official release `2.2.0` (versionCode 29, tag `v2.2.0`, production release key; disclaimer at the top of README and release notes) | `app/AndroidManifest.xml`, README, SECURITY.md, `docs/` |
| Gabara App Updates: default repository `gabara88/gabara-z0-android` (absent source file), Clear disables, custom override; automatic check every 12 h + manual **Check for Updates**; available version, release notes, download size, update package | Settings → Updates, Node & Storage → Updates; `dashboard/updater/` (`--app`), `dashboard/src/main.rs` (`/api/app-update*`), `ui.js` |
| Update safety: SHA-256 checksum, package name, strictly newer versionCode and signing identity verified; in-app + Android confirmation; downgrades/incompatible builds refused; blocked while a wallet operation is active; in-place update keeps wallet, voter, chain, settings and Storage Saver data | `AppUpdateManager.java`, `AppUpdate.java`, `ui.js` (`updateInstallBlockReason`, `confirmDlg`) |
| 60 GB or more free internal storage recommended for an unpruned node — requirements grow as the blockchain grows | README, docs, Device page, first-run wizard, backup/resync notes |

## 3d. v3.2.0 additional scope (local candidate — release-checks work)

| Feature | Where / routes |
|---|---|
| **Automatic Staking — approval-mode fallback** (dashboard/src/autobond.rs; 45 unit tests): default off per wallet, opt-in with fresh authentication bound to the stable wallet identity (`run/wallet.identity`), fails closed on restore/recovery/identity change; exact integer atoms, trigger confirmed spendable ≥ 110 Z0 (11,000,000,000 atoms), exactly one 100 Z0 bond (10,000,000,000 atoms) owned by the wallet, immature/bonded/pending/reserved notes excluded once; fee limit default 0 (cap 10 Z0) with explicit disclosure for `fee > max_fee` or a nonzero fee leaving < 10 Z0; production prepare/commit execute only an exact prepared note with the fixed 100 Z0 zero-fee plan and refuse `send_fee`/`allow_preparation` (same-wallet self-preparation is exercised by the engine/acceptance tests only; no verified fee preview exists yet); never signs while spending is locked — queues one durable proposal **Approval required**, refreshes a dry-run preview after fresh authentication and requires owner confirmation; changed inputs/fees need fresh approval; durable intent before the signer; reconciliation of the original transaction (never replaced on timeout; foreign txids refused); one pending bond; history with amount/fee/state/confirmation height/next action; disabling stops new signatures and reconciles existing submission; approval mode executes only through the normal `z0-wallet stake --amount 100 --max-bonds 1` job when unlocked with fresh auth (no consensus change, no locked signer). **Limitation:** unattended bond-only signing while spending is locked is not supported; `background_permission` and `locked_capability` are always false; every bond needs per-bond owner approval | Settings → Staking automation `#autoStakeCard` (`#setAutoStake`, `#asFeeLimit`, `#asTerm`, `#asIdentity`, `#asBgPerm`, `#asRevoke`, `#asApprovalNeeded`); Staking & Voting → Overview `#asCard` (`#asAutoSwitch`, `#asState`, `#asReason`, `#asNext`, `#asConfirmedCount`, `#asHistory`, `#asReviewBtn`); approval dialog `#asApprovalModal` (`#asApproveBtn`, `#asConfirmBondBtn`); routes `GET /api/autostake/status`, `POST /api/autostake/{enable,fee,disable,approve/prepare,approve/commit,cancel,reconcile}`; state `run/autostake.json` |
| **Live balances while locked — read-only full view key** (dashboard/src/viewwatch.rs; 49 unit tests): opt-in default off, fresh auth to enable, fallback interval default 60 s (30–600 s), immediate revoke; official full view key capability only (watch-only wallet, no spending keys, no spending RPC, no public RPC fallback); full view gives exact spendable (nullifiers), immature, incoming deposits/mining rewards; incoming-only is an upper bound → Unavailable; bonds and staking claim rewards from separately verified read-only sources or unavailable; pending change/outgoing kept separate; no double counting; one consistent snapshot across Overview/Wallet/Rewards/Staking; states Live/Stale/Unavailable/Cached and **Green — Live**, **Yellow — Catching up or cached**, **Red — Failed or disconnected**; fresh partial scan never turns stale totals green; eye closed while spending locked/disconnected/unknown/backgrounded; Android `ViewVault.java` (AndroidKeyStore AES-256-GCM key `gabara_z0_watch_v1`, sealed `run/watch.sealed`, never exported/logged/notified, wipe on opt-out/identity change). **Limitation (release blocker for device use):** the Android background scanner that would export/enrol the view key, run the isolated watch-only `z0-wallet-rpc` and write `run/watch.snapshot.json` is not wired in this candidate — without a snapshot the dashboard reports Unavailable (red) "read-only scanner is not running"; Keystore round-trip, lock-screen/screenshot state and Doze catch-up are device-unverified | Settings → Wallet security `#liveBalancesCard` (`#setWatch`, `#setWatchFallback`, `#setWatchFallbackSave`, `#watchRevoke`); Overview `#ovSnapshot` (`#ovSpendableExact`, `#ovTotalExact`, `#ovBalanceState`, `#ovIndicator`); Wallet `#wSnapshot` (`#wSpendableExact`, `#wImmatureExact`, `#wBondedExact`, `#wTotalExact`, `#wPendingChangeExact`, `#wPendingOutExact`, `#wBondCount`, `#wBalanceState`, `#wIndicator`, `#wStatusText`, field sources); Rewards `#rwSnapshot`; lock strip `#spendLockState` / `#eyeStateText`; routes `GET /api/watch/status`, `POST /api/watch/{enable,fallback,disable}`, additive `status.watch`; files `run/watch.json`, `run/watch.snapshot.json`, `run/watch.sealed` |
| **Private wallet alerts** (dashboard/src/alerts.rs 13 unit tests; Android `WalletAlertsPolicy.java` 320 host checks, `WalletAlerts.java` channel `z0-wallet-alerts` `IMPORTANCE_DEFAULT`/`VISIBILITY_SECRET`, `NodeService` creates the channel at service start): kinds deposit, mining_mature, staking_mature, bond_confirmed, bond_failed, monitor_failed; generic lock-screen text with no amounts/addresses/txids/identifiers; dedupe of replayed events; lifecycle markers not counted; permission-denied graceful in-app history. **Limitation:** end-to-end delivery from dashboard events to Android system notifications (polling/posting) is not wired in this candidate; device-unverified | Settings → Alerts card (`#setAlerts` "Wallet notifications", `#alertsBlocked`, `#alertsHistory`); routes `GET /api/alerts/status`, `POST /api/alerts/settings`; state `run/alerts.json` |
| **Storage Saver forecast verification contract** (`forecast::contract_eval`; `forecast.rs` 18 tests incl. 4 new contract tests): exact two-decimal decimal strings; eligibility = first_full + depth, cutoff = tip − depth; measured physical allocated growth separated from logical growth, actual reclamation, prune-log counters and conditional projections; model labelled `projected` and never substituted for a measurement; `unconditional_days_left`/`assumes_reclaimed` always false; insufficient samples → null / "Insufficient samples"; reserve and reclaim warnings; owner fixture 6.63 GB/day fill, eligibility 73,161, from 57,793 → 15,368 blocks / 5.34 days / 35.38 GB extra / 39.62 GB free, model 219.15 MB/day & 6.57 GB/30d, capped model 104.00 MB/day & 3.12 GB/30d. Physical reclamation verified only by existing Linux hole-punch tests; on-device physical measurement on Android unverified | Node & Storage → Storage / Pruning `#saverForecastV2` (`#fcPhase`, `#fcMeasured`, `#fcEligible`, `#fcRemaining`, `#fcDays`, `#fcExtra`, `#fcFreeAfter`, `#fcModel`, `#fcProjMb`, `#fcProj30`, `#fcReserveWarn`, `#fcReclaimWarn`, measured/logical/reclaimed/projection lines); `GET /api/storage/forecast`, `status.storage_saver.forecast.contract` |
| **Release-checks acceptance harness (test-only)** — `tests/acceptance/acc_adapter.rs` includes the production `autobond`/`viewwatch`/`alerts`/`forecast` modules via `#[path]` and drives a synthetic offline chain over the owner's 62 approval-mode cases; `acc_selftest.rs` (headless); `acceptance.js` + `run_acceptance.sh`/`.ps1` drive the real production UI in headless Chrome through the test-only `ACC_MODE=1` fixture server and write evidence (`tests/acceptance/out/` by default); never compiled into the APK; documented in `tests/acceptance/README.md` | `tests/acceptance/`; `python check.py --mode approval selftest/contract/check`; verified real-UI run result and evidence path recorded in the final engineering report |

## 4. Unchanged by design
- Pruning was disabled with no UI control in rc1; superseded by rc10.2 storage controls and v2.2.0's permanent switch + fresh-install automatic mode (see §3b).
- Mining remains **off by default**; solo mining unsupported on Android.
- External storage relocation remains **not implemented in the app**.
- No automatic claiming outside the explicitly opted-in staking daemon (it attests and claims for
  active bonds while it runs); no automatic voter pairing. In the v3.2.0 draft, Automatic Staking
  queues a 100 Z0 bond proposal when confirmed spendable reaches 110 Z0, but it **never signs or
  submits while spending is locked**: every bond needs per-bond owner fresh authentication and
  confirmation (approval mode; `background_permission` and `locked_capability` are always false).
- Wallet modes, network bundle, Android service/watchdog, update pipeline and voter key/journal
  handling are unchanged by the v7 redesign (official binaries are built from the pristine
  upstream snapshots plus the patches listed in docs/ARCHITECTURE.md).
- The legacy v5 page remains at `/classic`.
