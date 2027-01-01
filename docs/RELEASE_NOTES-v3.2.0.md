# Gabara Z0 Android v3.2.0 — release notes (local candidate, not published)

> **Status: local candidate on branch `feat/v3.2.0`; nothing pushed, tagged, published or
> installed.** Target: app **3.2.0 (versionCode 36)**, package `com.gabara.z0node`, embedded core
> **Z0 v3.0.2** (upstream commit `634501b2083c47bebe2b03067f4345696a4d50fe`) with the ten
> client-side patches plus `miner-parent-watch` on z0-Miner v1.0.0 — no consensus change. Public
> downloads, the release tag and the published v3.1.0 records remain untouched until the owner
> approves publication; production signing is performed only after the acceptance review.

## Highlights

### 1. Automatic attestations: guided recovery for a voting history from another device

Since v3.1.0 each vote journal carries the hash of the device that wrote it. A journal copied
from another device (for example a desktop `z0-wallet.votes` placed in the Android data
directory) is refused — correctly — with *"was made on another machine; a copy must not vote"*,
and the staking daemon stops. v3.2.0 replaces that dead end with a guided, history-preserving
recovery:

- **Wallet and Staking & Voting** show **Automatic attestations stopped** — *"This wallet's
  voting history belongs to another device. Confirm the previous signer has stopped before
  reviewing recovery."* — with **Review recovery**, **View redacted details** and **Cancel**.
  The banner comes from a read-only typed probe of the journal, never from log or error text.
- **Review recovery** explains what changes and what does not, and checks: device credential;
  unlocked wallet + fresh passphrase (wallet journal); the checkbox that the previous signer has
  stopped and automatic restart mechanisms are retired (closing a window is not enough); a
  **verified current backup** (export an app backup; v3.2.0 writes `run/backup.last.json` with a
  SHA-256 of every exported file); a synced node on the right chain; writers stopped.
- The helper archives the original journal **byte-for-byte** as `<journal>.old` (never
  overwriting a different archive), writes a new journal with a fresh random installation id on
  this device, the same chain, the same floor and every record in order, stages and validates it,
  renames atomically and reads it back. It is resumable after a crash at any step and repeated
  taps are idempotent (*already migrated*).
- It **refuses** damaged, double/surround-voting, below-floor, wrong-format/chain, unconfirmed,
  untagged (legacy), wrong-wallet/wrong-voter, stale (behind the chain) or pre-existing-archive
  histories with a short code and a safe next step — never a manual rename or copy.
- It never edits the host binding, never copies a machine id, never bypasses registration and
  never starts an empty journal; it signs nothing and holds no spending keys (the wallet is
  opened read-only; a legacy format-1 wallet file is refused, not rewritten).
- **After recovery**: the new installation uses new voting session keys; the previous
  installation's key for the current key period remains the registered one until the next
  registration window (the daemon reports *not registered by this installation* for that period
  and votes nothing); carried bond-tagged records keep refusing double/surround votes across
  installations. **No reward is promised** — epochs without an attestation or vote earn nothing.
  The wallet balance is marked cached until the next successful scan. The status card separates
  bond status, spending lock, node health, voter status, daemon health (running process vs
  registration pending vs attested this epoch) and signing eligibility. Use **Start automatic
  attestations** when ready (fresh passphrase; this locks spending and blocks sends while
  restricted attestation continues).
- For the voter journal the app briefly stops `z0d` and `z0-voter` while the helper writes
  (the dashboard stays up) and resumes the node service afterwards.
- Advanced/desktop use: `z0-wallet vote-journal-status` (read-only typed probe) and
  `z0-wallet vote-journal-migrate` (same helper; JSON output; exit 0 only on success). See
  `docs/RECOVERY.md` section 5c.

### 2. Storage Saver: truthful retention phase and forecast

- One readable summary per Storage Saver surface with expandable details; the duplicated
  retention explanations are gone; irreversible pruning/reorg warnings remain visible; the
  chosen profile (seven-day Saver default), cache limit and stop reserve are unchanged and
  nothing is changed automatically.
- The dashboard now derives the retention **phase** from the running policy, the stored
  full-proof records, the local height, reorg base, compiled checkpoint and measured telemetry:
  *Saver enabled*, *Filling retention window*, *Eligible for pruning*, *Reclaiming space*,
  *Steady growth measured*, *Paused or blocked*, *Insufficient data*. Network finality is shown
  separately. A **0 B prune report is normal while the window is still filling**.
- It shows measured allocated growth with its window, logical growth, free space, estimated
  additional fill, projected free space at fill end, estimated eligibility height/time, the
  post-fill projection and — once a real post-fill window exists — the measured post-fill rate.
  App-wide and chain-only figures are separate; allocation difference, prune-reported bytes and
  one-time cache compaction are never added together.
- The linear "estimated lifespan" headline is replaced by **estimated time to the configured
  stop reserve**, accounting for the post-fill rate. If free space (or projected free space at
  fill end) reaches the reserve first, an immediate warning is shown. When no trustworthy
  post-fill rate exists yet, the UI says so and shows the old constant-rate figure only as a
  clearly labelled scenario — not an expiry date.
- Example (the owner's device in the filling phase, used as a synthetic regression fixture):
  tip 57,793, depth 20,160, first full-proof record 53,001, free 75.0 GB, reserve 5.37 GB,
  6.63 GB/day measured over 355 min, 0 B prune-reported → records are eligible at tip 73,161
  (15,368 blocks ≈ 5.34 days at 30 s); the fill adds ≈ 35.4 GB leaving ≈ 39.6 GB free; the
  post-fill rate is not yet measurable and the 10.5-day constant-rate figure is labelled as a
  scenario only.
- Further savings investigations are separate and do not change validation or retention rules.

### 3. Embedded core: official Z0 v3.0.2

- `native/z0` moves from v3.0.1 (`db20455`) to **v3.0.2** (tag `v3.0.2` → commit
  `634501b2083c47bebe2b03067f4345696a4d50fe`; 51 files changed, including the compiled
  assume-valid checkpoint `main.bin` extended to **56,400** blocks).
- Checkpoints are a superset of v3.0.1's, so existing restart data is reused without a first
  replay; peers, sync and wallet behaviour follow upstream v3.0.2. No consensus change; the app
  keeps its own local proof verification and does not adopt desktop-only behaviours (public-node
  fallback, snapshot auto-download, desktop file replacement).
- All ten Android patches and `miner-parent-watch` re-checked on the v3.0.2 source and apply
  unchanged (the extended journal-safety patch applies byte-identically).
- Pins updated: `Z0D_GIT_DESCRIBE=g634501b`, core version `3.0.2 (g634501b)`, `AssetSync`,
  `config/installed-releases.json` (`z0` → `v3.0.2`), dashboard compiled checkpoint 56,400. The
  app network bundle is unchanged (the 114 app files are byte-identical to the v3.0.2 release
  `network/`; three archive metadata files are not read by `z0d`).
- z0-Miner stays pinned at v1.0.0; z0-Wallet v3.0.2 is a desktop GUI release and is reported
  for review without changing the app's v3.0.1 desktop-reference inventory pin.

### 4. Five themes: Original Dark, Original Light, Eclipse, Nineveh, Kyoto

- **Settings → Appearance → Theme** offers the two original designs (unchanged; Dark stays the
  default) plus three illustrated themes from the Gabara Z0 Theme Kit: **Eclipse** (dark nebula
  with the large realistic eye in the overview hero), **Nineveh** (sunset walls and palms) and
  **Kyoto** (paper, red sun, pines). Preview cards and theme backgrounds are drawn locally in
  the page — no external assets, fonts, network requests or tracking; preview data never
  leaves the app.
- Switching is immediate and persists in the existing dashboard preferences cookie across
  restarts and upgrades; an unknown stored value falls back to dark. The top-bar toggle keeps
  alternating between the original Dark and Light base designs.
- The Eclipse eye is the same procedural iris/lash renderer at a sharper scale for the large
  hero, decorative only, and only a confirmed unlocked spending session opens it; it closes for
  a spending lock, attestation-only mode, unknown state, disconnect and backgrounding, waits for
  fresh status on return, respects reduced motion and low-power settings and runs no idle
  animation. The other four themes keep the original small status eye. Text alternatives and
  the accessible state label are unchanged.
- Nineveh status colours were adjusted so chips, status text and operation cards meet WCAG AA
  contrast on their actual backgrounds; the other four themes were re-measured. The theme code
  is self-contained (no fetch/XHR/WebSocket/Image/eval/storage or timers) and is covered by
  static hardening pins and new self-test steps.

### 5. CI failures from the v3.1.0 publication run resolved

- **Android hardening contract (65 failures on the Ubuntu runner):** a harness race, not failing
  contracts — `grep -q` closed its pipe at the first match, the producer then died with SIGPIPE
  and `set -o pipefail` reported the pipeline as failed for large method bodies. The harness now
  uses pipe-draining matchers and awk loops that read to EOF (`line_of` is pure bash); every
  assertion is unchanged. Verified on Windows Git Bash and on Linux (Docker, mawk): 1472 passed,
  0 failed on both.
- **Native storage pruning test (`a_store_that_cannot_punch_holes_is_not_rewritten`, 8 vs 12):**
  a wrong test expectation in a unix-only test — with prune depth 4 at tip 12 the cutoff is
  `tip − depth = 8`, so 8 records are rewritten, not 12. The expectation is corrected with a
  comment; production pruning code is unchanged and nothing is relaxed.

### 6. Automatic Staking — owner-approval mode (additional scope)

The additional v3.2.0 release-checks scope adds an opt-in **Automatic Staking** card. It is
deliberately an **approval-mode** feature: the bond is created only after per-bond fresh owner
authentication and confirmation, never by a locked background signer.

- **Where:** **Settings → Staking automation → Automatic Staking** (`#autoStakeCard`, switch
  `#setAutoStake`, approved term, fee limit `#asFeeLimit`, approved wallet binding, background
  permission line and **Revoke automatic staking** `#asRevoke`) and **Staking & Voting →
  Overview → Automatic Staking** (`#asCard`: state `#asState`, reason `#asReason`, next action
  `#asNext`, confirmed count `#asConfirmedCount`, history `#asHistory`, **Review bond proposal**
  `#asReviewBtn`). The approval dialog is `#asApprovalModal` with **Approve with fresh
  authentication** (`#asApproveBtn`) and, after the refreshed preview, **Confirm & create bond**
  (`#asConfirmBondBtn`).
- **Opt-in, default off per wallet.** Enabling requires the fresh-authentication window
  (`POST /api/autostake/enable`); a cancelled or failed confirmation leaves the setting
  unchanged. The authorisation is bound to the stable wallet identity (`run/wallet.identity`, a
  SHA-256 prefix of the wallet's public v2 header salt, written on first unlock) and persisted in
  `run/autostake.json` (0600). It **fails closed** on a restore pending, a wallet journal
  recovery, an identity mismatch, a missing identity or a corrupt state file (the corrupt file is
  kept as `run/autostake.json.corrupt`).
- **Trigger and amount.** When confirmed spendable funds reach **110 Z0** (exact integer atoms,
  11,000,000,000) the engine creates exactly **one 100 Z0 bond** (10,000,000,000 atoms) owned by
  that wallet and leaves the remainder minus approved fees. Immature, bonded, pending, reserved
  and otherwise unavailable notes are excluded once. The trigger never uses rounded display text,
  an incoming-only scan or a cached snapshot to authorise a bond.
- **Fees.** The default is zero unattended fees until the owner chooses a limit; the limit is
  capped at 10 Z0 (`POST /api/autostake/fee`). The engine's policy enforces the approved cap and
  requires explicit owner disclosure/confirmation for a fee above the cap or a nonzero fee at
  exactly 110 Z0 that would leave less than 10 Z0; the denomination is never changed to absorb a
  fee. In this approval build the executable production plan is fixed at exactly one 100 Z0
  bond with fee 0: a `send_fee` request field is refused, and the dry run must show an exact
  prepared note (`dry run: nothing created`, no preparation wording).
- **Preparation (synthetic tests only in this build).** The engine can plan an exact-input
  **self-payment to the same wallet** (never an external destination, ordinary send, new
  beneficiary or limit change) and the 62-scenario acceptance harness exercises that path on a
  synthetic ledger. The production prepare/commit routes **refuse same-wallet preparation**
  (`allow_preparation` → error) until a verified fee preview for preparation exists; on a device
  a split balance therefore stays at **Approval required** and no preparation payment is signed.
- **While spending is locked the engine never signs or submits.** When the wallet is locked and
  eligible, it queues **one** durable proposal and shows **Approval required** (Settings →
  Staking automation and Staking & Voting). After the owner completes fresh authentication, the
  preview is refreshed with a read-only stake dry-run (`POST /api/autostake/approve/prepare`) and
  the owner must confirm (`POST /api/autostake/approve/commit`). If inputs, balance, fee limit,
  term, wallet identity or chain tip changed, the prepared digest no longer matches and a fresh
  authentication and confirmation are required (`inputs changed; fresh authentication and
  confirmation required`).
- **Execution through the normal signer.** A confirmed plan is executed only while the wallet is
  unlocked with the fresh-authentication window, through the normal dashboard wallet job path
  with the official `z0-wallet stake --amount 100 --max-bonds 1` (zero fee, no `send_fee`, no
  preparation); the wallet relocks after the job. A durable Submitting intent and a starting job
  marker are written **before** the signer starts, so status polls cannot move a fresh
  submission to Unknown while the job starts. No consensus change, no locked signer, and the
  restricted attestation path is untouched.
- **Reconciliation, not replacement.** On a lost response, service death or reboot the original
  transaction is reconciled first (`POST /api/autostake/reconcile`); a timeout alone never
  creates a replacement, a job exit never confirms a bond (only a cached bonds list fetched
  at/after approval that shows exactly one new exact-100-Z0 bond index versus the pre-commit
  baseline does; two or more new bonds are ambiguous and stay Pending), and reconcile refuses
  foreign txids. Only one pending bond exists at a time. History records amount, fee, state,
  confirmation height and next action.
- **Revoke.** **Revoke automatic staking** / `POST /api/autostake/disable` is immediate and needs
  no fresh authentication: it cancels a proposed proposal, stops approved-but-not-broadcast
  intents and keeps broadcast intents only for reconciliation. No further signature is permitted.

> **Disclosed limitation — no unattended signing while locked.** Unattended bond-only signing
> while spending is locked is **not supported** by the native wallet today: creating a bond needs
> the owner keys, the restricted attestation keys cannot spend, and `z0-wallet-rpc` has no bond
> method or scoped capability. `background_permission` and `locked_capability` are always
> `false`; restricted mode stays disabled; **every bond requires per-bond owner approval**.
> Implementing a locked bond-only capability needs a new key/relation design and an independent
> security review, which is not part of this candidate.

### 7. Live balances while locked — read-only full view key (additional scope; opt-in)

- **Where:** **Settings → Wallet security → Live balances while locked** (`#liveBalancesCard`,
  switch `#setWatch`, fallback interval `#setWatchFallback` with **Save interval**, **Revoke
  live-balance access** `#watchRevoke`). The consistent snapshot cards appear on **Overview**
  (`#ovSnapshot`: `#ovSpendableExact`, `#ovTotalExact`, `#ovBalanceState`, `#ovIndicator`),
  **Wallet** (`#wSnapshot`: `#wSpendableExact`, `#wImmatureExact`, `#wBondedExact`,
  `#wTotalExact`, `#wPendingChangeExact`, `#wPendingOutExact`, `#wBondCount`, deposits, mining and
  staking rewards, scan and node height, `#wBalanceState`, `#wIndicator`, `#wStatusText`, and the
  per-field source list) and **Rewards** (`#rwSnapshot`), with the spending-lock text
  (`#spendLockState`) and eye state (`#eyeStateText`).
- **Opt-in, default off.** Enabling needs fresh authentication (`POST /api/watch/enable`); a
  cancelled or failed confirmation persists nothing. The fallback scan interval defaults to
  **60 s** and is clamped to **30–600 s** (`POST /api/watch/fallback`). **Revoke**
  (`POST /api/watch/disable`) is immediate: it disables `run/watch.json`, wipes
  `run/watch.snapshot.json` and records `secret_accessible:false`.
- **Official full view key only, read-only.** The design uses the official full view key
  capability (`z0-wallet export-view-key --full`) with an isolated watch-only wallet
  (`create-watch`): no spending keys, no spending RPC and no public RPC fallback. A full view
  gives exact spendable through nullifiers, immature funds, incoming deposits and mining rewards;
  an incoming-only view is only an upper bound and is always reported **Unavailable**. Bonds and
  staking claim rewards come from separately verified read-only sources or are marked
  unavailable. Pending change and pending outgoing stay separate from confirmed funds, and reward
  counters are subsets that are never added to the total again. The dashboard never receives the
  view key through the HTTP API.
- **One snapshot, text and colour states.** The balance state is **Live**, **Stale**,
  **Unavailable** or **Cached**; the indicator is **Green — Live** (healthy synced node and a
  fresh canonical full-view scan), **Yellow — Catching up or cached**, or **Red — Failed or
  disconnected**. The status is always shown in text as well as colour. A fresh partial scan
  never turns stale totals green. The wallet eye stays closed while spending is locked,
  disconnected, unknown or backgrounded, and opens only for a Live snapshot with spending
  unlocked, the screen unlocked and the app in the foreground.
- **Keystore-backed sealing.** `ViewVault.java` wraps the view material with an AndroidKeyStore
  AES-256-GCM key (alias `gabara_z0_watch_v1`) and stores only the nonce and ciphertext in
  `run/watch.sealed` (owner-only, atomic write). The sealed file is never exported (the
  `BackupZip` allowlist does not include it), logged, shown in the WebView or placed in a
  notification; `wipe()` removes it and the Keystore alias on opt-out or identity change; `open()`
  returns nothing for a missing, corrupt, tampered or invalidated key/file. The class is
  compile-checked only in this candidate.
- **Delivered in this candidate:** the read-only state machine, exact-atom ledger accounting,
  canonical/reorg rollback, catch-up planning, field provenance and JSON contract
  (`dashboard/src/viewwatch.rs`), the `/api/watch/*` routes and the `status.watch` object, the UI
  snapshot cards and the Android sealing class.

> **Disclosed limitation — Android scanner not wired (release blocker for device use).** The
> Android background scanner that would export and enrol the full view key through the
> Keystore-sealed vault, run the isolated watch-only `z0-wallet-rpc` and write
> `run/watch.snapshot.json` is **not wired in this candidate**. Without a built snapshot the
> dashboard reports **Unavailable** (red) — *"read-only scanner is not running (no full-view
> snapshot yet)"* — and `POST /api/watch/enable` reports `scanner_ready:false` with an
> explanatory notice. The app never falls back to a public RPC or to a cached/incoming-only scan
> to show fresh numbers. Writing screenshots/lock-screen state, Doze catch-up and the Keystore
> round-trip on Android are **device-unverified**.

### 8. Private wallet alerts (additional scope; opt-in)

- **Policy:** `dashboard/src/alerts.rs` (host-tested) and Android `WalletAlertsPolicy.java`
  (320 host checks) define the private-by-default policy for **deposit**, **mining_mature**,
  **staking_mature**, **bond_confirmed**, **bond_failed** and **monitor_failed** alerts: a
  generic lock-screen text with no amounts, addresses, txids, heights or identifiers, dedupe of
  replayed event IDs, lifecycle markers (`restart`, `replay_same_events`) that are not alerts,
  and graceful in-app history when notification permission is denied.
- **Android plumbing:** `WalletAlerts.java` owns the `z0-wallet-alerts` NotificationChannel
  (`IMPORTANCE_DEFAULT`, `VISIBILITY_SECRET` lock-screen visibility) and the
  POST_NOTIFICATIONS check; `NodeService` creates the channel at service start. Posting is
  best-effort and never throws.
- **Where:** **Settings → Alerts → Wallet notifications** (`#setAlerts` switch). When the system
  permission is denied the card shows `#alertsBlocked` (*"System notifications are blocked —
  alerts stay in the in-app history."*); the deduplicated in-app history is `#alertsHistory`.
  Enabling requires fresh authentication; disabling is immediate; settings and the redacted
  history are stored in `run/alerts.json` (0600). `GET /api/alerts/status` returns only generic
  public titles/bodies per kind.

> **Disclosed limitation — delivery not wired.** End-to-end delivery from dashboard events to
> Android system notifications (polling and posting from the dashboard to `WalletAlerts`) is
> **not wired in this candidate**. The policy, channel class and Settings card exist and are
> host-tested/compile-checked, but a queued bond proposal or a deposit is not guaranteed to raise
> an Android system notification. Device behaviour (lock-screen redaction, permission dialog,
> notification rendering) is **device-unverified**.

### 9. Storage Saver forecast verification — contract view (additional scope)

- **Contract view:** `forecast::contract_eval` maps the existing Storage Saver forecast into
  `GET /api/storage/forecast` (also `status.storage_saver.forecast.contract`) and the
  `#saverForecastV2` section on the Storage and Pruning screens: `#fcPhase`, `#fcMeasured`,
  `#fcEligible`, `#fcRemaining`, `#fcDays`, `#fcExtra`, `#fcFreeAfter`, `#fcModel`, `#fcProjMb`,
  `#fcProj30`, the `#fcReserveWarn` and `#fcReclaimWarn` banners, and separate measured, logical,
  reclaimed and projection lines.
- **Truthfulness rules:** all rates are exact two-decimal strings in decimal units; eligibility is
  `first_full + depth` and the cutoff is `tip − depth`; measured physical allocated growth is
  never mixed with logical growth, actual reclamation, prune-log counters or conditional
  projections; the model is labelled `projected` and never substituted for a measurement;
  `unconditional_days_left` and `assumes_reclaimed` are always `false`; insufficient samples give
  `null` values and **Insufficient samples** rather than a number; reserve and ineffective
  reclamation are flagged separately.
- **Owner fixture (synthetic regression input, not a measurement on the tablet):** 6.63 GB/day
  fill trend; first eligible block 73,161; from tip 57,793 → 15,368 blocks, 5.34 days, 35.38 GB
  additional growth before eligibility and 39.62 GB free space after growth; projected model
  219.15 MB/day and 6.57 GB/30 days; with the 256 MiB statements cache cap modelled, 104.00 MB/day
  and 3.12 GB/30 days.
- **Three different estimates, kept apart:** the earlier **209 MiB/day** model is **219.15 MB/day**
  in decimal units; the recalculation before the cap is **196–211 MB/day**; the capped model is
  about **104 MB/day**. The 6.63 GB/day fill trend is a short filling-phase rate and must not be
  multiplied by 30 as a monthly forecast. Physical reclamation is verified only by the existing
  Linux hole-punch tests; on-device physical measurement on Android remains **unverified**.

## Upgrade and compatibility

- v3.2.0 keeps the guided vote-journal recovery from the private v3.1.1 hotfix; versionCode 36 is
  higher than the hotfix's 35, so a hotfixed installation upgrades normally once published.
- The three new opt-ins are **off by default** on upgrade; enabling Automatic Staking, live
  balances or wallet notifications requires fresh authentication. No new Android permission is
  requested (notifications use the existing `POST_NOTIFICATIONS`). The per-installation state
  files `run/autostake.json`, `run/watch.json`, `run/watch.snapshot.json`, `run/alerts.json` and
  `run/wallet.identity` are not in the backup allowlist and are never exported or restored.
- Upgrading in place from v3.0.3 or v3.1.0 keeps the wallet, transaction history, voter key,
  voting journals, staking keystore and journals, settings, encryption, bonds, rewards, node
  watchdogs, Storage Saver state and the in-app updater. The core update requires no replay of
  already-verified blocks.
- Backup before updating (**Settings → Backup & recovery → Export app backup**). Exports made
  with v3.2.0 also write `run/backup.last.json`, which the guided recovery uses to confirm the
  backup is current.
- Your existing Light/Dark choice keeps working; older builds ignore the three new theme names
  and fall back to Dark (forward-only preference).
- The live tablet and the owner's desktop wallet were not touched while preparing this
  candidate; device acceptance checks are listed in the engineering report.

## What is NOT enabled / unverified in this candidate

- **Unattended bond signing while spending is locked is NOT enabled.** Automatic Staking is
  approval mode only: `background_permission` and `locked_capability` are always `false`,
  restricted mode stays disabled, and every bond needs per-bond fresh owner authentication and
  confirmation. The acceptance evidence is approval-mode (owner-confirmed), never a locked
  signer.
- **The Android live-balance scanner is NOT wired.** `ViewVault.java`, the state machine and the
  routes exist, but nothing yet exports/enrols the full view key into the Keystore-sealed vault,
  runs the isolated watch-only scanner or writes `run/watch.snapshot.json`. Until that exists the
  dashboard reports Unavailable (red) and the eye stays closed. Keystore round-trip,
  screenshot/lock-screen state, Doze catch-up and background scans on Android are
  device-unverified.
- **Dashboard-event → Android notification delivery is NOT wired.** The alert policy, channel
  class and Settings card exist; polling/posting from dashboard events to system notifications is
  not implemented. Device notification behaviour is device-unverified.
- **Physical storage reclamation on Android is unverified** (only the existing Linux hole-punch
  tests exist); the forecast contract arithmetic is verified on the host and against the
  synthetic fixture. The 6.63 GB/day fill trend is a fixture input, not a monthly forecast.
- **Real-UI acceptance evidence is recorded in the final report.** The test-only adapter core and
  the headless self-test driver cover the owner's 62 approval-mode scenarios at API/runtime level
  (0 mismatches against the comparator contract at that level). The browser-driven real-UI run
  (`tests/acceptance/run_acceptance.sh` with `acceptance.js` against the test-only `ACC_MODE=1`
  fixture server), its evidence (`tests/acceptance/out/` by default), the owner comparator
  outcome and the final candidate APK hash and Git commit are recorded in the final engineering
  report. No production signing, publication, tag or device install happened from this work.
- **Existing device acceptance still applies:** Android WebView rendering of the new cards and
  the three illustrated themes, the guided-recovery flow and updates from older builds on a real
  device remain device acceptance. The v3.2.0 candidate is a local, test-signed working-tree
  build; the public download is still the published stable v3.1.0.

## Verification summary (local candidate)

- Native: ten-patch stack on v3.0.2 applies cleanly; Docker rust:1.96 test list including
  `vote_recovery` (14) and `vote_journal_recovery` (3) — see the engineering report for the
  final counts and the storage pruning target on Linux.
- Additional scope modules (working tree, Windows host): `autobond.rs` 45 unit tests,
  `viewwatch.rs` 49 unit tests, `alerts.rs` 13 unit tests and `forecast.rs` 18 tests (4 new
  contract tests) — included in the dashboard Rust suite **299 passed, 0 failed** (12 new route
  tests plus a watch-snapshot fail-closed parser test) and a successful `cargo build --release`. Java host tests **1696 passed, 0 failed**
  including `WalletAlertsPolicyTest` (320 checks); the app Java compile check is clean with the
  new `ViewVault`, `WalletAlerts` and `WalletAlertsPolicy` classes. `tests/ui/api_smoke.sh`
  392 passed / 0 failed; the existing 666-step UI self-test stays 666/666/0 (it has no new steps
  for the additional-scope cards); Android hardening contract 1566 checks passed (route pins
  updated to 62 rows / 60 arms). The new UI cards are styled through the existing theme tokens
  so all five themes apply; no screenshots of the new cards have been captured yet.
- Acceptance harness: 62 approval-mode scenarios from the owner's package; adapter core verified
  at API/runtime level with 0 mismatches against the comparator contract; the real-UI acceptance
  run (`tests/acceptance/run_acceptance.sh` / `acceptance.js`, test-only `ACC_MODE=1` fixture
  server, evidence under `tests/acceptance/out/` by default) and the final candidate
  identification (commit, APK SHA-256) are recorded in the final v3.2.0 engineering report,
  together with the comparator outcome and evidence path.
- Dashboard Rust (Windows / Linux Docker), Java host checks, UI self-test (five themes, guided
  recovery and Storage Saver steps), Android hardening contract, API smoke test, update tooling
  tests, secret/privacy scan, isolated upgrade simulations and two clean builds: recorded in
  `v320` engineering report with exact counts.
