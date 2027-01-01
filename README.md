# Gabara Z0 Android

![Gabara Z0 Android v3.2.0 banner: the Eclipse overview hero with the large eye, Nineveh and Kyoto theme previews, and the line Guided recovery · Truthful Storage Saver · Five themes · Z0 v3.0.2 — Made by Gabara](docs/images/gabara/banner-v3.2.0.png)

**[Get the latest published APK](https://github.com/gabara88/gabara-z0-android/releases/latest)** · [Installation](docs/INSTALLATION.md) · [User guide](docs/USER_GUIDE.md) · [Recovery](docs/RECOVERY.md) · [Release history](CHANGELOG.md)

Run a full Z0 node on an Android phone or tablet without leaving a PC on. Start in **Voting-only** mode or choose **Full local wallet** to manage payments, bonds and rewards. You can check sync, storage and background services from the same dashboard. No root required.

> [!NOTE]
> **The latest published stable release is v3.2.0.** The download and update instructions on this page point to the published [v3.2.0 release](https://github.com/gabara88/gabara-z0-android/releases/tag/v3.2.0). Its production-signed APK (`GabaraZ0Node-v3.2.0-release.apk`, 49,414,667 bytes, SHA-256 `c33ae9c409bff33565589b93b74e67a8dec7dcfc892fd164967b9ab592831ca3`, production certificate SHA-256 `12b961d3…0f02`) and source commit `e459b25` passed the local production verification: real emulator tests with synthetic wallets (live balances, automatic staking with the bundled prover on a dev-native node, reward notifications), a direct in-place upgrade from the production-signed v3.1.1, in-app updater metadata recognition and the privacy scan. Its features are shown below with synthetic fixture screenshots: guided recovery for a voting history from another device, truthful Storage Saver retention phase and forecast, five themes (Original Dark, Original Light, Eclipse, Nineveh and Kyoto), embedded core Z0 v3.0.2, and the additional release-checks scope — **Automatic Staking in owner-approved approval mode only**, **live balances while locked**, **private wallet alerts** and the **Storage Saver forecast contract view**. Some of that additional scope is deliberately limited and was validated on local isolated environments (the physical tablet was not accessed); read [What's new in v3.2.0](#whats-new-in-v320) and [Known limitations](#known-limitations) before relying on it. Release notes: [docs/RELEASE_NOTES-v3.2.0.md](docs/RELEASE_NOTES-v3.2.0.md).

> [!WARNING]
> **Experimental community software — use with caution.** Gabara Z0 is an independently developed Android application created by a Z0 enthusiast. It is unaffiliated with the official Z0 development team and is not an official Z0 release. It has been tested on the developer's own devices; compatibility, stability and security cannot be guaranteed across all devices. Start with an empty test wallet. Keep your recovery words offline and verify your backup before updating. Never run two voters with the same identity. Use at your own risk. Feedback, improvements, contributions and forks are welcome.

## Which version should I install?

The latest published stable release is **v3.2.0** (versionCode 36, published 2027-01-02), and the download and update steps in this section install it. It is the v3.2.0 release: embedded core **Z0 v3.0.2** (commit `634501b`; no consensus change), five themes, guided vote-journal recovery, truthful Storage Saver retention phase and forecast, and the additional release-checks scope (Automatic Staking in owner-approval mode only, live balances while locked, private wallet alerts, the Storage Saver forecast contract view). See the [v3.2.0 release notes](docs/RELEASE_NOTES-v3.2.0.md) and [What's new in v3.2.0](#whats-new-in-v320).

**[v3.2.0](https://github.com/gabara88/gabara-z0-android/releases/tag/v3.2.0)** is the latest published release (`GabaraZ0Node-v3.2.0-release.apk`, versionCode 36, app 3.2.0, embedded core Z0 v3.0.2 `g634501b`, published 2027-01-02). Already using v3.1.0, the v3.1.1 hotfix or v3.0.3? Open **Settings → Updates → Check for Updates**. Android will ask you to confirm installation; wallet, voter key and vote journal, chain data, settings and Storage Saver state stay in place. Back up first (**Settings → Backup & recovery → Export app backup**). Release notes: [v3.2.0](docs/RELEASE_NOTES-v3.2.0.md) · [v3.1.0](docs/RELEASE_NOTES-v3.1.0.md) · [v3.0.3](docs/RELEASE_NOTES-v3.0.3.md) · [v3.0.2](docs/RELEASE_NOTES-v3.0.2.md) · [v3.0.1](docs/RELEASE_NOTES-v3.0.1.md) · [v3.0.0](docs/RELEASE_NOTES-v3.0.0.md) · [CHANGELOG](CHANGELOG.md). The previous stable release is [v3.1.0](https://github.com/gabara88/gabara-z0-android/releases/tag/v3.1.0) (`GabaraZ0Node-v3.1.0-release.apk`, versionCode 34, embedded Z0 core v3.0.1 `db20455`).

The release assets are `GabaraZ0Node-v3.2.0-release.apk` (**49,414,667 bytes**, SHA-256 `c33ae9c409bff33565589b93b74e67a8dec7dcfc892fd164967b9ab592831ca3`, production certificate SHA-256 `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`), its checksum sidecar `GabaraZ0Node-v3.2.0-release.apk.sha256`, the sanitised source archive `GabaraZ0Node-v3.2.0-source.zip` (54,989,963 bytes, SHA-256 `d1395aabd0877aa7df6733759051eab1de2662ff62989d4e8c165d5f2a3b3baa`) with its `.sha256` sidecar, `SHA256SUMS`, `RELEASE_NOTES.md` and `BINARIES-SHA256SUMS.txt` (the nine embedded ARM64 binaries). Always download the APK and its `.sha256` from the [v3.2.0 release](https://github.com/gabara88/gabara-z0-android/releases/tag/v3.2.0) and compare the checksum before installing. A test-signed build cannot update a production-signed installation.

<details>
<summary><strong>What changed in v3.1.0</strong></summary>

**Remediation release — app 3.1.0 (versionCode 34). Embedded Z0 core unchanged at v3.0.1 (commit `db20455`; no consensus change), ten client-side patches on Z0 v3.0.1 plus the `miner-parent-watch` patch on z0-Miner v1.0.0.**

- **Security and safety:** wallet auto-lock tied to real user actions; Keystore auth-bound saved-passphrase vault v2 (older v1 saves still open and upgrade); re-lock after system prompts; export/restore gates and a two-phase restore; voting-journal `.old` carry-over; kernel `flock(2)` file-lock fallback; fresh-authentication gates and throttling; pairing-code log privacy; loopback-only network security config; Recents/`FLAG_SECURE` protection for locked and one-time secret screens.
- **Wallet eye:** the wallet status eye is now the Eclipse eye — open only while spending is unlocked, closed when locked, disconnected or unknown, and static (no idle animation).
- **Synchronisation and watchdog:** one synchronisation state across the dashboard, service and native screen; honest stall and replay reporting; capped automatic `z0d` respawns; keeper heartbeat; `miner-parent-watch` so `z0-miner` stops itself when the app process dies.
- **Storage Saver and database:** storage-key ownership (a hand-edited `data/z0d.json` is never rewritten); safer database recovery and install-origin checks.
- **Updater and updates:** the highest published version is selected, pre-releases are not offered to stable installs, unreadable tags are reported, "Cannot compare versions" replaces a false "up to date", install-outcome notice, download retry and an automatic-attestations warning.
- **Mining, navigation and accessibility:** one-shot Stop miner, saved-versus-active miner configuration, honest thermal/hashrate reporting, bond statuses, the Android Back button, larger touch targets and WCAG AA contrast.
- **Tooling, tests and documentation:** `scripts/update_android.sh`, CI steps, documentation reconciliation, host test suites (Java 1075 checks, hardening 1472, dashboard Rust 131 Windows / 135 Linux incl. the 4 unix-only tests, updater 13, API smoke 392, update simulation 97, UI self-test 547/547, update_android 217, update-health 20, v2.2.0 compatibility 44, 10-patch native stack verified on Linux: 272 tests), privacy scan 93/0 default and 108/0 with the private term list plus the release binaries and APK.

See [docs/RELEASE_NOTES-v3.1.0.md](docs/RELEASE_NOTES-v3.1.0.md) for the full notes, upgrade steps and known limitations.

</details>

## What's new in v3.2.0

> **Released 2027-01-02.** These are the features of v3.2.0: app **3.2.0 (versionCode 36)** with embedded core **Z0 v3.0.2**, production-signed with the same release key as v3.0.3–v3.1.1 hotfix (certificate SHA-256 `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`), source commit `e459b25`. Every image on this page is a synthetic fixture capture with fictional demo data — no real wallet, address, key, balance, token or device identifier. The additional release-checks scope (Automatic Staking in owner-approved approval mode, live balances while locked, private wallet alerts and the Storage Saver forecast contract view) is integrated into the dashboard, styled through the five themes, and shown in the synthetic fixture screenshots below. Release notes: [docs/RELEASE_NOTES-v3.2.0.md](docs/RELEASE_NOTES-v3.2.0.md).

### Five themes: Original Dark, Original Light, Eclipse, Nineveh and Kyoto

**Settings → Appearance → Theme** offers five themes: the two original designs — **Original Dark** (the default) and **Original Light** — unchanged, plus three illustrated themes drawn locally in the page: **Eclipse** (dark nebula with the large eye in the overview hero), **Nineveh** (sunset walls and palms) and **Kyoto** (paper, red sun and pines). Each illustrated card paints a preview; the classic Dark and Light toggles stay underneath. Choosing a theme applies it immediately, re-renders the current screen and returns keyboard focus to the chosen button; the picker is a labelled Theme fieldset of toggle buttons with `aria-pressed` on the selected choice. The choice is saved on this device in the dashboard's existing `z0ui` preferences cookie and survives restarts and app updates. Existing Light/Dark choices keep working, an unknown stored value falls back to Dark, the sidebar and alert toggles are independent of the theme, and the top-bar sun/moon button still alternates only the original Dark and Light base designs. Older builds ignore the three new theme names and fall back to Dark. The `?theme=<name>` page parameter accepts any of the five names in memory only (for captures and testing) and never rewrites the saved preference.

**Eyes, motion and contrast.** Every theme follows the same wallet status rule: the eye is decorative and opens only after the dashboard confirms an unlocked spending session; it stays closed for a spending lock (restricted attestation), locked, unknown, disconnected and backgrounded states, waits for fresh status on return and runs no idle animation. **Eclipse shows the large high-resolution eye** in the hero (on phones it is centred above the text); Original Dark, Original Light, Nineveh and Kyoto keep the **small classic status eye** in the wallet badge slot (104 px in Dark/Light, a round 55 px accent badge in Nineveh and Kyoto). Reduced motion and Performance → Reduce animations make the eye snap without animation. Theme artwork is procedural canvas drawing only — no image files, external fonts, network requests or new browser storage — and switching themes sends no request and changes no balance, lock, staking or preview state. Key text, chips, status labels, pickers and buttons meet WCAG AA contrast in all five themes. Details: [docs/USER_GUIDE.md](docs/USER_GUIDE.md).

| Original Dark — default | Original Light |
| :---: | :---: |
| [![Overview in the Original Dark theme: verified holdings, node sync, staking daemon, voting readiness and storage health](docs/images/gabara/overview.png)](docs/images/gabara/overview.png) | [![Overview in the Original Light theme: verified holdings, node sync, staking daemon, voting readiness and storage health](docs/images/gabara/theme-light-overview.png)](docs/images/gabara/theme-light-overview.png) |

| Eclipse — dark nebula with the large eye in the hero | Nineveh — sunset walls and palms | Kyoto — paper, red sun and pines |
| :---: | :---: | :---: |
| [![Overview in the Eclipse theme: dark nebula hero with the large realistic eye beside the verified holdings](docs/images/gabara/theme-eclipse-overview.png)](docs/images/gabara/theme-eclipse-overview.png) | [![Overview in the Nineveh theme: sunset city walls and palms behind the verified holdings, with a round accent status badge](docs/images/gabara/theme-nineveh-overview.png)](docs/images/gabara/theme-nineveh-overview.png) | [![Overview in the Kyoto theme: paper background, red sun, pines and pagoda behind the verified holdings](docs/images/gabara/theme-kyoto-overview.png)](docs/images/gabara/theme-kyoto-overview.png) |

| Eclipse on a phone — large eye centred above the text | Nineveh on a tablet landscape — round 55 px status badge | Kyoto on a phone |
| :---: | :---: | :---: |
| [![Eclipse theme on a phone portrait viewport: the large eye above the verified holdings and balance tiles](docs/images/gabara/theme-eclipse-phone.png)](docs/images/gabara/theme-eclipse-phone.png) | [![Nineveh theme on a tablet landscape viewport: sunset hero, round status badge and overview tiles](docs/images/gabara/theme-nineveh-tablet.png)](docs/images/gabara/theme-nineveh-tablet.png) | [![Kyoto theme on a phone portrait viewport: paper and red-sun hero above the verified holdings](docs/images/gabara/theme-kyoto-phone.png)](docs/images/gabara/theme-kyoto-phone.png) |

| Settings → Appearance — five-theme picker with previews (Original Dark selected) | Wallet in Eclipse — large eye in the hero |
| :---: | :---: |
| [![Settings Appearance screen: the Theme fieldset with painted Eclipse, Nineveh and Kyoto preview cards, classic Dark and Light toggles, and Dark selected](docs/images/gabara/settings-appearance.png)](docs/images/gabara/settings-appearance.png) | [![Wallet screen in the Eclipse theme: large eye in the hero, total holdings, prover readiness and transaction list](docs/images/gabara/theme-eclipse-wallet.png)](docs/images/gabara/theme-eclipse-wallet.png) |

### Guided recovery for a voting history from another device

Since v3.1.0 each vote journal (the wallet staking daemon's `z0-wallet.votes` and the finality voter's `votes`) carries the hash of the device that wrote it. A journal copied from another device — for example a desktop `z0-wallet.votes` placed in the Android data directory — is refused (correctly) with *"was made on another machine; a copy must not vote"*, and the staking daemon or voter stops. v3.2.0 replaces that dead end with a guided, history-preserving recovery.

| Wallet — Automatic attestations stopped banner | Review recovery — gates, preconditions and preflight |
| :---: | :---: |
| [![Wallet screen showing the Automatic attestations stopped banner with Review recovery, View redacted details and Cancel buttons above the cached holdings](docs/images/gabara/recovery-banner.png)](docs/images/gabara/recovery-banner.png) | [![Review recovery dialog: owner confirmation checkbox, what will change and what does not change, precondition rows, preflight passed and current health rows](docs/images/gabara/recovery-review.png)](docs/images/gabara/recovery-review.png) |

- **The banner comes from a read-only typed probe** of the journal — never from log or error text — and appears on **Wallet** (wallet journal) and **Staking & Voting** (voter journal) with **Review recovery**, **View redacted details** (whitelisted facts only; no paths, digests, keys or logs) and **Cancel** (dismisses for the session only and changes nothing).
- **Safety gates checked before anything is written:** device credential (screen lock); the wallet unlocked with a fresh passphrase for the wallet journal; the owner's confirmation that the previous signer has stopped **and** automatic restart mechanisms are retired (closing a window is not enough); a verified current app backup (exports made with v3.2.0 write `run/backup.last.json`, a SHA-256 manifest of every exported file); a synced node on the right chain; no restore, update or wallet operation running; all writers stopped (the helper also holds the journal's own lock).
- **What recovery does:** it re-reads the journal and requires the exact bytes the owner reviewed, keeps the original journal **byte-for-byte** as `<journal>.old` (exclusive create — never overwriting a different archive), writes a new journal with a fresh random installation id bound to this device, the same chain, the same floor and every record in order, validates it, renames it atomically and reads it back. A crash resumes from the recorded phase, and repeated taps are idempotent (*already migrated*).
- **What it refuses:** damaged, double/surround-voting, below-floor, wrong-format/chain, unconfirmed, untagged (legacy), wrong wallet/voter, stale (behind the chain) or pre-existing-archive histories are refused with a short code and a safe next step. Never rename, delete or copy a journal by hand, and never copy `run/machine-id`.
- **What it never does:** it signs nothing, holds no spending keys, never moves funds, never edits the host binding, copies a machine id, bypasses registration or starts an empty journal. After recovery the new installation uses new voting session keys and registers them in the next registration window — the current period may be missed, and no reward is promised for epochs without an attestation or vote. Use **Start automatic attestations** in Staking & Voting when ready (fresh passphrase required).
- **Advanced/desktop use:** `z0-wallet vote-journal-status` (read-only probe) and `z0-wallet vote-journal-migrate` (same helper, JSON output). Full procedure, preconditions, refusal codes and post-recovery behaviour: **[docs/RECOVERY.md §5c](docs/RECOVERY.md#5c-guided-recovery-when-a-voting-history-belongs-to-another-device-v320)**; security model: [docs/SECURITY.md](docs/SECURITY.md); troubleshooting: [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).

### Truthful Storage Saver: retention phase and forecast

The Storage screen now derives a **retention phase** from the running node policy, the stored full-proof records, the local height, the reorganisation base, the compiled checkpoint and measured telemetry: *Saver enabled*, *Filling retention window*, *Eligible for pruning*, *Reclaiming space*, *Steady growth measured*, *Paused or blocked* and *Insufficient data*; network finality is shown separately. **A 0 B prune report is normal while the retention window is still filling.** Each Storage Saver surface shows one readable summary with expandable details — the duplicated retention explanations are gone and the irreversible pruning warnings stay visible. The forecast shows measured allocated growth with its window, logical growth, free space now and at fill end, estimated additional fill, eligibility height and time, the post-fill projection (measured only once a real post-fill window exists, otherwise labelled as a projection) and the **estimated time to the configured stop reserve** — the old linear "estimated lifespan" headline is gone, and the constant-rate figure appears only as a clearly labelled scenario, not a forecast or an expiry date. App-wide and chain-only figures, allocation difference, prune-reported bytes and one-time cache compaction are separate figures and are never added together. Retention profiles, the cache limit and the stop reserve are unchanged, and nothing is changed automatically.

[![Node & Storage → Storage in the filling phase: truthful summary, retention phase chip, time to the stop reserve headline, forecast tiles and expandable details](docs/images/gabara/storage-saver.png)](docs/images/gabara/storage-saver.png)

*Synthetic filling-phase fixture in the screenshot: tip 57,793, depth 20,160, first full-proof record 53,001, free 75.0 GB, reserve 5.37 GB, 6.63 GB/day measured over 355 min and 0 B prune-reported → eligible at tip 73,161 (15,368 blocks ≈ 5.34 days); the fill adds ≈ 35.4 GB leaving ≈ 39.6 GB free; the post-fill rate is not yet measurable and the constant-rate figure is labelled as a scenario only.* See **[docs/PRUNING.md](docs/PRUNING.md)**.

**Forecast verification (additional scope).** The Storage and Pruning screens also show the `#saverForecastV2` verification section, fed by `GET /api/storage/forecast` (`forecast::contract_eval`): phase, measured physical growth, first eligible block (`first_full + depth`), blocks and time to eligibility, additional growth before eligibility, free space after that growth, the labelled projected model rate and 30-day projection, reserve and ineffective-reclamation warnings, and separate measured, logical, reclaimed and projection lines. All rates are exact two-decimal decimal strings; the model is never substituted for a measurement; `unconditional_days_left` and `assumes_reclaimed` are always `false`. For the synthetic owner fixture the numbers reconcile as: 6.63 GB/day fill trend, eligibility 73,161, from 57,793 → 15,368 blocks / 5.34 days / 35.38 GB extra growth / 39.62 GB free; projected model 219.15 MB/day and 6.57 GB/30 days; capped model 104.00 MB/day and 3.12 GB/30 days. The 209 MiB/day model (= 219.15 MB/day), the pre-cap recalculation (≈ 196–211 MB/day) and the capped model (≈ 104 MB/day) are separate estimates, and the fill trend is **not** a monthly forecast. Physical reclamation was exercised in the 2027-01-02 remediation on an isolated host ext4 copy of a real mainnet store with the **seven-day Storage Saver profile** (`prune_depth: 20160`, `prune_without_finality: true`, `statements_cache_mb: 256`): `z0d 3.0.2` replayed the store, reported `dropped the proofs of 134 stored blocks (465 MiB reclaimed)`, and the block file's allocated size (`st_blocks × 512`) fell from 45,320,069,120 B to 44,832,440,320 B (**487,628,800 B = 465.0 MiB physically released**) while its logical size stayed 45,320,017,638 B; the statements cache was compacted from 1,330,196,457 B to 243,067,848 B (under the 256 MiB cap). On-device physical reclamation on the tablet's F2FS remains unverified; see [Known limitations](#known-limitations).

### Automatic Staking — owner-approval mode (additional scope)

**Settings → Staking automation → Automatic Staking** (`#autoStakeCard`) and **Staking & Voting → Overview → Automatic Staking** (`#asCard`) add an opt-in card that proposes a **100 Z0 bond** when confirmed spendable funds reach **110 Z0**. It is deliberately **approval mode**: the wallet never signs while spending is locked.

- **Off by default for each wallet.** Enabling needs the fresh-authentication window and binds the authorisation to this wallet's stable identity; it fails closed after a restore, wallet journal recovery or identity change. The fee limit defaults to **0** and is capped at 10 Z0.
- **Exact amounts.** The trigger and the bond use exact integer atoms (110 Z0 = 11,000,000,000 atoms; 100 Z0 = 10,000,000,000 atoms). Immature, bonded, pending, reserved and otherwise unavailable notes are excluded once. Rounded text, incoming-only scans and cached snapshots never authorise a bond.
- **Fees and preparation.** The fee limit defaults to **0** (cap 10 Z0). The prepare route runs the read-only native stake preview (`--plan-json`/`--result-json`/`--max-fee-atoms`, patch 11) and accepts only the server-validated plan: **exactly one 100 Z0 bond**, plus a **same-wallet preparation payment** and note merges only when no exact 100 Z0 note is available. The preview and approval dialog show the preparing inputs, amount sent to self, chain fee floor, preparation and merge fees, change, total fee, remaining after and the fee limit; the total must stay within the owner fee limit, and any nonzero total fee requires `owner_confirmed_fee:true`. Client requests cannot choose `fee`, `send_fee`, `max_fee_atoms` or plan/result paths; the engine never plans an external destination, ordinary send, new beneficiary or limit change.
- **While locked it only queues.** A durable proposal is stored once and shown as **Approval required**. After fresh authentication the preview is refreshed (read-only dry run), recorded with a `run_id` and plan digest, and the owner confirms; if inputs, fees, term, identity or the chain tip changed, fresh authentication and confirmation are required again.
- **Execution and reconciliation.** A confirmed plan runs only while the wallet is unlocked with the fresh-authentication window, through the normal dashboard job path with the official `z0-wallet stake --amount 100 --max-bonds 1 --fee 0 --send-fee 0 --max-fee-atoms <approved limit>` and server-fixed plan/result files under `run/`; the wallet relocks afterwards. A durable intent is saved before the signer starts; the result JSON classifies the outcome (bond submitted → Pending; preparation paid without a bond → `prep_paid_bond_missing`; clean refusal before broadcast → Failed; ambiguous/missing → Unknown). Lost responses, service death or reboot reconcile the original transaction and never replace it on timeout (confirmation requires exactly one new 100 Z0 bond index versus the pre-commit baseline; ambiguous multiple new bonds stay Pending). Unresolved intents show **Reconcile** and a fresh-auth-confirmed **Dismiss** (server-computed evidence; late bonds are archived as `late_bond`). History shows amount, fee, state, confirmation height and next action. **Revoke** is immediate and stops new signatures. The 2027-01-02 remediation build (`a32e9959`) also restores the hot wallet RPC after the read-only preview fingerprint window, so a wallet without the optional live-balances monitor (the default) can preview and commit preparations too; a clean pre-submission failure rolls the durable stake queue back to its pre-run state instead of leaving a stale entry, while any accepted or uncertain submission keeps the queue and is never retried automatically.

| Settings → Staking automation — Automatic Staking (approval mode) | Staking & Voting → Overview — Automatic Staking, approval required |
| :---: | :---: |
| [![Settings Staking automation card: Automatic Staking switch, approved term and fee limit, wallet binding and background permission line](docs/images/gabara/settings-staking-automation.png)](docs/images/gabara/settings-staking-automation.png) | [![Staking & Voting overview: Automatic Staking card in Approval required state with review bond proposal button](docs/images/gabara/automatic-staking.png)](docs/images/gabara/automatic-staking.png) |

| Approve automatic bond proposal — same-wallet preparation, fees and disclosure | Automatic Staking — unresolved preparation paid (`prep_paid_bond_missing`) with Reconcile / Dismiss |
| :---: | :---: |
| [![Approve automatic bond proposal dialog: 100 Z0 bond, preparation fee 0.005 Z0, total fee 0.005 Z0, fee limit 0.01 Z0, preparing inputs 60 and 50 Z0, 100 Z0 to self, 9.995 Z0 change and the disclosure text](docs/images/gabara/automatic-staking-approval.png)](docs/images/gabara/automatic-staking-approval.png) | [![Automatic Staking card in the unresolved prep_paid state: preparing payment detail, fees and enabled Reconcile and Dismiss buttons](docs/images/gabara/automatic-staking-unresolved.png)](docs/images/gabara/automatic-staking-unresolved.png) |

> [!IMPORTANT]
> **Verification status — real isolated devnet (2027-01-02 remediation).** With the final v3.2.0 dashboard code on an isolated one-day devnet that verifies **real upstream PA2-V1 payment proofs**, owner-approved automatic staking ran end to end: (a) a wallet holding **60 + 50 Z0** notes prepared a 100 Z0 note (fee floor 0.005 Z0, change 9.995 Z0, total fee 0.005 Z0, owner fee confirmation required) and created a 100 Z0 bond, confirmed at height 151; (b) a wallet holding **14 × 8 Z0** notes ran **3 consolidation merges** (each 4 × 8 Z0 → 31.993 Z0, 0.007 Z0 each) plus a 4-input preparing payment (100 Z0 to self, 3.972 Z0 change, 0.007 Z0; total fee 0.028 Z0 = 2,800,000 atoms, within a 0.03 Z0 limit), created its 100 Z0 bond and confirmed it at height 437. Plans whose total fee exceeds the owner fee limit were refused before signing; a commit without owner fee confirmation was refused with the disclosure; final balances, change and fees matched the plans exactly; remaining spendable below 110 Z0 left no new proposal or second bond (duplicate prevention). The test node was the upstream `z0d` with two test-only devnet profile patches (payment suite beside dev-native staking; upstream-suite proof limits); no product wallet/dashboard code was patched. Details and evidence paths: [Known limitations](#known-limitations) and [docs/RELEASE_NOTES-v3.2.0.md](docs/RELEASE_NOTES-v3.2.0.md).

> [!NOTE]
> **Observed race — chain tip moves between commit re-plan and the real run.** If a block arrives after the commit route's read-only re-plan but before the real `z0-wallet stake` job takes its own planning snapshot, the real run's plan digest differs (heights only) and the dashboard records the outcome as **Unknown** ("Outcome unknown — reconcile") even though the result JSON says the bond was submitted. Nothing is duplicated or replaced; once the bonds cache shows exactly one new 100 Z0 bond index, **Reconcile** (and the next status poll) confirms it against the recorded bond index. This was reproduced on the isolated devnet (wallet B) and is listed under [Known limitations](#known-limitations).

> [!IMPORTANT]
> **Limitation — no automatic signing while locked.** Unattended bond-only signing while spending is locked is **not supported** by the native wallet today (creating a bond needs the owner keys, restricted attestation keys cannot spend, and `z0-wallet-rpc` has no bond method or scoped capability). `background_permission` and `locked_capability` are always `false`, restricted mode stays disabled, and **every bond requires per-bond owner approval**. A locked bond-only capability needs a new key design and an independent security review, which is not part of this candidate. Details: [docs/RELEASE_NOTES-v3.2.0.md](docs/RELEASE_NOTES-v3.2.0.md), [docs/USER_GUIDE.md](docs/USER_GUIDE.md), [docs/SECURITY.md](docs/SECURITY.md).

### Live balances while locked — read-only full view key (additional scope)

**Settings → Wallet security → Live balances while locked** (`#liveBalancesCard`) is an opt-in, read-only monitor designed around the official **full view key** capability (`z0-wallet export-view-key --full`; watch-only wallet, no spending keys, no spending RPC and no public RPC fallback). It defaults to **off**, enabling and changing the fallback interval (default 60 s, 30–600 s) require fresh authentication, and **Revoke** is immediate.

- **What a full view can and cannot supply.** A full view gives exact spendable through nullifiers, immature funds, incoming deposits and mining rewards. An incoming-only view is only an upper bound and is reported **Unavailable**. Bonds and staking claim rewards come from separately verified read-only sources or are marked unavailable; pending change and pending outgoing stay separate from confirmed funds, and reward counters are subsets that are never added twice.
- **One snapshot across the app.** Overview, Wallet, Rewards and the Staking card show the same snapshot with exact decimal amounts, the balance state (**Live**, **Stale**, **Unavailable**, **Cached**), a text and colour indicator — **Green — Live** (healthy synced node and a fresh canonical scan), **Yellow — Catching up or cached**, **Red — Failed or disconnected** — and the source of each field. A fresh partial scan never turns stale totals green. The eye stays closed while spending is locked, disconnected, unknown or backgrounded.
- **Enrolment, isolated scanner and sealing (v3.2.0 Phase 1).** In the Android app the switch enrols through the native bridge (`Z0Native.watchEnrol(fallbackSeconds)` → `POST /api/watch/enroll` with the fresh-auth window and an unlocked full-mode wallet → `ViewVault.seal` → `POST /api/watch/enable`), revokes through `Z0Native.watchRevoke()` and confirms first when spending is locked (unlocking only for the gesture and locking again afterwards). The app generates the watch-only wallet's own passphrase (never the signing wallet's, never sent to the page or logged), the dashboard exports the full view key into an isolated watch-only wallet (`data/watch/z0-wallet.json`, no spending keys) and deletes its temp secrets; `ViewVault.java` wraps the watch-wallet passphrase with an AndroidKeyStore AES-256-GCM key (`gabara_z0_watch_v1`) in `run/watch.sealed`; it is never exported, logged or notified, and is wiped on opt-out or identity change. `WatchMonitor.java` (owned by `NodeService`) runs the pure `WatchScanner.java` state machine and an isolated watch-only `z0-wallet-rpc` on `127.0.0.1:9941` (`--sync-every 0`, no prover/auto flags, hot-wallet passphrase/prover env scrubbed), writes `run/watch.snapshot.json` and `run/watch.scan.json` atomically and stops/wipes on revoke, identity mismatch, Stop all services, migration and restore quiesce. The dashboard never receives the view key through its API. The card shows honest **Read-only scanner: ready / not ready** text plus bonded/bond-count/staking-reward provenance (from the verified bond cache; unavailable, never zero, when absent), unclaimed reward-account diagnostics and the recent incoming transaction history.

| Settings → Wallet security — live balances while locked | Overview — live snapshot while spending is locked |
| :---: | :---: |
| [![Settings Wallet security live balances card: read-only scanner ready, enrolment switch and fallback interval with provenance notes](docs/images/gabara/settings-live-balances.png)](docs/images/gabara/settings-live-balances.png) | [![Overview with spending locked and a read-only live snapshot: Live Green state, exact holdings and closed eye](docs/images/gabara/live-balances-locked.png)](docs/images/gabara/live-balances-locked.png) |

> [!IMPORTANT]
> **Verification status — emulator-validated (Phase 4).** The scanner state machine, strict RPC parsers, exact-atom ledger cross-checks, canonical/reorg/checkpoint logic, snapshot builder (golden fixture accepted by the Rust parser and evaluated Live/Green), bridge/bridge-security contracts and UI wiring are host-tested. On a local isolated x86_64 Android 16 (API 36) emulator running the actual ARM64 APK through NDK translation against a local synthetic devnet, the Keystore-sealed view material, enrolment/restart, the isolated watch-only scanner staying Live while the spending wallet is locked, block-driven refresh, screen-off refresh, Doze deep-idle refresh and recovery after process kill, bridge interruption and device reboot (after the first unlock) were exercised. The physical tablet was not accessed; first-scan latency and large-wallet history above the 16 MiB parser bound (fails closed, keeps the previous snapshot) remain unexercised on a physical device. Until the first full scan finishes the dashboard shows **Unavailable** (red) — "read-only scanner is not running (no full-view snapshot yet)" — and never falls back to a public RPC or a stale/incoming-only scan to show fresh numbers.

### Private wallet alerts (additional scope)

**Settings → Alerts → Wallet notifications** (`#setAlerts`) adds opt-in private Android notifications for ten event categories, each with its own switch (`#alertCat_<kind>`, grouped **Payments / Rewards / Automatic staking / Monitoring**): incoming payments, mining rewards, matured mining rewards, staking rewards, matured staking rewards, automatic staking proposals, successful bond creation, failed staking attempts, monitoring interruptions and monitoring recovery. The alert engine (`dashboard/src/alerts.rs`, `run/alerts.json` version 2) detects events from the live-balance snapshot, the durable automatic-staking history and the monitor state and keeps a bounded outbox; the Android foreground service runs a `z0-alerts` poller (`NodeService.java`) that polls `GET /api/alerts/outbox`, posts through `WalletAlerts.java` using the pure-Java delivery policy (`WalletAlertsPolicy.java`: cursor + delivered-id dedupe that survives service and app restarts, category toggles, ack) and acknowledges with `POST /api/alerts/ack` (delivered seqs + real permission/blocked state). The channel `z0-wallet-alerts` is `IMPORTANCE_DEFAULT` with `VISIBILITY_SECRET`; every notification is private with a generic public version ("Z0 wallet activity" + a kind-only sentence), lock-screen text is generic — no amounts, addresses, txids, heights or identifiers — and tapping a notification opens the app on **Settings → Alerts** (after the dashboard lock, if enabled). Replayed events are deduplicated, lifecycle restarts are never counted, and when system notifications are blocked the card shows `#alertsBlocked` with **Allow notifications** / **Android settings** buttons while events stay in the in-app history (`#alertsHistory`). Enabling needs fresh authentication; disabling and category switches are immediate. Host checks: `WalletAlertsPolicyTest` (453) + `WalletAlertsDeliveryTest` (433); the app sources compile against the Android platform jar.

> [!IMPORTANT]
> **Verification status — emulator-validated (Phase 4 and 2027-01-02 remediation).** The alert engine, outbox/ack routes, `z0-alerts` poller, `WalletAlertsPolicy` delivery policy, `WalletAlerts.post`, the ten category switches and the notification-tap route are implemented and host-tested. On the local isolated Android 16 emulator with the actual APK, system notifications on channel `z0-wallet-alerts` were delivered and acknowledged for deposit, mining_reward, autostake_proposal, bond_confirmed, bond_failed, monitor_failed and monitor_recovered, with `vis=SECRET` and a generic public version; no duplicate notifications appeared after an app restart; a secure keyguard showed no notification content. The 2027-01-02 remediation run triggered the remaining reward kinds on a local one-day synthetic devnet: **`staking_reward`** ("Staking reward received: 11553.47012742 Z0", height 2940, outbox `staking_reward:2940:5a4bbe0b52b66042`), **`mining_mature`** at heights 2881 and 2962 (8.02602997 Z0 each; no spurious mature alert when the staking claim cache arrived) and **`staking_mature`** at height 5820 (11,553.47012742 Z0, `staking_mature:5820:832b2fb66ec32dbd`), all on channel `z0-wallet-alerts` with the generic public version. The physical tablet was not accessed.

| Settings → Alerts — wallet notifications enabled, categories and history | Settings → Alerts — notifications blocked by Android, in-app history kept |
| :---: | :---: |
| [![Settings Alerts card: notification permission granted, ten category switches and recent alert history](docs/images/gabara/settings-alerts.png)](docs/images/gabara/settings-alerts.png) | [![Settings Alerts card with the Android notifications blocked banner and Allow notifications / Android settings buttons](docs/images/gabara/settings-alerts-blocked.png)](docs/images/gabara/settings-alerts-blocked.png) |

### Embedded core Z0 v3.0.2

The v3.2.0 moves the embedded core from v3.0.1 (`db20455`) to official **Z0 v3.0.2** (tag `v3.0.2`, commit `634501b`); the compiled assume-valid checkpoint is extended to block **56,400** and no consensus rule changes. Checkpoints are a superset of v3.0.1's, so existing restart data is reused **without a first replay**; peers, sync and wallet behaviour follow upstream v3.0.2, and the app keeps its own local proof verification (no public-node fallback, snapshot auto-download or desktop file replacement). All eleven Android patches (the ten v3.1.0 patches plus `upstream-wallet-stake-json.patch`, patch 11) and `miner-parent-watch` apply unchanged. Upgrading in place keeps the wallet, transaction history, voter key, voting journals, staking state, settings and Storage Saver state — export an app backup first (**Settings → Backup & recovery → Export app backup**). See the [v3.2.0 release notes](docs/RELEASE_NOTES-v3.2.0.md).

## Get started

1. **Check your device.** Use Android 9 or newer on a 64-bit ARM device (`arm64-v8a`) with at least 4 GB of RAM. We recommend 6 GB or more. Plan for 60 GB or more of free internal storage for an unpruned node. Space needs grow with the chain. The chain database does not support microSD or USB storage.
2. **Install the APK.** Get the APK and its matching `.sha256` file from the [same release](https://github.com/gabara88/gabara-z0-android/releases/latest). Compare the checksum before installing. Follow the setup prompts for notifications and battery settings.
3. **Choose a wallet mode.** Use **Voting-only** to run the node without a local wallet. To try the wallet, open **Settings → Wallet mode**, choose **Full local wallet** and create an empty wallet.
4. **Watch the first sync.** In **Node & Storage → Node**, check that peers connect, the block height advances and the latest block is recent. Compare the local height with the [Z0 explorer](https://explorer.z0.network/). Wait for a successful wallet scan before relying on the balance.

If a core update shows **Replaying saved blocks**, let the replay finish. If the wallet height is ahead of the node, the balance may be stale while the node catches up. **Don’t clear app data or uninstall to fix sync.** Both remove local files. See [Troubleshooting](docs/TROUBLESHOOTING.md).

### Will the APK work on my device?

| Requirement | What to check |
| --- | --- |
| Device | Android 9 or newer on a 64-bit ARM phone or tablet (`arm64-v8a`). No root required. |
| Memory | At least 4 GB RAM. 6 GB or more recommended. |
| Storage | 60 GB or more of free internal storage recommended for an unpruned node — requirements grow as the blockchain grows. The block file alone used about 46 GB in one test, and an unpruned node grows about 6–6.5 GB/day. Fresh installs arm the one-day proof profile (2,880 blocks + 256 MiB statements cache) after the first caught-up sync; Storage Saver (seven days, 20,160 blocks) is a switch. |

This build doesn’t support 32-bit ARM or x86 devices. It can’t store the chain on a microSD card or USB drive. See [Compatibility](docs/COMPATIBILITY_MATRIX.md) and [Installation](docs/INSTALLATION.md).

The app package is `com.gabara.z0node` (launcher label **Gabara Z0**). The first-run wizard guides through permissions, wallet mode and services. The dashboard is available in the app and at `http://127.0.0.1:8080/` on the device; from a PC run `adb forward tcp:18080 tcp:8080`, open `http://127.0.0.1:18080/` and sign in with your dashboard token from **Settings → Access & security**. For 24/7 operation keep the device on power, allow notifications and exempt the app from battery optimisation; vendor-specific steps are in [Background settings by manufacturer](docs/MANUFACTURER_GUIDES.md).

## App screens

Every screenshot on this page is a synthetic demo captured from the fixture server with fictional data — fictional wallets, addresses, balances, tokens and a fictional demo device; there is no real wallet, key, recovery phrase, token or device identifier in any image. The v3.2.0 images were captured from the final v3.2.0 UI sources via the test-only fixture server (`tests/ui/capture_v320.ps1`); the production-signed build uses the same UI sources. Device acceptance on the physical tablet is still pending and labels and layout can vary by version.

![Gabara Z0 running on Android. The phone shows Storage Saver and the tablet shows system resources (v3.1.0 demo screens).](docs/images/gabara/gabara-android.png)

| Overview — holdings, sync, staking, voting and storage health | Wallet — balance, address, backup controls and transactions |
| :---: | :---: |
| [![Overview: verified holdings, node sync, staking daemon, voting readiness and storage health](docs/images/gabara/overview.png)](docs/images/gabara/overview.png) | [![Wallet: total holdings, prover readiness, wallet address and security and backup controls](docs/images/gabara/wallet.png)](docs/images/gabara/wallet.png) |

| Staking & Voting → Voting — voter status, finality and key registration schedule | Rewards — staking rewards, mining credits and reward-account claims |
| :---: | :---: |
| [![Voter status, finality and key registration schedule](docs/images/gabara/staking-voting.png)](docs/images/gabara/staking-voting.png) | [![Rewards: lifetime recorded staking rewards, rewards by epoch and reward history](docs/images/gabara/rewards.png)](docs/images/gabara/rewards.png) |

| Mining — optional CPU pool miner, hashrate history and worker configuration | Node & Storage → Node — synchronisation, peers, epoch and node controls |
| :---: | :---: |
| [![Mining: miner process, hashrate, shares, thermal protection and pool configuration](docs/images/gabara/mining.png)](docs/images/gabara/mining.png) | [![Node and Storage: synchronisation state, peers, node controls and watchdog status](docs/images/gabara/node-storage.png)](docs/images/gabara/node-storage.png) |

<details>
<summary><strong>More screens: System, Storage Saver, Settings, security controls, updates, phone and tablet layouts</strong></summary>

| System → Resources — CPU, memory, battery and available storage over time | System → Services — service controls and running processes |
| :---: | :---: |
| [![System Resources: CPU, memory, battery and free storage charts with reliability readings](docs/images/gabara/system-resources.png)](docs/images/gabara/system-resources.png) | [![System Services: service controls and process list](docs/images/gabara/system-services.png)](docs/images/gabara/system-services.png) |

| Node & Storage → Storage — Storage Saver filling the retention window (truthful forecast) | Node & Storage → Storage on a phone — Storage Saver controls |
| :---: | :---: |
| [![Gabara Storage Saver in the filling phase: retention phase chip, time to the stop reserve, forecast tiles and expandable retention details](docs/images/gabara/storage-saver.png)](docs/images/gabara/storage-saver.png) | [![Storage Saver controls on a phone: switch, summary and retention phase card](docs/images/gabara/phone-storage.png)](docs/images/gabara/phone-storage.png) |

| Settings → Access & security — dashboard token and device-lock protection | Settings → Updates — Gabara App Updates and official upstream releases |
| :---: | :---: |
| [![Settings Access and security: masked dashboard access token, device lock protection and security facts](docs/images/gabara/security.png)](docs/images/gabara/security.png) | [![Settings Updates: Gabara App Updates card and official z0 upstream releases](docs/images/gabara/updates.png)](docs/images/gabara/updates.png) |

| Settings → Appearance — five-theme picker with previews (Original Dark selected) | System → Device on a tablet — device detection and feature compatibility |
| :---: | :---: |
| [![Settings Appearance screen: the Theme fieldset with painted Eclipse, Nineveh and Kyoto preview cards, classic Dark and Light toggles, and Dark selected](docs/images/gabara/settings-appearance.png)](docs/images/gabara/settings-appearance.png) | [![System Device screen on a tablet portrait viewport: device detection and feature compatibility](docs/images/gabara/tablet-device.png)](docs/images/gabara/tablet-device.png) |

| Automatic Staking — approval required overview card | Automatic Staking — approve same-wallet preparation dialog |
| :---: | :---: |
| [![Staking & Voting overview: Automatic Staking card in Approval required state](docs/images/gabara/automatic-staking.png)](docs/images/gabara/automatic-staking.png) | [![Approve automatic bond proposal dialog with preparing inputs 60 and 50 Z0, fees, change and disclosure text](docs/images/gabara/automatic-staking-approval.png)](docs/images/gabara/automatic-staking-approval.png) |

| Automatic Staking — unresolved preparation paid state | Settings → Staking automation |
| :---: | :---: |
| [![Automatic Staking card in the unresolved prep_paid state with Reconcile and Dismiss](docs/images/gabara/automatic-staking-unresolved.png)](docs/images/gabara/automatic-staking-unresolved.png) | [![Settings Staking automation card: Automatic Staking switch, term, fee limit and wallet binding](docs/images/gabara/settings-staking-automation.png)](docs/images/gabara/settings-staking-automation.png) |

| Settings → Wallet security — live balances while locked | Overview — live balances while spending is locked |
| :---: | :---: |
| [![Settings Wallet security live balances card with read-only scanner details and fallback interval](docs/images/gabara/settings-live-balances.png)](docs/images/gabara/settings-live-balances.png) | [![Overview with spending locked and a read-only live snapshot showing Live Green state and closed eye](docs/images/gabara/live-balances-locked.png)](docs/images/gabara/live-balances-locked.png) |

| Settings → Alerts — notifications enabled | Settings → Alerts — notifications blocked |
| :---: | :---: |
| [![Settings Alerts card: notifications granted, ten category switches and history](docs/images/gabara/settings-alerts.png)](docs/images/gabara/settings-alerts.png) | [![Settings Alerts card with the Android notifications blocked banner](docs/images/gabara/settings-alerts-blocked.png)](docs/images/gabara/settings-alerts-blocked.png) |

| Storage forecast verification (`#saverForecastV2`) — synthetic filling fixture | |
| :---: | :---: |
| [![Storage forecast verification section: phase filling, measured growth, eligibility block, extra growth, free after and projection lines](docs/images/gabara/storage-forecast.png)](docs/images/gabara/storage-forecast.png) | |

</details>

## What you can do

| Section | What you can do |
| --- | --- |
| **Overview** | Verified holdings, node sync, staking daemon, voting readiness and storage health at a glance, plus recent activity and network/epoch cards; the shared v3.2.0 wallet balance snapshot (exact amounts, Live/Stale/Unavailable/Cached state and text indicator). |
| **Wallet** | Send and receive Z0, review transactions and check the last wallet scan; the v3.2.0 balance snapshot with exact spendable, immature, bonded, total, pending change/out, bond count, rewards and per-field sources, plus Settings → Wallet security → Live balances while locked (opt-in; Phase 1 Android scanner wired and emulator-validated — see limitations). |
| **Staking & Voting** | Review bonds, preview a stake, request an exit, pair a voter and check key registration; the v3.2.0 Automatic Staking card (approval-mode 100 Z0 bond proposal, fresh-auth approval, history) and the shared balance snapshot. |
| **Rewards** | Review staking rewards separately from payments and mining receipts. Check claimable rewards where supported; the shared v3.2.0 balance snapshot (reward counters are subsets and are not added twice). |
| **Mining** | Configure optional CPU pool mining, worker count, charging and temperature limits. Mining starts disabled. |
| **Node & Storage** | Check peers, block age, sync progress and physical disk usage. |
| **System** | Inspect service status, resource charts, device compatibility and diagnostic logs. |
| **Settings** | Wallet security, access, staking automation, node, storage, mining, appearance, alerts, updates, backup, advanced options, performance and about. |

### Full node

The app runs the full Z0 node (`z0d`) on the device and connects directly to Z0 mainnet peers — no PC is needed. **Node & Storage → Node** shows the synchronisation state, current and network height, finalised height, connected peers, last block age, epoch, eligible stake weight, node and voter version, uptime, watchdog restarts and the node/voter controls (Start, Restart, Stop). The embedded Z0 core in v3.2.0 is official **Z0 v3.0.2** (commit `634501b`, compiled checkpoint extended to **56,400**, no consensus change); v3.0.1 restart data is reused without a first replay. The previous release v3.1.0 shipped Z0 v3.0.1 (commit `db20455`, checkpoints to block 53,000); v3.2.0 ships eleven client-side patches — see [Embedded core Z0 v3.0.2](#embedded-core-z0-v302).

On v3.0.1 and newer the native **Node screen** is reachable directly from the dashboard sidebar below **System** (and from **System → Services → Open node screen**): node, sync, storage, battery and background cards, Advanced details, and Open control panel / Start / Stop all / Reload.

After a core update the first start migrates the bundled files and reopens the stored chain, shown once as **First replay after the core update N%**; after an unclean stop the node shows **Replaying saved blocks N%**. Let the replay finish. The local node does not expose peer-reported chain heights over RPC, so the sync state uses the node's own tip age, outbound peers and a height-progress clock.

### Wallet management

- **Voting-only** (the fresh-install default) runs the node without a local wallet: no spending keys exist on the device.
- **Full local wallet** uses the bundled official `z0-wallet` / `z0-wallet-rpc` binaries (restricted to loopback). You can create an empty wallet, restore from a 24-word recovery phrase or from a backup file plus recovery key, send and receive Z0 (with QR codes), manage subaddresses, use the address book, review transaction history and export an encrypted backup or the recovery phrase behind fresh re-authentication.
- **External (watch-only)** imports a view key exported from your signing wallet.
- Every payment, stake or bond is previewed (dry run) and confirmed by you. In v3.1.0 the wallet auto-lock is tied to real user actions, "Remember passphrase" uses the auth-bound Keystore vault v2, and transaction previews and refresh outcomes report what actually happened.

### Staking and automatic attestations

**Staking & Voting** has four sub-tabs: **Overview** (composition donut for active, pending, unbonding and exited bonds, epoch and attestation window, the staking daemon card, voting-readiness checklist), **My Bonds** (bond cards with id, amount, activation epoch, status, claims, missed and estimated reward; unbond, withdraw and recover), **Voting** and **Network** (stake, finality, period keys and weekly schedule). Stakes are previewed and confirmed; an unbond exit takes 8 epochs on mainnet.

**Start automatic attestations** launches the official `z0-wallet staking-daemon` with restricted signing. It attests and claims for every active bond in each epoch window and registers weekly/per-period voting keys, while only the staking keystore key stays in memory — see [Can I lock my wallet and keep staking?](#can-i-lock-my-wallet-and-keep-staking).

In v3.2.0, **Automatic Staking** (Settings → Staking automation, and the Automatic Staking card in Staking & Voting → Overview) is an additional opt-in that proposes one 100 Z0 bond when confirmed spendable reaches 110 Z0. It **never signs while spending is locked**: it queues one durable proposal shown as **Approval required**, and after fresh authentication and a refreshed preview the owner confirms the bond, which is then created through the normal wallet job while unlocked. Automatic attestations and Automatic Staking are separate features — see [Automatic Staking](#automatic-staking--owner-approval-mode-additional-scope).

In v3.2.0, if the wallet or voter voting history was written on another device, the daemon stops and **Wallet** / **Staking & Voting** show **Automatic attestations stopped** with a guided **Review recovery** path that keeps the original journal byte-for-byte — see [Guided recovery](#guided-recovery-for-a-voting-history-from-another-device) and [docs/RECOVERY.md §5c](docs/RECOVERY.md#5c-guided-recovery-when-a-voting-history-belongs-to-another-device-v320).

### Voting and rewards

**Voting.** The finality voter (`z0-voter`) runs as a child of `z0d` (which re-spawns it if it exits). **Staking & Voting → Voting** shows the voter process, identity and vote journal, finality status (enabled/active, justified and finalised height, stake floor, period keys, vote pool, offences, parameters), the **Key Registration Schedule** (period and weekly keys) and the pairing card (**Pair this wallet with this tablet's voter**, Show pairing code, Unpair). Voting activates once the network's stake floor is met; until then blocks settle by credit depth and the voter votes automatically once finality activates. **Finality voting pays no separate reward under the current protocol.**

**Rewards.** The **Rewards** screen separates staking rewards, mining credits and reward-account claims. Staking rewards are minted inside the attestation transaction of each epoch (the staking daemon claims them automatically while it runs) and become spendable after the 20,160-block maturity; mining credits are pool credits held by the node in the reward account and turned into a note by an optional claim request. The screen shows lifetime recorded staking rewards, immature and mature amounts, per-epoch and cumulative charts, reward history and the reward-account status. No figure is a promise.

### CPU pool mining

The optional pool miner (official `z0-miner`, QPoW CPU) is disabled by default and independent of the node, staking and voting. In **Mining** you can configure the reward address (validated as a Z0 mainnet address), an HTTPS pool site (default `https://pool.z0.network`), a rig name, CPU workers (1–64, capped by the performance profile) and pause-above-battery-temperature (30–45 °C, hard ceiling 45 °C) plus charging-only. The app pauses the miner when Android thermal status is at or above 3, when the battery is at or above the temperature limit, or (with charging-only) while the tablet is not charging. Hashrate, accepted/rejected shares and pool status come from the miner log. **Solo mining is not supported on Android** (it needs the Linux-only `z0-pool`). v3.1.0 makes Stop miner final (a stopped miner never restarts by itself) and shows saved-versus-active configuration and guard pauses honestly.

### Background services and watchdog

The app runs an Android foreground service that starts and supervises the node `z0d`, the finality voter, the wallet/staking daemon, the dashboard and — only when you enable it — the miner. A watchdog restarts missing processes; an `AlarmManager` watchdog (every 15 minutes) re-arms the service, and the service restarts after reboot. **System → Services** shows the service controls (Start / Restart / Stop node & voter, Start / Restart / Stop miner, Lock spending (keep staking), Stop staking daemon) and the process list with PIDs and uptime. **Settings → Access & security** also offers **Stop all services** (nothing is deleted; open the app again to restart the node service). For 24/7 operation allow notifications and exempt the app from battery optimisation — see [Background settings by manufacturer](docs/MANUFACTURER_GUIDES.md). v3.1.0 improves recovery: a keeper heartbeat file reports the supervision loop honestly, automatic `z0d` respawns are capped (5 per 10 minutes), a stalled node is restarted only when peers allow it, and the `miner-parent-watch` patch makes `z0-miner` stop itself if the app process dies.

### In-app updates

In **Settings → Updates** (also **Node & Storage → Updates**) the **Gabara App Updates** card checks the project's GitHub Releases repository (`gabara88/gabara-z0-android`, configurable) automatically while the node service runs, or when you tap **Check for Updates**. It shows the available version, its release notes, the download size and the update package. Before anything is installed the app verifies the APK's SHA-256 checksum, package name, a strictly newer versionCode and the signing identity, then asks you to confirm (and Android asks again). Your wallet, voter key and vote journal, chain data, settings and Storage Saver settings stay in place across an update. Downgrades and differently signed builds are refused, and installation is blocked while a wallet operation is in progress. Official z0 upstream releases (node, wallet, miner) are listed on the same screen separately and are never installed as app updates.

v3.1.0 tightens update selection and reporting: the updater selects the highest version among published (non-draft) releases, stable installations are offered stable releases only, a release whose tag carries a pre-release suffix (for example `v4.0.0-rc1`) is treated as a pre-release, tags `vX.Y.Z`, `X.Y.Z` and `android-vX.Y.Z` are understood (date-like tags are not versions), unreadable tags are listed as ignored, and a version that cannot be compared shows **Cannot compare versions** instead of claiming the app is up to date. It also adds an install-outcome notice, download retry after a failure and a warning when a running staking daemon will stop during an install.

### Security and privacy protections

- **Protect each credential.** Your dashboard token is separate from your wallet passphrase. Keep both private, along with pairing codes, recovery words and backup keys. Manage the dashboard token in **Settings → Access & security**; the dashboard listens on loopback only (`127.0.0.1:8080`), sessions are server-side 256-bit (only their SHA-256 hash is stored), and CSRF and Origin checks protect state changes.
- **Device-lock protection.** **Settings → Access & security** can cover the dashboard when the device locks or the app is left, pausing rendering and polling while services keep running; unlock with your device lock.
- **Fresh re-authentication.** Moving value or exporting keys, showing the voter pairing code, changing voter pairing, starting the staking daemon and CLI `consolidate` require the passphrase to be re-confirmed within 120 s; wrong in-memory confirmations are throttled (5 free tries, then progressive delays and a 300 s lockout persisted across restarts). Dry-run previews never perform the action.
- **Restricted signing.** The staking daemon never holds spending keys: only the staking keystore key stays in memory (attest, not spend), and the dashboard locks spending and wipes the passphrase when it starts.
- **Encrypted backups.** App backups are encrypted with AES-256-GCM; the archive does not carry dashboard/RPC tokens or device identity files. Sensitive outputs (backup, recovery phrase, view key, pairing code) use **Copy securely** and lose generic Copy/Download buttons.
- **Voting journal integrity.** The vote journal is bound to this installation, a second voter on the same journal is refused, and journals must never be deleted, reset or rolled back to get past a refusal.
- **Network and log hygiene.** Cleartext HTTP is allowed only to `127.0.0.1`/`localhost` (loopback-only network security config). Logs redact tokens.
- **Before sharing screenshots or logs**, hide balances, addresses, QR codes, tokens and device identifiers. Report security issues privately — follow the [security policy](SECURITY.md).

v3.1.0 tightens these controls further: wallet auto-lock tied to user actions, Keystore auth-bound saved-passphrase vault v2 (v1 saves still open and upgrade on the next device-lock unseal or save), re-lock after system prompts, nested export/restore gates, voting-journal `.old` carry-over, kernel `flock(2)` file-lock fallback, pairing-code log privacy (the code is no longer written to `z0d.log`), Recents/`FLAG_SECURE` protection for locked and one-time secret screens, and the storage-key ownership check that stops Storage Saver rewriting a hand-edited `data/z0d.json`. See [docs/SECURITY.md](docs/SECURITY.md) and [docs/RELEASE_NOTES-v3.1.0.md](docs/RELEASE_NOTES-v3.1.0.md).

The v3.2.0 adds guided vote-journal recovery without adding a network listener or privilege: the probe (`vote-journal-status`) is read-only and emits no host hash, installation id, chain id or path; the three new dashboard routes (`POST /api/wallet/vote-journal/{status,prepare,recover}`) sit behind the same loopback session cookie and CSRF token as every other wallet route; recovery requires the device credential, a fresh wallet passphrase for the wallet journal, the owner's confirmation that the previous signer is stopped with automatic restart mechanisms retired, a current verified backup (`run/backup.last.json` — relative paths and digests only, no secrets), stopped writers (the helper also holds the journal's `flock`) and a digest match with the exact bytes the owner reviewed. The helper never edits a host binding, copies a machine id, bypasses registration, drops a record, lowers a floor, overwrites `.old`, rewrites a wallet file or holds spending keys; it signs nothing. The five themes are local procedural artwork with no fetch, storage or timer access, and the Eclipse eye stays decorative and opens only for a confirmed unlocked spending session. See [docs/SECURITY.md](docs/SECURITY.md) and [docs/RECOVERY.md §5c](docs/RECOVERY.md#5c-guided-recovery-when-a-voting-history-belongs-to-another-device-v320).

The v3.2.0 additional scope adds no new listener, Android permission or signing authority. All 19 new routes (`/api/autostake/*`, `/api/watch/*`, `/api/alerts/*`, `/api/storage/forecast`) sit behind the same loopback session cookie and CSRF token; enabling Automatic Staking or live balances, changing their limits, preparing/committing a bond, enrolling watch material, enabling alert notifications and dismissing an unresolved bond intent require the fresh-authentication window, while revoking/disabling/cancelling is always allowed and needs no fresh authentication. Automatic Staking never signs while spending is locked (`background_permission` and `locked_capability` are always `false`; restricted mode stays disabled) and the approval path executes only through the normal wallet job after a fresh unlock. Live balances are read-only: the view key never crosses the HTTP API, the Keystore-sealed `run/watch.sealed` is never exported/logged/notified, and there is no public RPC fallback. Wallet alerts carry generic lock-screen text with no amounts, addresses or identifiers. The per-installation files `run/autostake.json`, `run/watch.json`, `run/watch.snapshot.json`, `run/alerts.json` and `run/wallet.identity` are excluded from backups, and authorisations fail closed after restore, recovery or an identity change. The new cards use the existing theme tokens so all five themes apply. See [docs/SECURITY.md](docs/SECURITY.md).

### Backup and recovery

- **Back up before updating.** Export an app backup in **Settings → Backup & recovery** and make sure your 24 recovery words are offline. Follow the [recovery guide](docs/RECOVERY.md) for wallet backups, the voter key and signing history. Never delete, reset or roll back a signing journal to get past a refusal.
- **Verify your backup** before clearing data or [uninstalling](https://developer.android.com/training/data-storage/app-specific) — both remove local app files.
- Backups export an encrypted file plus a 32-byte recovery key; both are shown once and deleted from the dashboard. Store them offline and separately.
- **Restore** from the Wallet (recovery phrase, or backup file plus recovery key) or restore a full app backup on a new device or after a reinstall (**Settings → Backup & recovery**). v3.1.0 validates the archive before anything is stopped, quarantines restored journals/keys under `run/previous-device/`, and keeps the installation signing-locked until you confirm activation with the device credential. A test-signed APK cannot update a production-signed installation — use the encrypted backup to move between signing identities.
- **v3.2.0 — verified-current-backup record and guided recovery.** App exports made with v3.2.0 also write `run/backup.last.json`, a SHA-256 manifest of the exported files (relative paths and digests only, no secrets). Guided vote-journal recovery uses it to confirm the backup is current before anything is changed; backups exported by older versions have no record, so export once with v3.2.0 first. See [Guided recovery](#guided-recovery-for-a-voting-history-from-another-device) and [docs/RECOVERY.md §5c](docs/RECOVERY.md#5c-guided-recovery-when-a-voting-history-belongs-to-another-device-v320).
- For an interrupted prune or an unusable chain store, see [Database recovery](docs/DATABASE_RECOVERY.md) and the [recovery guide](docs/RECOVERY.md) before deleting anything.

## Can I lock my wallet and keep staking?

**Yes, for existing bonds.** In **Staking & Voting**, choose **Start automatic attestations** and confirm when prompted. The staking service uses a restricted key. Once it is running, you can lock spending and leave the service to attest for eligible bonds.

![The wallet eye closes when spending locks and opens when spending unlocks](docs/images/gabara/wallet-eye.gif)

*An open eye means spending is unlocked. Staking can continue with the eye closed. In v3.2.0 the same rule applies in all five themes: Eclipse shows the large eye in the hero and the other four themes keep the classic status eye.*

The eye shows the **spending lock**. Check **Staking & Voting** separately for the staking service and voter status, especially after installing an update or restarting the app. Keep the node synced and [allow background operation](docs/MANUFACTURER_GUIDES.md).

**Automatic attestations do not create new bonds.** To stake more Z0, preview the amount and fee, then confirm the transaction yourself. In v3.2.0, **Automatic Staking** is a separate optional feature (Settings → Staking automation): when confirmed spendable reaches 110 Z0 it proposes one 100 Z0 bond, but it never signs while spending is locked — you must authenticate freshly and confirm the refreshed preview before the bond is created through the normal wallet job. See [Automatic Staking](#automatic-staking--owner-approval-mode-additional-scope).

<details>
<summary><strong>Automatic attestations have their own status</strong></summary>

Here, spending is unlocked and the staking daemon is stopped. The card shows the daemon status, mode (restricted signing while running) and whether the wallet is unlocked for spending.

![Staking Daemon card: stopped, wallet unlocked for spending, Start automatic attestations](docs/images/gabara/attestations.webp)

</details>

## Gabara Storage Saver

Open **Node & Storage → Storage** and look at **Physical blockchain size**. This is the space used on disk. The block file can still appear much larger because the filesystem can free space within the file.

| Profile | Recent blocks kept with full proofs | Statements cache |
| --- | ---: | ---: |
| **One day** · default for fresh installs after sync | 2,880 | 256 MiB |
| **Seven days** · Storage Saver on | 20,160 | 256 MiB |
| **Stock** · Storage Saver off | At least 40,320 | Unbounded |

**One day** uses the least space. **Seven days** keeps a longer history of full proofs. **Stock** prunes eligible proofs only below the checkpoint. Existing installations can retain earlier settings. Check the active profile after updating.

**Fresh installations arm the one-day profile automatically.** In v3.0.0 a new installation starts with **Storage Saver** in **Waiting for initial sync**. Once the node is genuinely caught up — running, answering, with peers and new blocks arriving — and stays that way, the app saves the **one-day profile** (`prune_depth 2880`, the upstream z0 3.0.0 default depth, with the 256 MiB statements cache) and performs **one controlled graceful restart** when no wallet operation or voting duty is active. The status becomes **Active** once the node runs with those settings. Network finality (a separate network-wide state shown next to the status) is not required. The one-day profile keeps only about one day of full proofs, so a reorganisation deeper than 2,880 blocks is not followed.

**Your ON/OFF choice is permanent.** Turn Storage Saver on or off in **Settings → Storage**, **Node & Storage → Storage** or **Node & Storage → Pruning**. The five statuses are **Active**, **Waiting for initial sync**, **Activation pending** (saved and waiting for the node restart), **Disabled** and **Error**. ON selects the seven-day Storage Saver profile (20,160 blocks + 256 MiB cache). OFF selects the **stock retention profile** (40,320 blocks, proofs pruned only below the assume-valid checkpoint, unbounded statements cache — the z0 2.2.0 stock rule), not the more aggressive one-day default: on z0 3.0.0 a node without prune settings keeps only one day. A **Storage retention profiles** card offers the three explicit choices — **Seven days** (20,160), **One day** (2,880, upstream default) and **Stock** (40,320, checkpoint only) — each confirmed before it is saved. Turning Storage Saver off is permanent — automatic mode never turns it back on. Existing installations keep their storage settings through the v3.0.0 migration (Storage Saver ON stays 20,160; archive and custom depths are kept; an opt-out keeps the 2.2.0 stock retention), and custom `z0d.json` settings are never overwritten. In v3.1.0 Storage Saver also records a fingerprint of the storage keys it wrote and never rewrites a `data/z0d.json` edited outside it. The v3.2.0 adds a separate **retention phase** chip and truthful forecast beside these five switch states (see [Truthful Storage Saver](#truthful-storage-saver-retention-phase-and-forecast)); a 0 B prune report is normal while the retention window is still filling, and the old linear "estimated lifespan" headline is replaced by the estimated time to the configured stop reserve, with the constant-rate figure shown only as a labelled scenario.

When active, **Storage Saver** keeps the latest **20,160 blocks** in full (the one-day profile keeps 2,880). It can replace eligible older blocks with summaries and free space on supported devices. It limits the statements cache (a rebuildable lookup index of block statements) to **256 MiB** and rebuilds older entries as needed.

> [!IMPORTANT]
> **Pruning is irreversible.** The node replaces eligible older proofs with summaries. It cannot follow a chain reorganisation deeper than the full proofs it retains. Switching to a longer profile cannot recover proofs already removed. Turning Storage Saver off won’t bring them back; you’ll need a backup or another node that still has those proofs.

### How much space does it save?

- **Measured on one tablet** — The first pruning pass and cache reduction freed **2.70 GiB** in a one-time test. Over the next hour the block file grew by **311 MiB** in file length but used only **158 MiB** of additional disk space. One hour can’t establish a daily savings rate.
- **Projected daily growth** — After the seven-day window fills, the model estimates about **209 MiB per day** (219 MB), down from roughly **6–6.5 GB per day** without pruning. That’s a projected **96–97% reduction in daily growth**. It is a projection, not a multi-day measurement. Total storage still grows, and long-term savings vary by device and chain activity.

[Read the measurements, assumptions and trade-offs](docs/PRUNING.md#measured-results-and-projections) · [View the Storage Saver screen](docs/images/gabara/storage-saver.png)

<details>
<summary><strong>Tablet results and Windows comparison</strong></summary>

On the test tablet (measured when Storage Saver first activated), pruning and the one-time cache reduction freed **2.70 GiB** of disk space. Over the next hour the block file grew by **311 MiB** in file length but used only **158 MiB** of additional disk space. One hour can’t establish a daily savings rate. Longer-term figures are labelled: the **Optimised growth** projection and, until enough measured samples exist, the post-fill growth projection are projections or estimates — not multi-day measurements; **Measured daily growth** comes from measured physical (allocated) samples (3 stable samples over at least 20 min). The v3.2.0 replaces the linear lifespan headline with the estimated time to the configured stop reserve, accounting for post-fill growth once a real post-fill window exists; until then the constant-rate figure appears only as a clearly labelled scenario (not a forecast or an expiry date), and a 0 B prune report is normal while the retention window is still filling. [docs/PRUNING.md](docs/PRUNING.md) lists the measured results separately from the model projections; the statements-cache cap moves the projected daily saving to about 98.4 % once it binds, and the conservative **96–97 %** headline is kept.

The official Z0 v3.0.0 release reclaims digest-record space on Linux, macOS and Windows; Gabara's Android build uses `fallocate` hole punching on whole file-system blocks (ext4/F2FS), skipped automatically on a file system where punching releases nothing. No Windows benchmark was run.

</details>

## Known limitations

- **v3.2.0 release (published 2027-01-02).** App 3.2.0 (versionCode 36, embedded core Z0 v3.0.2) is production-signed with the same release key as v3.0.3–v3.1.1 hotfix (certificate SHA-256 `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`), non-debuggable, APK Signature Scheme v3. Source commit `e459b254cba0bad7b0a36a3ab239171920699a83`; documentation HEAD `8355da54…` was verified to contain only markdown changes, and the final documentation commit is `cca639e` (two later markdown-only commits, `d5faa43` and `cca639e`). **Production-signed APK:** `GabaraZ0Node-v3.2.0-release.apk`, **49,414,667 B**, SHA-256 `c33ae9c409bff33565589b93b74e67a8dec7dcfc892fd164967b9ab592831ca3` (second build byte-identical). Verified on local isolated environments only with synthetic wallets: x86_64 Android 16 (API 36) emulator with the actual production-signed ARM64 APK through NDK translation against a fresh synthetic one-day devnet (installed APK bytes equal the release, non-debuggable, synthetic wallet unlock/balance, live-balances enrolment and live snapshot, automatic-staking bond created with the bundled SA2 prover present on a `verifier:"dev-native"` node and confirmed at height 81, actual Android notifications for `mining_reward` (id 23006, height 82), `mining_mature` (id 23001, heights 2881 and 2962), `staking_reward` (id 23007, height 2940) and `staking_mature` (id 23002, height 5820), and in-place upgrade from the production-signed private v3.1.1 to v3.2.0 preserving data); acceptance harness 62/62 with the owner comparator exit 0 on the production-signed APK; in-app updater metadata recognition in an isolated loopback test; privacy/secret scan 0 hits. The earlier test-signed pre-production candidate (`b241812f…d5b6`) passed direct upgrades from v3.0.3 and v3.1.0 and the earlier host/emulator checks. The physical tablet was not accessed.
- **Automatic Staking is owner-approved approval mode only.** Unattended bond-only signing while spending is locked is **not supported** by the native wallet today (the owner keys are needed to create a bond; restricted attestation keys cannot spend; `z0-wallet-rpc` has no bond method or scoped capability). `background_permission` and `locked_capability` are always `false`, restricted mode stays disabled, and every bond needs per-bond fresh owner authentication and confirmation. The acceptance evidence for the bond cases is approval-mode (owner-confirmed), not locked signing. Implementing a locked bond-only capability needs a new key/relation design and an independent security review; it is not done.
- **Automatic Staking — isolated devnet verification scope and one observed race.** Real automatic preparation (60 + 50 Z0 notes; fee 0.005 Z0; change 9.995 Z0) and merging (14 × 8 Z0 notes; 3 merges of 4 notes to 31.993 Z0 each, merge fees 0.021 Z0 total; 4-input preparation fee 0.007 Z0; change 3.972 Z0; total 0.028 Z0) were verified on a local one-day devnet whose `z0d` was the upstream node with **two test-only devnet profile patches** (payment suite beside dev-native staking; upstream-suite proof limits, because the upstream 100-bit PA2-V1 proofs exceed the 4 MiB mainnet relay cap) and with the candidate host dashboard binary; no product wallet or dashboard code was patched for that test. On mainnet, OpenVM proofs use the bundled `sa2-prover`; the precedence fix was verified on the emulator with the bundled prover present and working on a dev-native node (`verifier:"dev-native"`, bond `44cb8699…5745` confirmed at height 81). **Observed race:** if a block is mined between the commit route's read-only re-plan and the real `z0-wallet stake` job's own planning snapshot, the real-run plan digest differs in heights and the dashboard records the outcome as **Unknown** ("Outcome unknown — reconcile") even though the result JSON recorded the bond; nothing is duplicated or replaced, and the next status/reconcile pass confirms the recorded bond index once the bonds cache shows exactly one new 100 Z0 bond. This was reproduced once on the devnet wallet B (confirmed at height 437 after the cache refresh) and is a usability/state-classification limitation, not a funds-safety issue.
- **Live balances while locked — emulator-validated (Phase 4).** The Android scanner (`WatchMonitor.java` + pure `WatchScanner.java`), bridge enrolment/revocation (`Z0Native.watchEnrol`/`watchRevoke`), Keystore sealing (`ViewVault.java`), dashboard routes and UI card/history/bond provenance are wired and host-tested. On the local isolated x86_64 Android 16 emulator running the actual ARM64 APK against a synthetic devnet: enrolment/sealed view material round-tripped, the watch-only rpc kept the snapshot Live while spending was locked, the snapshot refreshed after new blocks, with the screen off and under forced Doze deep idle, and recovered after app restart, bridge loss and reboot (after the first unlock). Not exercised: physical-device behaviour, first-scan latency from a large wallet birthday, large-wallet history (a `get_transfers` reply above the 16 MiB parser bound fails closed and keeps the previous snapshot) and pruned-node behaviour. The bond figures come from the separately verified signing-wallet bond cache (`run/wallet.bonds.json`); when it is absent, unparseable or stale (>30 min or >256 blocks) the snapshot reports `bonds_known:false` and those figures are shown as **Unavailable**, never zero. There is no public RPC fallback.
- **Wallet alerts — emulator-validated (Phase 4).** The alert engine/outbox/ack routes (`dashboard/src/alerts.rs`, `main.rs`), the pure-Java delivery policy (`WalletAlertsPolicy.java`, 453 + 433 host checks), the publishing class (`WalletAlerts.java`, generic `setPublicVersion`, `VISIBILITY_SECRET`, PendingIntent to Settings → Alerts), the `NodeService` `z0-alerts` poller (SharedPreferences `z0_alerts` cursor + delivered ids, CSRF-protected ack, backoff) and the Settings → Alerts card (master switch, ten `#alertCat_<kind>` category switches, blocked-banner actions, privacy note, `#alertsHistory`) are implemented and host-tested. On the emulator, Android notifications were delivered/acked for deposit, mining_reward, autostake_proposal, bond_confirmed, bond_failed, monitor_failed and monitor_recovered (`vis=SECRET` + generic public version, no duplicates after restart, no notification content on a secure keyguard); the ten category switches render and persisted via the API. The 2027-01-02 remediation run triggered the remaining reward kinds on a local one-day synthetic devnet: `staking_reward` at height 2940 (11,553.47012742 Z0), `mining_mature` at heights 2881 and 2962 (8.02602997 Z0 each; no spurious mature alert when the staking claim cache arrived) and `staking_mature` at height 5820 (11,553.47012742 Z0), all on channel `z0-wallet-alerts` with the generic public version. Remaining: the physical tablet was not accessed.
- **Storage Saver verification.** The forecast contract view (`GET /api/storage/forecast`, `#saverForecastV2`) is host-tested against the synthetic owner fixture. Physical reclamation was exercised on 2027-01-02 on an isolated host ext4 copy of a real mainnet store (height 49,157) with the seven-day Storage Saver profile and a host `z0d 3.0.2` (`--features pqzk`): after a one-time replay it logged `dropped the proofs of 134 stored blocks (465 MiB reclaimed)`; `blocks.z0` allocated size (`st_blocks × 512`) fell from 45,320,069,120 B to 44,832,440,320 B (**487,628,800 B = 465.0 MiB released**), its logical size stayed 45,320,017,638 B, and `blocks.z0.statements` was compacted from 1,330,196,457 B to 243,067,848 B (under the 256 MiB cap; verification evidence is retained privately and is not included in the repository). **Projected storage savings and forecasts are projections, not measured savings** until enough measured post-fill samples exist; the 6.63 GB/day figure is a filling-phase fixture trend. On-device physical reclamation on the tablet's F2FS, the app-driven Storage Saver restart flow on a physical device and the `reclaim` path for hole-less store copies remain unverified; an on-demand `getblockinfo` for an old height took 479–488 s with the bounded statements cache (misses rebuilt from the block store) and timed out during capture.
- **Acceptance harness is test-only.** The v3.2.0 release-checks adapter and drivers under `tests/acceptance/` run a synthetic offline chain with synthetic wallets and are never part of the APK or the production dashboard. On the production-signed APK (`GabaraZ0Node-v3.2.0-release.apk`, SHA-256 `c33ae9c4…1ca3`, source commit `e459b25`) the browser-driven real-UI acceptance run passed all 62 approval-mode scenarios (`ACCEPTANCE ok=True total=62 passed=62 failed=0`) and the owner's comparator `check.py --mode approval check` exited 0 (`62 supplied scenarios agree with the contract`); the earlier test-signed candidate `b241812f…d5b6` also passed. The adapter core agrees at API/runtime level. Real native bond creation on a devnet was exercised separately on the emulator (approval flow on the production-signed APK and earlier test-signed build) and on the isolated PA2-V1 devnet (preparation and merging); the physical tablet was not accessed.
- **Device coverage.** Compatibility beyond the reference device (a Samsung Galaxy Tab A11+, ARM64, Android 16) is untested; 32-bit ARM devices and x86 emulators are not supported. Help fill in [docs/COMPATIBILITY_MATRIX.md](docs/COMPATIBILITY_MATRIX.md) with your results.
- **Storage.** Proof pruning is irreversible; old proofs cannot be restored by disabling Storage Saver. The chain database must stay in app-private internal storage — moving it to microSD or USB is not implemented. Storage estimates are model projections when not measured and are labelled as such.
- **Mining.** The optional miner is off by default, pool-only, and pauses on thermal or battery limits; solo mining is not supported on Android.
- **Device acceptance.** App 3.2.0 (versionCode 36) was production-signed with the same release key as v2.2.0 and v3.0.0–v3.1.0 (certificate SHA-256 `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`) and published 2027-01-02. Android device acceptance of the v3.2.0 runtime paths (device-lock/Keystore prompts, Recents/`FLAG_SECURE`, SAF backup/restore, in-app update install, live-balance scanner, wallet alerts, automatic staking, mining controls, sync/watchdog behaviour) was not performed as part of the automated validation — install the published build through the tablet's **Settings → Updates**; compatibility beyond the reference device (a Samsung Galaxy Tab A11+, ARM64, Android 16) is untested.
- **Verification scope (production-signed v3.2.0 release, source `e459b25`).** Host validation on the final sources: dashboard Rust 359/0 on Windows and 377/0 on Linux (Docker `rust:1.96`, including unix-only tests); Java 3142/0 (14 suites); hardening 2026/0; API smoke 392/0; UI self-test 666/666/0; update simulation 97/0, update_android 220/0, v2.2.0 compatibility 44/0, update-health 20/0, deterministic APK 20/0; acceptance 62/62 with the owner's comparator exit 0 on the production-signed APK; docs links 306/0; native patch 11 tests: lib 224, stake_preview 20, stake_dry_run 25, stake_run 2, stake_timing 2, CI lock list 61/0, clippy (two pre-existing lints allowed) clean. Production build (clean LF clone of docs HEAD `8355da5`, verified markdown-only over approved source `e459b25`; final documentation commit `cca639e`): nine ARM64 binaries with all 11 patches, production-signed APK `GabaraZ0Node-v3.2.0-release.apk` **49,414,667 B** SHA-256 `c33ae9c409bff33565589b93b74e67a8dec7dcfc892fd164967b9ab592831ca3` (v3-only signature, one signer, production cert `12b961d3…0f02`, non-debuggable; second build byte-identical); privacy/secret scan of the clean source, production APK and production binaries with the private term list: 0 hits. Isolated-environment validation on the production-signed APK with synthetic wallets: x86_64 Android 16 emulator (live balances, auto-stake bond with bundled prover on dev-native node, reward notifications incl. `staking_reward`/`mining_mature`/`staking_mature`, production v3.1.1 → v3.2.0 in-place upgrade), plus host ext4 mainnet-store Storage Saver pruning (487,628,800 B physically released). Earlier test-signed pre-production candidate `b241812f…d5b6`: acceptance, direct upgrades from v3.0.3 and v3.1.0, and the devnet PA2-V1 preparation/merge run. Known remaining limitations: physical tablet not accessed; emulator verification used the production-signed APK against synthetic devnets; automatic bond creation remains owner-approval mode only (locked automatic bond creation is not implemented); the host devnet used two test-only node profile patches (payment suite beside dev-native staking; upstream-suite proof limits); a chain tip moving between the commit re-plan and the real run records Unknown until reconciled (no duplicate; observed once); live balances and wallet alerts were verified on the emulator only; Storage Saver physical reclamation was verified on a host ext4 copy, not on the tablet's F2FS, and Storage Saver savings/forecast figures are projections until enough measured samples exist (an old-height `getblockinfo` took 479–488 s with the bounded statements cache); reboot monitoring resumes after the first device unlock; the upstream SA2/PA2 prover binaries are not bit-for-bit reproducible across builds (the other seven binaries and the APK for fixed binaries are); GitHub Actions `ci`: pull request #1 run 53210903282 passed (host-tests, ui-selftest, wallet-lock-tests); main run 53211820303 failed only in the `tests/host/test_update_android.sh` harness (a SIGPIPE race under `pipefail`: 11 false missing-code checks; product code unaffected), fixed in test-harness-only commit `f37190f`; main run 53212457433 passed; the manual `android-build.yml` workflow was not run.
- **Not offered.** No external storage relocation, no solo mining, no desktop app; Storage Saver estimates are projections until enough measured samples exist.

See [docs/ROADMAP.md](docs/ROADMAP.md) and [docs/MIGRATION_V3.md#known-limitations-and-coverage](docs/MIGRATION_V3.md#known-limitations-and-coverage).

## Documentation

| I want to… | Start here |
| --- | --- |
| Set up a phone or tablet | [Installation](docs/INSTALLATION.md) · [Compatibility](docs/COMPATIBILITY_MATRIX.md) · [Background settings by manufacturer](docs/MANUFACTURER_GUIDES.md) |
| Learn the controls | [User guide](docs/USER_GUIDE.md) · [Feature list](docs/FEATURE_INVENTORY.md) |
| Diagnose a problem | [Troubleshooting](docs/TROUBLESHOOTING.md) · [Wallet and voter recovery](docs/RECOVERY.md) · [Guided vote-journal recovery (§5c)](docs/RECOVERY.md#5c-guided-recovery-when-a-voting-history-belongs-to-another-device-v320) · [Database recovery](docs/DATABASE_RECOVERY.md) |
| Review v3.2.0 | [v3.2.0 release notes](docs/RELEASE_NOTES-v3.2.0.md) · [Five themes](docs/USER_GUIDE.md) · [Truthful Storage Saver](docs/PRUNING.md) · [Security model](docs/SECURITY.md) |
| Review the v3.2.0 additional scope | [Release notes — limitations](docs/RELEASE_NOTES-v3.2.0.md#what-is-not-enabled--unverified-in-this-release) · [User guide](docs/USER_GUIDE.md#v320-additional-scope--automatic-staking-live-balances-alerts-and-forecast-verification) · [API routes](docs/API.md#http-route-inventory) · [Acceptance harness](tests/acceptance/README.md) |
| Understand the design | [Architecture](docs/ARCHITECTURE.md) · [Security model](docs/SECURITY.md) · [Storage rules](docs/PRUNING.md) |
| Follow development | [Roadmap](docs/ROADMAP.md) · [Changelog](CHANGELOG.md) · [All releases](https://github.com/gabara88/gabara-z0-android/releases) |

<details>
<summary><strong>Full document index</strong></summary>

| Document | Content |
|---|---|
| [docs/INSTALLATION.md](docs/INSTALLATION.md) | requirements, install, first run, 24/7 operation, backups, updates (incl. upgrade to v3.2.0 and upgrade from v3.0.3 to v3.1.0) |
| [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md) | toolchain, build steps, patches, signing (incl. release builds), reproducible build, tests, privacy scan |
| [docs/USER_GUIDE.md](docs/USER_GUIDE.md) | dashboard sections, native startup screen, five themes (v3.2.0), v3.2.0 automatic staking / live balances / alerts / forecast verification, wallet/staking/voting/rewards/mining, Storage Saver, configuration files |
| [docs/PRUNING.md](docs/PRUNING.md) | Gabara Storage Saver — retention profiles, eligibility, hole-punch backend, statements cache, automatic activation, retention phase and forecast (v3.2.0), forecast verification contract, measured results and projections, the one-way caveat |
| [docs/MIGRATION_V3.md](docs/MIGRATION_V3.md) | v3.0.0 upgrade: upstream pins, safe asset/config migration, first replay, legacy storage settings, tablet steps, known limitations and coverage |
| [docs/RELEASE_NOTES-v3.2.0.md](docs/RELEASE_NOTES-v3.2.0.md) | v3.2.0 release notes (published 2027-01-02; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.1.0.md](docs/RELEASE_NOTES-v3.1.0.md) | v3.1.0 release notes (remediation; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.0.3.md](docs/RELEASE_NOTES-v3.0.3.md) | v3.0.3 release notes (Z0 core v3.0.1: faster sync; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.0.2.md](docs/RELEASE_NOTES-v3.0.2.md) | v3.0.2 release notes (in-app update fix on Android 12+; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.0.1.md](docs/RELEASE_NOTES-v3.0.1.md) | v3.0.1 release notes (restore fix, navigation cleanup; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.0.0.md](docs/RELEASE_NOTES-v3.0.0.md) | v3.0.0 release notes (also the GitHub release text) |
| [docs/SECURITY.md](docs/SECURITY.md) | threat model, key handling, dashboard/API security, permissions, secrets layout, privacy and release hygiene |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | components, supervision, data layout, wallet bridge, Storage Saver backend, telemetry |
| [docs/API.md](docs/API.md) | dashboard HTTP routes and native bridge reference |
| [docs/RECOVERY.md](docs/RECOVERY.md) | backup/restore, wallet recovery, voter key/journal safety, guided vote-journal recovery (§5c, v3.2.0), v3.2.0 opt-in authorisations after restore/recovery/identity change (§5d) |
| [docs/DATABASE_RECOVERY.md](docs/DATABASE_RECOVERY.md) | safe copies, replay/recovery, prune journal |
| [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) | common problems and fixes |
| [docs/COMPATIBILITY_MATRIX.md](docs/COMPATIBILITY_MATRIX.md) | honest device compatibility status |
| [docs/MANUFACTURER_GUIDES.md](docs/MANUFACTURER_GUIDES.md) | per-manufacturer background-reliability settings |
| [docs/FEATURE_INVENTORY.md](docs/FEATURE_INVENTORY.md) | feature map of the dashboard |
| [docs/ROADMAP.md](docs/ROADMAP.md) | current release, next steps, known limitations |
| [docs/PHASE17_PROTOCOL_INVESTIGATION.md](docs/PHASE17_PROTOCOL_INVESTIGATION.md) | official wallet/staking/voting/rewards/mining protocol notes |
| [CHANGELOG.md](CHANGELOG.md) | version history |
| [SECURITY.md](SECURITY.md) | how to report vulnerabilities |
| [CONTRIBUTING.md](CONTRIBUTING.md) | ground rules and where changes go |
| [tests/ui/README.md](tests/ui/README.md) | UI/API test harness |
| [tests/acceptance/README.md](tests/acceptance/README.md) | v3.2.0 release-checks acceptance harness (test-only synthetic adapter, approval-mode self-test driver, owner comparator usage) |

</details>

## Build and contribute

The Android app lives in [app/](app/). The Rust dashboard and updater live in [dashboard/](dashboard/). The build applies [Android patches](patches/) to [upstream sources](native/).

Follow the [build guide](docs/BUILD_GUIDE.md) to set up the toolchain, then run these commands from the repository root (Linux/WSL, or Git Bash on Windows):

```bash
export ANDROID_NDK_HOME=/path/to/android-ndk-r28c
export RUSTUP_TOOLCHAIN=1.96.0
export Z0_JDK_BIN=/path/to/jdk-17/bin Z0_BUILD_TOOLS_DIR=/path/to/build-tools/37.0.0 Z0_ANDROID_JAR=/path/to/platforms/android-36/android.jar
bash scripts/build_android.sh     # nine ARM64 binaries -> dist/android-arm64/
bash scripts/build_apk.sh         # -> dist/apk/z0node.apk (+ .sha256)
```

For a non-debuggable, release-signed build for distribution (`Z0_RELEASE=1` with your own keystore) and signing details, see [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md#signing).

Use the [UI and API test harness](tests/ui/README.md) with fictional wallets. Run the [privacy scan](docs/BUILD_GUIDE.md#privacy-scan-before-sharing-any-build) before sharing builds or logs. See [Contributing](CONTRIBUTING.md) for the project guidelines.

<details>
<summary><strong>Repository layout</strong></summary>

```text
app/                 Android app: manifest, res/ (adaptive launcher icon, AppTheme), Java sources
                     (NodeService, MainActivity, DashboardActivity, StoragePolicy, BackupZip, ...),
                     libs/ (ZXing core 3.5.3 + licenses, checksums), assets/network/ (official
                     mainnet network bundle: genesis.json, payment-suites, stake-suites, epoch-roots)
dashboard/           z0-dashboard (Rust std + qrcodegen): main.rs (HTTP API, status, Storage Saver
                     backend, v3.2.0 additional-scope routes), wallet.rs, insights.rs, forecast.rs
                     (v3.2.0 retention forecast + contract view), autobond.rs (v3.2.0 automatic
                     staking approval engine), viewwatch.rs (v3.2.0 live-balances state machine),
                     alerts.rs (v3.2.0 wallet alert policy), vote_journal.rs (v3.2.0 guided
                     recovery), sha256.rs, ui.html, ui.css, ui.js, ui_icons.svg,
                     gabara-wallet-eye.js, ui_logo.jpg
dashboard/updater/   z0-updater: upstream release checker + --app app-update check
native/              pristine upstream snapshots: z0 v3.0.2 (commit 634501b; v3.1.0 shipped
                     v3.0.1 db20455), z0-Miner v1.0.0, z0-Wallet v3.0.1 (desktop reference),
                     z0-Voter (docs-only)
                     (z0 is MIT; z0-Miner is Apache-2.0 — see NOTICE)
patches/             Android patches: lock fallbacks, v3 storage (hole punch, probe gate, legacy
                     config keys) + storage tests, statements cache; upstream wallet patches
                     (owner binder, dry-run safety, refresh flush-save, claim-binding pairing);
                     journal safety (Z0_MACHINE_ID vote-journal host binding, ever_issued voter
                     marker, atomic staking journal with restore barrier); log privacy (ten
                     patches on native/z0 listed in CI / host-test order; scripts/build_android.sh
                     applies the three upstream-wallet-* patches first, then the rest); plus
                     miner-parent-watch (F090: z0-miner stops itself when the app process dies;
                     applied to native/z0-Miner; companion patches/miner-parent-watch.md)
scripts/             android_env.sh, build_android.sh, build_apk.sh, ZipFix.java, update_android.sh,
                     secret_scan.sh (+ scan_image_meta.pl, utf16_extract.pl, find_archives.pl),
                     storage_measure.sh, move_data_to_sdcard.sh (experimental draft, not supported)
config/              example configuration (z0d pruning/archive, voter.addr, storage simulation,
                     installed-releases.json)
tests/host/          pure-Java helper tests (367) + StoragePolicy (88) + AssetSync/ReplayLog (126)
                     + SyncPolicy (102) + NodeRpcJson (97) + C2Helpers (204: KeeperHeartbeat, WatchdogPolicy, MinerGuard) + WP3Helpers (30: MinerActive) + WP4Helpers (41: AppUpdate busy/outcome/verified helpers) + WP4InstallGuard (45: AppUpdateManager.install() against Android stubs and a loopback mock) + VoteJournalRecovery (276) + WalletAlertsPolicy (453: v3.2.0 private-by-default wallet alerts, ten kinds incl. Phase 2) + WalletAlertsDelivery (433: v3.2.0 Phase 2 Android alert delivery — outbox parsing, delivered-id set, category toggles, duplicate prevention across restarts, locked/unlocked content + generic public version, permission denied, poster failure, cursor/more rules, bounded-retention trimmed_below jump, server sequence-regression rewind, ack body) + WatchHelpers (565: v3.2.0 Phase 1 identity/settings/decisions, strict RPC parsers, bonds, ledger cross-checks, golden snapshot fixture, loopback HTTP client) + WatchScanner (315: pure refresh/canonical/reorg/catch-up/backoff state machine); fixtures/watch-snapshot.golden.json (shared with the Rust golden test);
                     Android hardening source contract (2026); update-health (20); update_android.sh
                     host tests (217: replay, stopped node, wallet-busy guard, offline check); published v2.2.0
                     updater compatibility (44); run_native_tests.sh (the eleven-patch native stack on a
                     clean copy: z0-wallet lib + os_lock/stake_journal/stake_signer/stake_history/
                     vote_duty tests + z0-node z0d bin tests; --node-tests adds the z0-node
                     statements, pruning_staking and epoch_roots produce_final targets);
                     check_docs_links.sh (README/docs relative link, image and anchor check)
tests/ui/            UI harness: fixture server + fictitious fixtures, 666-step self-test,
                     API smoke test, local screenshot/layout capture scripts (capture_v320.ps1,
                     capture_v310.ps1, capture_rc11.ps1, capture_screens.ps1, capture_eye_gif.ps1;
                     captures are git-ignored; only the small curated set on this page is
                     published; see tests/ui/README.md)
tests/acceptance/    v3.2.0 release-checks acceptance harness (test-only, synthetic chain):
                     acc_adapter.rs (includes the production autobond/viewwatch/alerts/forecast
                     modules via #[path]), acc_selftest.rs (62 approval-mode cases headless),
                     acceptance.js + run_acceptance.sh/.ps1 (real-UI run via the test-only
                     ACC_MODE=1 fixture server, evidence under tests/acceptance/out/), generated
                     acc_selftest_out.json; never compiled into the APK; see its README.md
tests/punchtest/     standalone hole-punch filesystem test tool (Rust + libc)
tests/locktest/      Rust file-lock probe (historical)
docs/                installation, build, user, architecture, API, pruning, security, recovery,
                     database recovery, troubleshooting, roadmap, compatibility, manufacturer
                     guides, feature inventory, protocol investigation, release notes
assets/              project icon
.github/             CI workflows and issue templates: ci.yml (host tests, API smoke, update simulation,
                     v2.2.0 compat, UI self-test job) ran on GitHub for the v3.2.0 release pull request
                     and main; android-build.yml (ARM64 binaries + APK + privacy scan) is manual/tag-triggered
                     and has not run on a CI runner yet
```

</details>

## Testing and privacy scan

```bash
(cd dashboard && cargo test --release --locked)          # 359 tests on Windows / 377 on Linux in Docker (incl. unix-only tests) for the final v3.2.0 release
(cd dashboard/updater && cargo test --release --locked)  # 13 tests
Z0_JDK_BIN=/path/to/jdk-17/bin bash tests/host/run_java_tests.sh   # 3142 checks = 367 + 88 + 126 + 102 + 97 + 204 + 30 + 41 + 276 + 453 + 433 + 565 WatchHelpers + 315 WatchScanner + 45
bash tests/host/test_android_hardening.sh                          # 2026 Android source-contract checks
bash tests/host/test_update_health.sh                              # 20 checks
bash tests/host/test_update_android.sh                             # 220 checks (update_android.sh host tests)
bash tests/host/test_v220_updater_compat.sh                        # 44 checks (frozen v2.2.0 snapshots)
bash tests/host/run_native_tests.sh [--node-tests]                  # eleven-patch native stack: z0-wallet + z0d bin tests on a clean patched copy (--node-tests adds the z0-node statements/pruning/epoch-root suites; the ~66k-block bond-exit test is #[ignore]d)
bash tests/host/check_docs_links.sh                                 # README/docs relative links, images and anchors
# v3.2.0 acceptance harness (test-only, synthetic chain, --edition 2021 required):
rustc --edition 2021 tests/acceptance/acc_selftest.rs -o tests/acceptance/acc_selftest.exe
#   then: tests/acceptance/acc_selftest.exe --inputs <package>/inputs-approval.json [--oracle contract_approval.json]
# real-UI acceptance run (test-only fixture server ACC_MODE=1 + headless Chrome + evidence):
bash tests/acceptance/run_acceptance.sh --apk <candidate.apk> --commit <full-git-commit>
bash scripts/secret_scan.sh --all-files --terms /path/to/private-terms.txt
```

The v3.2.0 additional-scope modules add 51 tests in `dashboard/src/autobond.rs`, 50 in
`viewwatch.rs`, 38 in `alerts.rs`, 7 in `autostake_plan.rs` and 18 in `forecast.rs` (incl. 4 contract tests), included in
the dashboard suite (359 tests on Windows / 377 on Linux); the Java total (3142 checks) includes `WalletAlertsPolicyTest` (453 checks),
`WalletAlertsDeliveryTest` (433 checks), `VoteJournalRecoveryTest` (276), `WatchHelpersTest` (565) and `WatchScannerTest` (315). The acceptance harness under `tests/acceptance/` drives the
owner's 62 approval-mode scenarios against a synthetic offline chain (test-only; see
[tests/acceptance/README.md](tests/acceptance/README.md)); its adapter core is verified at
API/runtime level against the comparator contract, and the verified real-UI run result and final
release commit/APK hash are recorded in the [v3.2.0 release notes](docs/RELEASE_NOTES-v3.2.0.md).

The UI self-test (666 steps, checked-in [selftest-report.json](tests/ui/selftest-report.json): 666 passed, 0 failed; unchanged — it has no new steps for the additional-scope cards), API smoke test (392 checks) and isolated update simulation (`tests/ui/update_sim_test.sh`, 97 checks with the real updater and simulated newer releases) run against fixtures with fictitious wallets and a fictional demo device; see [tests/ui/README.md](tests/ui/README.md). The fixture server embeds the production `forecast.rs` module and must be built with `rustc --edition 2021`. The miner parent-watch patch on `native/z0-Miner` carries its own `parent_watch` unit tests and integration tests on Windows (including a forced-kill supervisor runtime test) in the patched crate — see [CHANGELOG.md](CHANGELOG.md). The screenshot/layout capture scripts are local-only: they write into a git-ignored `screenshots/` folder. Only the small curated set of app screens shown on this page is published in the repository; the full capture set is not. The curated v3.2.0 set (five themes, guided recovery, truthful Storage Saver) is regenerated with `tests/ui/capture_v320.ps1` against the v3.2.0 fixture server after checking the fixture's app/core identity; the README banner is composed locally from those synthetic captures.

Privacy scan status at the v3.2.0 release: the release scan over the clean source tree, the production APK and the production binaries, including the private term list, reports **98 checks / 0 hits**. The v3.1.0 release scan was 93 checks / 0 hits (default clean-tree) and 108 checks / 0 hits (terms list with binaries and APK). The published images under [docs/images/gabara/](docs/images/gabara/) are fixture captures with synthetic demo data — fictional wallets, addresses, balances, tokens and a fictional demo device only; their PNG/WebP files carry no descriptive metadata (including the locally composed v3.2.0 banner and the theme, recovery and Storage Saver screenshots).

## License and credits

**Made by Gabara** for the [Z0 community](https://z0.network/). This project is available under the [MIT License](LICENSE). The upstream Z0 projects and bundled libraries retain their own licenses. See [NOTICE](NOTICE) for credits and third-party terms.

This project packages and patches third-party open-source software — official z0, z0-Wallet, z0-Voter, z0-Miner, ZXing core, the qrcodegen crate and the updater's Rust crates (ureq, serde_json and their transitive dependencies pinned in `dashboard/updater/Cargo.lock`) — whose licenses and notices are preserved in their source directories or crate metadata and summarised in [NOTICE](NOTICE). "Z0" and the names of the upstream projects belong to their respective authors. This project is an independent community packaging effort and is not an official Z0 release.

<details>
<summary><strong>Support my work</strong></summary>

If you enjoy using the app and would like to support my work, here is my Z0 address. Thank you for your support! :)

All features are available to everyone. Donations are optional. Verify the Z0 mainnet address in **Settings → About → Support my work** before sending.

**Z0 mainnet · Short address**  
You can also check this address in **Settings → About → Support my work**.

```text
z01zrpa7cchh9pwrjaj8nwt0hvjuyfk68fty9jxwgms80fp8qmxxgcf5ld2cfc
```

</details>
