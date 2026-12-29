# Feature inventory — dashboard v6 → v7 (Phase 18, v2.2.0-rc1)

This inventory maps every capability of the v2.1.0-rc1 dashboard (v6, 12 tabs) to its location
in the v2.2.0-rc1 dashboard (v7, 8 sections) and lists what is new. Each row was checked against
the UI source (`dashboard/src/ui.js`), the API smoke test (`tests/ui/api_smoke.sh`) and the UI
self-test (`tests/ui/selftest.js`, 160 steps).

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
| System | **System** | Resources · Services · Diagnostics |
| Logs | **System** | Diagnostics (searchable viewer); also Staking → Advanced |
| Settings | **Settings** | Wallet & security · Staking automation · Node · Storage · Mining · Appearance · Alerts · Updates · Backup & recovery · Advanced |

On screens ≤ 1023 px wide the eight sections are also in the fixed bottom navigation bar. The
desktop sidebar collapses to an icon rail; the state is remembered in the `z0ui` cookie.

## 2. Feature-by-feature mapping

### Overview (v6) → Overview (v7)
| Capability | v7 location |
|---|---|
| Node/KPI cards (height, sync, peers, uptime, storage, battery) | Topbar status chip + Overview KPI cards + Network & Epoch card |
| Total balance / wallet summary | Overview hero "Total verified holdings" with accounting breakdown + Wallet |
| Storage warning | Overview storage warnings card + Node & Storage → Storage |
| — (new) | Quick actions: Send · Receive · Stake · Manage Voting · More |
| — (new) | Charts: staking rewards per epoch, storage growth, system health (real history, "Collecting data" when empty) |
| — (new) | Recent activity from transfer history |

### Wallet (v6) → Wallet (v7)
| Capability (v6 function) | v7 location |
|---|---|
| Wallet mode states (voting-only / full / external / no wallet) (`renderWallet`) | Wallet page contextual hero; Settings → Wallet & security |
| Unlock with passphrase (`doUnlock`, `deviceUnlock`) | Wallet → Unlock wallet (modal) + device-lock unseal via native bridge |
| Lock (`doLock`) | Wallet → Lock (now locks spending only when restricted mode is active; full lock otherwise via Staking → Stop daemon / Lock) |
| Balance (`get_balance`: unlocked/immature/staking/miner) | Wallet hero: spendable, immature, staking active; Overview breakdown |
| Receive address + QR (`showQr`) | Wallet → Receive (QR modal, Copy, Expand) |
| Payment-request QR (`makeRequestQr`) | Wallet → Receive → Request QR |
| Address shortening/copy (`copyText`) | Wallet → address chip (short + Copy + Expand modal with full 2873-char address) |
| Subaddresses list / new address (`newAddress`) | Wallet → New address flow; My addresses card |
| Transfer history (`get_transfers`) | Wallet → Transactions: filters (all/received/sent/staking/mining), search, amount range, detail modal (new) |
| Send: preview → confirm → proof job (`previewSend`, `confirmSend`, `pollJob`) | Wallet → Send modal (same flow + fresh-auth step) |
| Backup export (`doBackup`) | Wallet → More → Backup; Settings → Backup & recovery |
| Show recovery phrase (`doShowPhrase`) | Wallet → More → Show recovery phrase (confirm + fresh-auth) |
| Export view key (`doExportViewKey`) | Wallet → More → Export view key (confirm + fresh-auth) |
| Create wallet (`doCreate`) | Wallet → Create wallet (no-wallet state) |
| Restore from phrase (`doRestorePhrase`) / backup (`doRestoreBackup`) | Wallet → Restore wallet → phrase or backup+recovery key |
| Watch-only import (`doCreateWatch`) | Wallet → Import view key (external mode) |
| Keystore vault: remember / forget passphrase (`forgetSealed`) | Unlock modal "Remember passphrase"; Settings → Wallet & security vault status + Forget |
| Camera QR scan (`handleScan`, `scanTo`) | Send modal → Scan QR code (native bridge) |
| — (new) | Address book (server-side, validated): Wallet → Address book |
| — (new) | Fresh re-authentication modal for sensitive actions (passphrase or device lock) |

### Staking (v6) → Staking & Voting (v7)
| Capability (v6) | v7 location |
|---|---|
| Bonds list (`parseBonds`, `loadBonds`) | My Bonds (bond cards: id, amount, activation epoch, status, claims, missed, est. reward `≈`) + Overview preview; cached `/api/wallet/bonds` |
| Stake with dry-run + confirm (`previewStake`, `confirmStake`) | Staking → Stake modal (same flow + fresh-auth) |
| Unstake (`doUnstake`), Withdraw (`doWithdraw`), Recover (`doRecoverBonds`) | My Bonds → per-bond Unbond; Manage bonds modal (all / bond / amount / withdraw / recover) |
| Staking daemon start/stop (`startDaemon`, `stopDaemon`) | Overview daemon card: Start automatic attestations (consent dialog + fresh-auth → restricted mode) / Stop; Stop also available in Advanced |
| — (new) | Composition donut (active / pending / unbonding / exited), epoch window progress, next activation estimate |
| — (new) | Voting-readiness checklist & explanation |
| Raw daemon log (`wlog`) | Staking → Advanced → Advanced Details (expandable wallet/daemon log, link to Diagnostics) |

### Voting (v6) → Staking & Voting (v7)
| Capability (v6) | v7 location |
|---|---|
| Voter process / pairing status | Voting → status rows and Voting readiness checklist |
| Finality state (`getfinality`) | Voting → Finality card (mode, stake floor, finalised/justified); Overview voting chip |
| Vote keys (`getvotekeys`) and registration schedule | Voting → Key registration table; Network → period keys / weekly schedule |
| Pair local (`pairLocal`), pairing code (`pairCode` / `showVoterCode`), paste code (`voterImport`), offline request (`voterRequest`), unpair (`unpair`) | Voting → Pairing card (each confirm + fresh-auth where it changes pairing) |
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
| — (new) | Sync progress bar (current vs network height), network health |

### Storage & Pruning (v6) → Node & Storage (v7)
| Capability (v6) | v7 location |
|---|---|
| Logical DB size, allocated, reclaimed, free space, growth rate (`renderStorage`) | Node & Storage → Storage: capacity bar, logical vs physical, reclaimed, growth chart, forecast |
| Days to threshold / exhaustion (`storage_est`) | Storage → forecast card: days to safe-stop and days to full disk (labelled) |
| Filesystem + hole punch | Storage → filesystem compatibility card |
| Pruning status OFF, readiness, why not enabled | Node & Storage → Pruning (readiness checklist; no enable control) |
| — (new) | External storage (microSD/USB) card: explicitly "Not implemented in this build" |

### System (v6) → System (v7)
| Capability (v6) | v7 location |
|---|---|
| System metrics (CPU, RAM, battery, thermal, uptime) | System → Resources (current cards + history charts) |
| — (new) | Charts for CPU, RAM, available memory, battery temperature, battery charge, storage usage, service uptime, network interruptions, process restarts; Android-unavailable metrics explicitly marked |
| Service processes and controls | System → Services (centralised controls) |

### Logs (v6) → System → Diagnostics (v7)
| Capability (v6) | v7 location |
|---|---|
| Log viewers (`renderLogs`, `loadWalletLogs`: dashboard, service, z0d, wallet, daemon logs) | System → Diagnostics: file selector (same whitelisted logs), level filter, search, limit, refresh |
| — (new) | Search highlighting, total/matched counts, jump to Diagnostics from Staking → Advanced |

### Updates (v6) → Node & Storage → Updates (v7)
| Capability | v7 location |
|---|---|
| Updater status / last check | Node & Storage → Updates; Settings → Updates summary |

### Settings (v6) → Settings (v7)
| Capability (v6) | v7 location (sub-tab) |
|---|---|
| Wallet mode (`setMode`) | Settings → Wallet & security (confirm dialog; refused while wallet/daemon active as before) |
| Auto-lock minutes (`saveLockMinutes`) | Settings → Wallet & security (now also applies while the staking daemon runs — locks spending only) |
| Keystore vault status / Forget | Settings → Wallet & security |
| QR scanner info | Settings → Wallet & security |
| Onboarding wizard reset / rerun (`startWizard`) | Settings → Advanced → Run setup wizard |
| About / version | Settings → Advanced + sidebar footer + topbar |
| — (new) | Appearance (dark/light theme, sidebar collapse), Alerts (toggles), Backup & recovery (last backup time), Node, Storage, Mining, Staking automation (info), Updates |

## 3. New capabilities in v2.2.0-rc1

| Feature | Where |
|---|---|
| Minute-resolution telemetry history (`logs/history.jsonl`, seeded from `soak.jsonl`; `/api/history`) | Overview, System, Mining, Node & Storage charts |
| Searchable log viewer API and UI (`/api/logs`) | System → Diagnostics |
| Address book (`/api/addressbook`) | Wallet → Address book |
| Bonds cache (`/api/wallet/bonds`, `run/wallet.bonds.json`) | Staking → My Bonds / Overview |
| Session login, logout, idle/absolute expiry, login throttle | Dashboard auth |
| CSRF token + Origin check on every non-GET API call (also on `/classic`) | All API clients |
| Fresh passphrase re-authentication (120 s window, `/api/auth/fresh`) | Send, stake, unstake, withdraw, claim, backup, phrase, view key, pairing, daemon start |
| Restricted signing: daemon start with explicit consent; once running the spending session is locked (wallet-rpc stopped, passphrase wiped: `staking_locked: true`) | Staking → Overview daemon card, Wallet hero, status API |
| Auto-lock while the staking daemon runs (locks spending only) | Settings → Wallet & security; backend `tick_locked` |
| `last_backup_at`, `fresh_secs_left`, `daemon_starting`, `system.restarts_z0d`, `system.network_up`, `system.storage_est`, `node.genesis_time`, `node.block_target_seconds` in `/api/status` | Status API / Overview / Settings |
| Light theme, collapsible sidebar, mobile bottom nav, responsive layouts, reduced-motion support | Appearance / all sections |
| `Z0_RELEASE=1` non-debuggable APK build path | `scripts/build_apk.sh`, `docs/BUILD_GUIDE.md` |

## 3b. rc11 additions (v2.2.0-rc11)

| Feature | Where |
|---|---|
| Automatic Storage Saver for fresh installs (`run/install.json`, `run/saver.auto.json`; sustained caught-up verification, one graceful restart, deferral, loop guard) | Backend `dashboard/src/main.rs`; UI states on Storage/Pruning/Overview |
| Permanent Storage Saver ON/OFF switch with 🟢 Active / 🔵 Waiting for initial sync / 🟡 Activation pending / ⚪ Disabled / 🔴 Error and irreversible-removal warning (`POST /api/storage/saver`) | Settings → Storage, Node & Storage → Storage, Node & Storage → Pruning |
| Honest measured storage figures ("Calculating after synchronisation" during sync; no 6,500 MB/day fallback; physical growth/lifespan; projections labelled) | NodeService estimator, Storage Saver card, Settings → Storage, native screen |
| Gabara adaptive launcher icon + "Gabara Z0" launcher name + dark `AppTheme` | `app/res/`, `AndroidManifest.xml` |
| Native startup screen cards (node, synchronisation, storage, battery temperature, background operation; collapsed Advanced) | `MainActivity.java` |
| Mobile Settings navigation list (≤ 1023 px) with tablet/desktop pill row preserved | Settings, `ui.css` |
| Flicker-free first-install wizard (DOM-preserving render, `z0wiz` progress/done cookie, dialog restore) | `ui.js` wizard, `tests/ui/selftest.js`, `tests/ui/capture_rc11.ps1` |

## 4. Unchanged by design
- Pruning was disabled with no UI control in rc1; superseded by rc10.2 storage controls and rc11's permanent switch + fresh-install automatic mode (see §3b).
- Mining remains **off by default**; solo mining unsupported on Android.
- External storage relocation remains **not implemented in the app**.
- No automatic claiming, no automatic staking/unstaking without confirmation, no automatic voter
  pairing.
- Wallet modes, official binaries, network bundle, Android service/watchdog, update pipeline and
  voter key/journal handling are unchanged.
- The legacy v5 page remains at `/classic`.
