# User Guide

> **v3.1.0 (versionCode 34, published 2027-01-01, production-signed with the same key as v3.0.3):** the embedded Z0 core is unchanged at official Z0 v3.0.1 (commit `db20455`; no consensus change). App 3.1.0 adds the v3.1.0 remediation — wallet auto-lock tied to user actions, Keystore auth-bound saved passphrase v2 (older v1 saves still open and upgrade on the next device-lock unseal or save), export/restore gates, Storage Saver storage-key ownership, honest synchronisation states and watchdog reliability, updater version selection, one-shot miner control, bond statuses, the Android Back button and accessibility fixes — and the illustrated Eclipse wallet status eye. See [RELEASE_NOTES-v3.1.0.md](RELEASE_NOTES-v3.1.0.md).
>
> **v3.0.3 (Z0 core v3.0.1):** the app embeds official Z0 v3.0.1 (commit `db20455`; Z0 v3.0.0 `0647314` in 3.0.0–3.0.2). After installing over 2.2.0 the node stops once, the app migrates its bundled files safely and the core reopens the stored chain from the last usable checkpoint (or the whole store when no checkpoint is usable): **First replay after the core update N%** once after an update that bundles a new core (such as 3.0.2 → 3.0.3), and **Replaying saved blocks N%** after an unclean stop. Proofs already verified are not re-checked, RPC resumes when the replay finishes and restarts are paused while progress is logged. Storage profiles: Storage Saver ON = seven days (20,160 blocks + 256 MiB cache), OFF = 2.2.0 stock retention (40,320 blocks, checkpoint only, unbounded cache), and the optional **one-day** profile (2,880 blocks, upstream default; fresh installs arm it after the first caught-up sync) — see Node & Storage → Storage. App and embedded core versions are shown separately. Full details: [MIGRATION_V3.md](MIGRATION_V3.md), [RELEASE_NOTES-v3.0.3.md](RELEASE_NOTES-v3.0.3.md), [RELEASE_NOTES-v3.0.0.md](RELEASE_NOTES-v3.0.0.md).
>
> **v3.2.0 additional scope (production-signed v3.2.0 release, 2027-01-02):** app 3.2.0 (versionCode 36) keeps the guided vote-journal recovery from the private v3.1.1 hotfix and adds **Automatic Staking (owner-approval mode)**, **Live balances while locked** (read-only full view key, opt-in), **private wallet alerts** and the **Storage Saver forecast contract view**. All three new switches are off by default and need fresh authentication to enable. Read the section [v3.2.0 additional scope](#v320-additional-scope--automatic-staking-live-balances-alerts-and-forecast-verification) below: the Android live-balance scanner is wired and emulator-validated in Phase 4 (physical device not accessed — see the limitation box), the dashboard-to-Android wallet-notification delivery is wired and emulator-validated in Phase 4 (an Android `z0-alerts` poller inside the foreground service posts the alerts), and no bond is ever signed while spending is locked.

Applies to the **v3.2.0** line (app 3.2.0 = versionCode 36, published 2027-01-02, production-signed with the same production key as v3.0.3–v3.1.0; the v3.2.0 features are recorded in CHANGELOG `[3.2.0]` and [RELEASE_NOTES-v3.2.0.md](RELEASE_NOTES-v3.2.0.md); the previous v3.1.0 line was app 3.1.0 = versionCode 34, published 2027-01-01, production-signed with the same production key as v3.0.3; the v3.1.0 remediation is recorded in CHANGELOG `[3.1.0]` and [RELEASE_NOTES-v3.1.0.md](RELEASE_NOTES-v3.1.0.md)): automatic Gabara Storage Saver for fresh installs (one-day 2,880-block profile by default after the first full synchronisation; the seven-day 20,160-block profile is the opt-in in Node & Storage → Storage → Storage retention profiles), permanent ON/OFF switch with five statuses, honest measured storage figures, Gabara launcher icon and "Gabara Z0" launcher name, redesigned native startup screen, mobile Settings list and flicker-free first-install wizard. Includes the wallet-operation progress card, Gabara Storage Saver naming/status and the illustrated Eclipse wallet status eye; older features remain described in the sections below.

## v3.2.0 additional scope — Automatic Staking, live balances, alerts and forecast verification

> **Production-signed v3.2.0 release (app 3.2.0, versionCode 36; published 2027-01-02).** These cards are integrated into
> Settings, Overview, Wallet, Staking & Voting, Rewards and Notifications and use the five-theme
> tokens, so they follow the selected theme (Original Dark, Original Light, Eclipse, Nineveh or
> Kyoto). The feature set is deliberately limited in this release: Automatic Staking is
> **approval mode only**, the Android live-balance scanner and dashboard-event delivery to
> Android system notifications are wired and emulator-validated on a local synthetic devnet
> (physical device not accessed; see the limitation boxes below). See also
> [RELEASE_NOTES-v3.2.0.md](RELEASE_NOTES-v3.2.0.md#what-is-not-enabled--unverified-in-this-release).

### Automatic Staking (Settings → Staking automation; Staking & Voting → Overview)

Automatic Staking proposes **one 100 Z0 bond** when confirmed spendable funds reach **110 Z0**. It
is opt-in, **off by default for each wallet**, and it never signs while spending is locked.

- **Settings → Staking automation → Automatic Staking** (`#autoStakeCard`): the switch
  `#setAutoStake` asks for fresh authentication (a cancelled or failed confirmation leaves the
  setting unchanged); the card shows the approved term, the fee limit in Z0 (`#asFeeLimit`, **Save**
  `#asFeeSave`, default **0**, capped at 10 Z0), the approved wallet binding, the background
  permission line — *"Background signing: not available — every bond needs your approval while
  spending is locked"* — and **Revoke automatic staking** (`#asRevoke`). The state chip
  (`#asSettingsState`) shows Off, Waiting, Paused, Approval required, Pending, Confirmed or
  Failed. When a proposal is waiting, a banner (`#asApprovalNeeded`) shows **Approval required**
  with **Review bond proposal** (`#asReviewBtnSettings`).
- **Staking & Voting → Overview → Automatic Staking** (`#asCard`): the read-only auto switch
  `#asAutoSwitch`, the state chip `#asState`, the reason `#asReason`, the next action `#asNext`,
  the confirmed count `#asConfirmedCount` (for example *"Confirmed new bonds: 1"*), **Review bond
  proposal** (`#asReviewBtn`) and the automatic bond history `#asHistory` (amount, fee, state,
  confirmation height and next action for every entry). The spending-lock text
  (`#spendLockState`) and eye state (`#eyeStateText`) stay on the card.
- **Approval dialog** (`#asApprovalModal`): shows the 100 Z0 bond preview (amount, estimated fee,
  remaining spendable and any fee disclosure). **Approve with fresh authentication**
  (`#asApproveBtn`) refreshes the preview with a read-only dry run; only then does **Confirm &
  create bond** (`#asConfirmBondBtn`) appear, and it is enabled only when the refreshed preview
  still matches. If the balance, fee limit, term, wallet identity or chain tip changed in the
  meantime, the backend refuses with *"inputs changed; fresh authentication and confirmation
  required"* and you must authenticate and confirm again.
- **What triggers a proposal.** Confirmed spendable funds of 110 Z0 or more (exact integer
  atoms; 110 Z0 = 11,000,000,000 atoms) trigger exactly one 100 Z0 bond (10,000,000,000 atoms)
  owned by this wallet. Immature, bonded, pending, reserved and otherwise unavailable notes are
  excluded once. Rounded display text, incoming-only scans and cached snapshots are never used to
  authorise a bond.
- **Fees.** The fee limit defaults to zero (capped at 10 Z0). The approval dialog and the final
  confirmation show the bond fee, the preparation payment fee (including the chain fee floor),
  any merge fees, the **total fee**, the fee limit and the remaining spendable after; the native
  stake CLI enforces `--max-fee-atoms` before every proof. Any nonzero total fee requires your
  explicit confirmation (`owner_confirmed_fee`), and the bond amount is never changed to absorb a
  fee. A plan over your fee limit is refused — raise the limit with fresh authentication first.
- **Same-wallet preparation.** If no exact 100 Z0 note exists the plan may include a
  **self-payment to the same wallet only** (and consolidation merges) to build one; the dialog
  shows the input notes, the amount moved to yourself, the floor, change, fees and remaining
  after. It never pays an external address, makes an ordinary send, adds a beneficiary or changes
  limits. `run/autostake.prepared.json` records the full plan, fee cap and `run_id`; the commit
  re-plans read-only and refuses if anything changed.
- **While spending is locked nothing is signed.** The engine queues one durable proposal and the
  cards show **Approval required**. No password is saved, no unlock timer is extended and no
  background service receives the spending key.
- **After you confirm.** The 100 Z0 bond is created only while the wallet is unlocked with the
  fresh-authentication window, through the normal wallet job path (`z0-wallet stake --amount 100
  --max-bonds 1 --fee 0 --send-fee 0 --max-fee-atoms <approved total> --plan-json … --result-json
  …`); the wallet relocks when the job ends. A durable intent, the bonds baseline and a starting
  marker are saved before signing starts, and the result JSON is written through after each
  submission. On a lost response, service death or reboot the original transaction is reconciled
  first — a timeout never starts a replacement. Only one pending bond exists at a time. A queued
  proposal is never counted as a bond: **Confirmed** appears only after the chain result is seen
  in the wallet's bond list.
- **Unresolved outcomes, preparation paid and Dismiss.** If a submission's outcome is unclear the
  card shows **Outcome unknown — reconcile** (or **preparation paid — bond missing** with the
  payment ids, fees and deadline) and offers **Reconcile** (checks the chain/wallet state, never
  broadcasts). **Dismiss** is enabled only when backend evidence proves no bond can exist (fresh
  bonds list with zero new 100 Z0 indices plus a clean refusal result or an expired unconfirmed
  deadline); it needs your fresh authentication, records any fees already paid and payment ids in
  history, and a later matching bond is surfaced as `late_bond` rather than counted twice. The app
  never auto-dismisses or auto-retries.
- **Revoke.** Turning Automatic Staking off (or **Revoke automatic staking**) is immediate and
  needs no fresh authentication. It cancels a waiting proposal, stops approved-but-not-sent
  intents and keeps only already-broadcast intents for reconciliation. It never removes a bond
  that already exists.
- **After restore, recovery or a wallet change.** The authorisation is bound to the wallet's
  stable identity; a restore pending, a wallet journal recovery, a different wallet or missing
  identity makes it **fail closed** (Paused) until you enable it again with fresh
  authentication. See [RECOVERY.md §5d](RECOVERY.md#5d-v320-opt-in-authorisations-after-restore-recovery-or-an-identity-change).

> **Limitation (disclosed):** unattended bond-only signing while spending is locked is **not
> supported** by the native wallet today. Creating a bond needs the owner keys, the restricted
> attestation keys cannot spend and `z0-wallet-rpc` has no bond method or scoped capability.
> `background_permission` and `locked_capability` are always `false`, restricted mode stays
> disabled and **every bond needs per-bond owner approval**.

### Live balances while locked (Settings → Wallet security; Overview, Wallet, Rewards, Staking)

**Settings → Wallet security → Live balances while locked** (`#liveBalancesCard`) is an opt-in,
read-only monitor. It is **off by default**; enabling (`#setWatch`) asks for fresh authentication,
and the fallback scan interval (`#setWatchFallback`, default **60 s**, allowed **30–600 s**) is
saved with **Save interval** (`#setWatchFallbackSave`; changing it while watching is enabled asks
for fresh authentication, otherwise the value is kept locally and applies when live balances are
enabled). **Revoke live-balance access** (`#watchRevoke`) is immediate.

- **Read-only, official full view key only.** The design uses the official full view key
  (`z0-wallet export-view-key --full`) with an isolated watch-only wallet: no spending keys, no
  spending RPC and no public RPC fallback. A full view gives exact spendable (through nullifiers),
  immature funds, incoming deposits and mining rewards. An incoming-only view is only an upper
  bound and is reported **Unavailable**. Bonds and staking claim rewards come from separately
  verified read-only sources or are marked unavailable. Pending change and pending outgoing are
  kept separate from confirmed funds, and reward counters are subsets that are never added to the
  total again.
- **Balance snapshot cards.** Overview (`#ovSnapshot`: `#ovSpendableExact`, `#ovTotalExact`,
  `#ovBalanceState`, `#ovIndicator`, `#ovWatchStatus`), Wallet (`#wSnapshot`: `#wSpendableExact`,
  `#wImmatureExact`, `#wBondedExact`, `#wTotalExact`, `#wPendingChangeExact`, `#wPendingOutExact`,
  `#wBondCount`, deposits, mining rewards, staking rewards, scan height, node height,
  `#wBalanceState`, `#wIndicator`, `#wStatusText` and the per-field source list) and Rewards
  (`#rwSnapshot`) show the same consistent snapshot. Exact amounts are displayed as exact decimal
  Z0 (trailing zeros trimmed, up to 8 decimals) followed by "Z0"; they are never rounded for
  these fields.
- **States in text and colour.** Balance state: **Live**, **Stale**, **Unavailable** or
  **Cached**. Indicator: **Green — Live** (healthy synced node and a fresh canonical full-view
  scan), **Yellow — Catching up or cached**, **Red — Failed or disconnected**. A fresh partial
  scan never turns stale totals green. The spending lock is shown as text (`#spendLockState`,
  "Spending: Locked/Unlocked") and the eye state as `#eyeStateText` ("Eye closed — spending
  locked" / "Eye open"). The eye stays closed while spending is locked, disconnected, unknown or
  backgrounded.
- **Enrolment in the app.** Toggling **Live balances while locked** on in the Android app confirms
  your wallet passphrase (if spending is locked, the app unlocks it for this gesture only and
  locks it again right afterwards). The app generates a separate passphrase for a new watch-only
  wallet, the dashboard exports the full view key into an isolated watch-only wallet
  (`data/watch/z0-wallet.json`, read-only: no spending keys) and the app seals the watch-wallet
  passphrase with the device Keystore in `run/watch.sealed`. The passphrase and the view key are
  never shown in the page, logged or sent anywhere except the app's own loopback connection.
- **Isolated scanner.** `WatchMonitor.java` runs an isolated watch-only `z0-wallet-rpc` on
  `127.0.0.1:9941` (never the signing wallet's RPC; no prover, no auto-attestation, `--sync-every
  0`) and writes `run/watch.snapshot.json` and `run/watch.scan.json` atomically. The card shows
  **Read-only scanner: ready / not ready** honestly: "Scanner not ready — no full-view snapshot
  yet" until the first full scan from the wallet's birthday finishes (the first catch-up can take
  a while), "Scanner ready — live full-view snapshot" when Live, or catching-up/stale when the
  snapshot ages or the scan is behind the node. No hidden fallback to a public RPC or to
  stale/incoming-only data exists.
- **Live details in the card.** While monitoring is enabled the card also lists bonded Z0, bond
  count and claimed staking rewards from the separately verified bond cache
  (`run/wallet.bonds.json`), the bond-cache source/age, the unclaimed reward-account diagnostics
  and the recent incoming transactions from the live snapshot (direction, kind, exact amount,
  height, confirmations, final/spent; spent notes stay flagged; no addresses are included). When
  the bond cache is absent or stale those figures read **Unavailable** (never zero); refreshing
  bonds in Staking while unlocked updates them. The card refreshes the bond cache once right
  after a successful enrolment.
- **Revoking.** Revoke (or turning the switch off) disables monitoring immediately, stops the
  watch-only scanner, wipes the sealed material and deletes the watch-only wallet, token,
  snapshot, checkpoint and temp files. An identity mismatch (a different wallet) does the same
  automatically.
- **Sealing.** The watch-wallet passphrase is sealed by `ViewVault.java` with an AndroidKeystore
  AES-256-GCM key (`gabara_z0_watch_v1`) in `run/watch.sealed`; it is never exported, logged,
  shown in the WebView or placed in a notification, and is wiped on opt-out or identity change.

> **Verification status (Phase 4):** host tests cover the scanner state machine, parsers, ledger
> cross-checks, snapshot builder and golden fixture. The local isolated Android 16 emulator
> (actual ARM64 APK through NDK translation, synthetic devnet) exercised the Keystore seal/open
> round-trip across restarts, Live snapshots while spending is locked, block-driven, screen-off
> and forced-Doze refresh, and recovery after app restart, bridge loss and reboot (after the
> first unlock). Physical-device behaviour, first-scan latency and large-wallet history remain
> unexercised. If the scanner has not produced a snapshot yet the dashboard shows **Unavailable**
> (red) — *"read-only scanner is not running (no full-view snapshot yet)"*.

### Wallet notifications (Settings → Alerts)

**Settings → Alerts → Notifications & In-app Alerts → Wallet notifications** (`#setAlerts`) is an
opt-in switch for private Android wallet notifications. Enabling needs fresh authentication;
disabling is immediate. There are ten alert categories, each with its own switch
(`#alertCat_<kind>`, grouped under **Notify me about** → Payments, Rewards, Automatic staking,
Monitoring; every category starts on):

| Category switch | Kind | Raised when |
|---|---|---|
| Incoming payments | `deposit` | A new deposit reaches the wallet (Live watch snapshot) |
| Mining rewards | `mining_reward` | A new mining reward is received (immature) |
| Matured mining rewards | `mining_mature` | A mining reward becomes spendable |
| Staking rewards | `staking_reward` | A new staking reward is received |
| Matured staking rewards | `staking_mature` | A staking reward becomes spendable |
| Automatic staking proposals | `autostake_proposal` | A 100 Z0 bond proposal is waiting for your approval |
| Successful bond creation | `bond_confirmed` | An automatic bond was confirmed |
| Failed staking attempts | `bond_failed` | An automatic bond attempt failed |
| Monitoring interruptions | `monitor_failed` | Live-balance monitoring stopped or is failing (red immediately, yellow after 10 minutes) |
| Monitoring recovery | `monitor_recovered` | Live-balance monitoring is live again after a notified interruption |

- **How delivery works.** As long as the Android app's foreground service runs, a `z0-alerts`
  poller asks the local dashboard for new events (`GET /api/alerts/outbox`, about every 10 s, 2 s
  while busy), posts them through `WalletAlerts.java` and acknowledges what it delivered
  (`POST /api/alerts/ack`). This happens even when no dashboard UI is open, so a waiting bond
  proposal is detected and notified. Tapping a notification opens the app on **Settings →
  Alerts** (the dashboard lock still applies first if the app is locked). Ledger-derived
  categories need the read-only live-balance scanner (opt-in in Settings → Wallet security) to be
  Live; automatic-staking categories come from the durable staking engine history.
- **Category switches.** With notifications on, tap a switch to stop or resume that category.
  Turning a category off only stops its system notifications — the event still appears in the
  in-app history — and events skipped while it was off are never delivered later. Category
  changes do not need the wallet passphrase again.
- **Private by default.** Lock-screen notification text is generic — it never contains amounts,
  addresses, txids, heights or identifiers. Every notification is posted with
  `VISIBILITY_SECRET` and a generic public version ("Z0 wallet activity" + a kind-only sentence),
  and the text itself is generic whenever the device is locked at post time; the kind and amount
  appear only while the device is unlocked. The Android channel is `z0-wallet-alerts`
  (`IMPORTANCE_DEFAULT`, `VISIBILITY_SECRET`).
- **Dedupe and blocked permission.** A replayed event is not alerted or recorded twice (the
  cursor and delivered event ids survive service and app restarts); lifecycle markers (restart,
  replay of the same events) are not alerts. Only the newest event of a kind is kept in the
  notification tray, while `#alertsHistory` keeps every event. When Android blocks notifications
  (POST_NOTIFICATIONS denied, app notifications off, or the channel blocked), the card shows
  `#alertsBlocked` — *"System notifications are blocked — alerts stay in the in-app history."* —
  with **Allow notifications** (asks Android for the permission) and **Android settings**
  buttons; events stay in the in-app history `#alertsHistory`, which shows only the generic title
  and body per kind, and nothing is counted as a delivered system alert.

> **Verification status (Phase 4) — emulator-validated.** The delivery pipeline is wired:
> `WalletAlertsPolicy.java` (pure Java: outbox parsing, cursor + delivered-id dedupe,
> category toggles, ack body; 886 host checks across `WalletAlertsPolicyTest` and
> `WalletAlertsDeliveryTest`), `WalletAlerts.java` (channel, public version, PendingIntent),
> the `NodeService` `z0-alerts` poller and the UI card. On the local isolated Android 16
> emulator, notifications were delivered and acknowledged for deposit, mining_reward,
> autostake_proposal, bond_confirmed, bond_failed, monitor_failed and monitor_recovered
> (`vis=SECRET` + generic public version, no duplicates after restart, no content shown on a
> secure keyguard); the ten category toggles rendered and persisted. The 2027-01-02 remediation
> run triggered the remaining reward kinds on a local one-day synthetic devnet: `staking_reward`
> (height 2940, 11,553.47012742 Z0), `mining_mature` (heights 2881 and 2962, 8.02602997 Z0 each;
> no spurious mature alert when the staking claim cache arrived) and `staking_mature` (height
> 5820, 11,553.47012742 Z0), all with the generic public version. The physical tablet was not
> accessed.

### Storage Saver forecast verification (Node & Storage → Storage / Pruning)

The Storage and Pruning screens include the `#saverForecastV2` verification section fed by
`GET /api/storage/forecast` (the same values as `status.storage_saver.forecast.contract`):

| Row | Meaning |
|---|---|
| `#fcPhase` | retention phase (off, paused/blocked, saver enabled, insufficient data, filling, eligible, reclaiming, steady growth) |
| `#fcMeasured` | measured **physical allocated** growth in GB/day (two decimals) — or "—" when unavailable |
| `#fcEligible` | first eligible block = first retained full-proof block + prune depth |
| `#fcRemaining` | blocks to eligibility = max(0, eligibility − tip) |
| `#fcDays` | time to eligibility in days (two decimals) |
| `#fcExtra` | additional growth before eligibility in GB |
| `#fcFreeAfter` | free space after that growth in GB |
| `#fcModel` | model label ("projected") |
| `#fcProjMb` | projected model rate in MB/day (conditional) |
| `#fcProj30` | 30-day projection in GB (conditional) |
| `#fcReserveWarn` | banner when projected free space would fall below the stop reserve |
| `#fcReclaimWarn` | banner when space is not being reclaimed (allocated space still rising after failed passes) |
| extra lines | measured (physical allocation), logical growth, actual reclamation and projection kept separate |

- **Rules.** Rates are exact two-decimal decimal strings. Measured physical growth is never
  substituted by the model; `unconditional_days_left` and `assumes_reclaimed` are always `false`.
  With insufficient samples the values are absent ("—" / "Insufficient samples") rather than a
  guess. Reserve and reclamation warnings are separate.
- **Owner fixture numbers (synthetic regression input, not a claim about your device).** Fill
  trend 6.63 GB/day; first eligible block 73,161; from tip 57,793 → 15,368 blocks, 5.34 days,
  35.38 GB extra growth and 39.62 GB free after growth; projected model 219.15 MB/day and
  6.57 GB/30 days; capped model 104.00 MB/day and 3.12 GB/30 days. The earlier 209 MiB/day model
  is 219.15 MB/day; the pre-cap recalculation (≈ 196–211 MB/day) and the capped model
  (≈ 104 MB/day) are separate estimates. The 6.63 GB/day fill trend is **not** a monthly forecast
  (do not multiply it by 30).
- **Unverified on device.** Physical reclamation on Android is covered only by the existing Linux
  hole-punch tests; on-device physical measurement remains unverified. See [PRUNING.md](PRUNING.md).

## Dashboard v7 (v2.2.0-rc1)

Loopback-only (`127.0.0.1:8080`; from a PC `adb forward tcp:18080 tcp:8080`). The page loads no
external fonts, scripts or images. On desktop the left sidebar can be collapsed to an icon rail
(Settings → Appearance offers five themes — Original Dark, Original Light, Eclipse, Nineveh and Kyoto — with illustrated preview cards and the classic Dark/Light toggles; the top-bar sun/moon button switches between the base Light and Dark themes); on narrower tablet and phone layouts
the sidebar is hidden and a fixed bottom navigation bar shows all eight sections (each tab's
sub-pages stay reachable from the sub-tab row at the top of the page). The Android **Back**
button or back gesture closes an open dialog or menu, steps the setup wizard back, returns from
a sub-page to its tab and from any tab to Overview, and only leaves the app at Overview.

**Primary sections (8):**

| Section | What you do there |
|---|---|
| **Overview** | **Verified Holdings** = wallet balance (available + immature) + bonded, with the breakdown; the **wallet status eye** beside the balance shows the spending state (open only while the spending session is confirmed unlocked; closed when locked, disconnected or attestation-only) — the large illustrated Eclipse eye in the Eclipse theme, the smaller classic eye in Dark, Light, Nineveh and Kyoto; the **v3.2.0 balance snapshot** (`#ovSnapshot`, exact spendable/total, balance state and text indicator); quick actions (Receive Z0, Send Z0, Stake Z0, Manage Voting); storage warnings; node sync, staking daemon, voting/finality status; charts for rewards per epoch, physical/logical data growth and system health; recent activity |
| **Wallet** | Unlock / Lock; balance; **v3.2.0 balance snapshot** (`#wSnapshot`, exact amounts, state/indicator, field sources); Receive (QR + `z0:` request QR); Send (preview → confirm → re-authenticate → proof job); Transactions (filters, search, detail); Address book; address Copy/Expand; Backup, Show recovery phrase, Export view key, Create/Restore/Import; New subaddress |
| **Staking & Voting** | **Overview**: composition donut, epoch window, daemon card, voting readiness, why voting may not be occurring, and the **v3.2.0 Automatic Staking card** (`#asCard`, approval-mode 100 Z0 bond proposal, state, history, Review bond proposal). **My Bonds**: per-bond cards, Unbond, Stake, Manage bonds. **Voting**: voter, finality, key registration, pairing. **Network**: parameters, tallies, keys. **Advanced**: raw JSON and daemon log |
| **Rewards** | Staking rewards (by epoch, immature/mature), mining credits, reward account and Claim, history, explanation of attestation rewards vs finality voting, and the **v3.2.0 shared balance snapshot** (`#rwSnapshot`) |
| **Mining** | Off by default. Hashrate chart, pool status, config, accepted/rejected, thermal protection, Start/Stop/Restart |
| **Node & Storage** | **Node**: sync progress, height, peers, uptime. **Storage**: permanent **Gabara Storage Saver ON/OFF switch** (v2.2.0; also in Settings → Storage and Node & Storage → Pruning) with five statuses — 🟢 Active, 🔵 Waiting for initial sync, 🟡 Activation pending, ⚪ Disabled, 🔴 Error — and the irreversible-removal warning; the Storage Saver card shows Available storage, Physical blockchain size, Actual space reclaimed, Measured daily growth, Estimated remaining lifespan ("Calculating after synchronisation" during the initial sync), Storage Saver status, Statements cache, Prune passes reported, Logical growth (blocks.z0) and Optimised growth (labelled projection, not measured), with **Network finality** reported separately, expandable **How pruning affects recovery**, capacity bar, historical charts, forecast, filesystem and external storage status. **Pruning**: the switch and the same Storage Saver card with technical details and recovery notes. **Updates** |
| **System** | **Resources**: CPU, RAM, available memory, battery temperature/charge, storage usage, service uptime, network interruptions, restarts — charts + values; the CPU card and chart label the source: on Android the app measures the **z0d CPU (one core = 100 %)**, on a desktop the device CPU (all cores), and "source not reported" when neither reading exists right now; values above 100 % are shown and the chart axis scales from the plotted history values, never clipped (even when the live source is not reported). Android-unavailable metrics are labelled. **Services**: centralised controls. **Diagnostics & Logs**: searchable log viewer (file, level, text, limit). **Device**: detected hardware, per-feature compatibility verdicts, storage sizing and the manufacturer background-reliability guide |
| **Settings** | Wallet security (wallet mode, auto-lock, Device Lock & Saved Passphrase, **v3.2.0 Live balances while locked**), Access & security (token, device-lock dashboard protection, Stop all services), Staking automation (**v3.2.0 Automatic Staking**), Node, Storage, Mining, Appearance, Alerts (**v3.2.0 Wallet notifications**), Updates, Backup & recovery, Advanced (setup wizard), Performance, About |

**Wallet status eye (Eclipse eye, v3.1.0):** the Verified Holdings and Wallet cards show the
illustrated Eclipse eye in the wallet badge slot, replacing the earlier circular ring and "G"
disc. It rests closed with the eyelids shut when spending is locked, unknown or disconnected
(including while automatic attestations run with only the restricted staking key — restricted
staking continues while the eye stays closed). It opens only after the dashboard confirms
`wallet.unlocked` is true for a full spending session, closes on manual or automatic lock, and
respects reduced-motion and the Performance → Reduce animations setting. It is drawn locally on
a Canvas (no image files, no external images or network resources; the earlier SVG indicator is
kept as the fallback if Canvas is unavailable), is not clickable and has no access to
keys/balances/passphrases/tokens; a separate screen-reader label states the wallet status. It
animates only on a genuine lock/unlock change — no frames run while idle — and initial page
loads and returns from the background show the confirmed state without replaying an old
animation. The standalone preview/demo page and captured frames are local developer artefacts
only and are not shipped in the APK.

**Themes (v3.2.0 theme pack):** Settings → Appearance offers **five themes**: **Original Dark**
(the default), **Original Light**, and the three illustrated themes **Eclipse** (Turquoise iris),
**Nineveh** (Lapis and gold) and **Kyoto** (Ink and blossom). Each illustrated card shows a
locally painted preview (a CSS gradient is shown if Canvas painting is unavailable); the classic
**Dark** and **Light** toggles stay underneath. The picker is a labelled Theme fieldset of native
toggle buttons: exactly one choice is marked `aria-pressed="true"`, selecting a theme applies it
immediately, re-renders the screen being viewed and returns keyboard focus to the chosen button.
The selection is saved on this device in the dashboard's existing `z0ui` preferences cookie and
survives restarts and app updates; existing Dark/Light choices keep working unchanged, an
invalid or missing stored value falls back to Dark, and the sidebar-collapsed and alert toggles
are independent of the theme. Older app builds do not know the custom theme names and fall back
to Dark. The top-bar sun/moon button keeps alternating the base Light and Dark themes: from
Eclipse or Nineveh it switches to Light, from Kyoto it switches to Dark. The `?theme=<name>` page
parameter (for screen captures and testing) accepts any of the five names in memory only and
never rewrites the saved preference.

Custom themes change the colour tokens (surfaces, text, lines, accents, gradients) and the hero
cards: an illustrated scene drawn locally on a canvas behind the holdings text, with serif
headings in Nineveh and Kyoto. All artwork is procedural canvas drawing — no image files,
external fonts, network requests or new browser storage — and switching themes does not send any
request or change balances, lock state, staking data or previews. Dark and Light keep their
existing look. Per-theme eye sizes: **Eclipse shows the large high-resolution eye** filling the
right side of the hero card (on phones it is a centred wide eye above the text); **Dark, Light,
Nineveh and Kyoto keep the small classic eye** in the wallet badge slot (104 px in Dark/Light,
a round 55 px accent badge in Nineveh/Kyoto). The same status rules apply in every theme: the
eye opens only after the dashboard confirms `wallet.unlocked` for a full spending session and
stays closed for locked, attestation-only, unknown, disconnected and background states; reduced
motion and Performance → Reduce animations make it snap without animation. Key text, chips,
status labels, pickers and buttons meet WCAG AA contrast (>= 4.5:1) in all five themes, and the
guided-recovery banner/modals and Storage Saver panel use the theme tokens.

**Gabara Storage Saver:** the product name for this app's storage optimisation (proof pruning
plus the bounded statements cache). It is Gabara's own feature layered on the official z0 node's
pruning — not an official Z0 feature; it changes no consensus rule or proof verification and
long-term reliability is not guaranteed. Dashboard status comes from the running node's latest
startup log compared with the saved `data/z0d.json` profile: a mismatch shows **Activation
pending** (with a detail such as “Saved settings differ from the running node. Restart the node
to apply the saved profile.”) rather than claiming the profile is active, and Network finality is
shown separately so an active profile without finality is not marked "Not ready". Space released by pruning, bytes reported in
prune logs and the one-time statements-cache startup compaction are kept as distinct figures and
never added together; model estimates are labelled projections. Removing older proofs is
irreversible — read **How pruning affects recovery**; turning it off or rolling back the app does
not restore them, and independent verification requires a backup containing them or a peer that
still has them. See [PRUNING.md](PRUNING.md).

**Storage Saver labels and recovery (WP2 C3).** A measured allocated growth below 1 MB/day is
shown as **Below 1 MB/day** and a measured lifespan under one day (including 0, when free space
is at or below the 5 GiB stop reserve) as **Less than a day** — never rounded to 0 or shown as
“Collecting samples”. The hole-punch probe is tri-state: **supported**, **unsupported** (only a
definite no from the filesystem) or **unknown (checking)** while the probe has no answer (it is
retried every 30 s and never reported as unsupported). **How pruning affects recovery** also
explains that equivocation (slashing) evidence for blocks older than the retention depth cannot
be built from this node's store: run an **archive node** or obtain the proofs from a peer;
attesting, claiming, exiting and withdrawing are unaffected. Prune errors follow the latest
prune event (a later successful pass clears an earlier error). Storage Saver never requests a
restart while the node is replaying its stored blocks or while the running storage policy is
unconfirmed (the card shows **Activation pending** with a “pending-unconfirmed” detail and
never presents the saved profile as the running policy); a restart requested from the
dashboard during a replay — or while a freshly started node has not yet confirmed its store
is open — is deferred once and applied once the node is open and the replay ends. If the
bounded statements cache cannot compact at startup the node continues with the unbounded
index and the card says so (no restart loop; the one-day profile explains itself as the
one-day profile with the unbounded cache).

**What's new in v2.2.0 (dashboard, native screen, launcher):**

- **Official release:** versionName `2.2.0`, versionCode 29, production release signing key. Gabara App Updates now show the available version, release notes and download size, require confirmation, refuse downgrades and incompatible builds, and stay blocked while a wallet operation is running.
- **Automatic Storage Saver on fresh installations (v2.2.0 behaviour; since v3.0.0 the fresh-install profile is the one-day profile — `prune_depth` 2880 with the same 256 MiB cache — and the seven-day 20,160 profile below is the opt-in switch ON / retention-profiles card).** A fresh install starts with the switch
  ON and the status 🔵 **Waiting for initial sync**. Once the node is genuinely caught up — the
  app's synchronisation state **Synchronized**: running, RPC answering, height above 0, at least
  one outbound peer, tip not stalled, tip age at most 600 s, not paused or replaying — and then
  passes Storage Saver's own sustained caught-up verification (the height advancing with new
  blocks arriving), the app saves the profile
  `{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}` to
  `data/z0d.json` and performs **one controlled graceful restart** when safe. The restart is
  deferred while a wallet job is busy or a voting duty is active, and is never repeated in a
  loop (two attempts at most, then 🔴 Error). Existing installations are **not** switched on
  automatically and custom `z0d.json` storage settings are never overwritten. Choosing OFF is
  permanent — automatic mode never turns it back on.
- **Permanent ON/OFF switch.** Settings → Storage, Node & Storage → Storage and Node & Storage
  → Pruning. Flipping it asks for confirmation: **older proofs may be permanently removed**, and
  **disabling later cannot restore proofs that were already removed**. A change is applied with
  one graceful restart when safe (🟡 Activation pending until the node reports the new policy).
- **Honest storage figures.** The old hardcoded 6,500 MB/day estimate is gone. While the node is
  syncing, measured daily growth and estimated lifespan show **"Calculating after
  synchronisation"** (offline: "Waiting for node"). After the sync the app shows measured
  physical (allocated) growth with its measurement window; prune-log bytes, logical file growth
  and model projections are labelled separately and never presented as measured savings.
- **Launcher icon and name.** The app icon is the Gabara mark — white G in a turquoise ring on
  black (adaptive icon with a monochrome layer for themed icons); the name under the launcher
  icon is **Gabara Z0** (the app-info name stays Gabara Z0 Node).
- **Mobile Settings.** On phone-width screens (and portrait tablets) the Settings sections are
  a full-width vertical list with consistent icons and 46 px rows; tablet landscape and desktop
  keep the existing pill row.
- **First-install wizard.** No longer flickers or resets while the dashboard refreshes: the
  same dialog stays on screen, the step you reached is remembered across reloads, and a
  completed or skipped setup is remembered on the device.

**Signing in:** `POST /login` with the dashboard token creates a session (cookie `z0dash`,
idle 12 h / absolute 24 h). **Log out** ends a browser session (desktop browsers only: inside the Android app you stay signed in on the device — the Log out and classic-dashboard links are hidden there, an in-app `/logout` is treated as a reload, and reopening the app re-applies the device session cookie).
 Repeated wrong tokens are
throttled.

**Fresh authentication:** before a transfer, consolidation of small notes, stake/unstake/withdraw,
reward claim, address registration, backup, phrase/view-key export, voter pairing change,
showing the voter pairing code or daemon start, the panel asks you to re-enter the wallet
passphrase (or use the device-lock unseal) — the confirmation lasts 2 minutes. In v3.2.0
draft the same window also covers enabling Automatic Staking, changing its fee limit,
approving/confirming a bond proposal, enabling live balances, changing their fallback interval
and enabling wallet notifications; revoking or disabling any of them is immediate and needs no
fresh confirmation. Wrong
confirmations are throttled: 5 free tries, then 1/2/4/8 s delays, and a 300 s lockout after 10
failures (persisted across dashboard restarts in `run/wallet.authguard.json`); a correct
confirmation or a full wallet unlock clears the counter. This is in addition to the normal unlock. Dry-run previews
(send, stake, unstake, consolidate) submit nothing and write no wallet, staking-keystore or
stake-queue file, so they need no extra confirmation; a preview cannot be requested for any
command that has no dry-run mode (such a request is refused before anything runs). A wallet file
from before v3 is upgraded once to the current file format on its first open, previews included;
after that one-time upgrade previews never write the wallet.

**Starting the staking daemon (restricted signing):** Staking & Voting → **Start automatic
attestations** → read the consent dialog and confirm → re-authenticate. The official daemon
starts and keeps only the staking key K_s; the panel then locks spending (`z0-wallet-rpc`
stopped, passphrase wiped — the Wallet page shows "Staking active · spending locked"). Spending
again requires unlocking. **Automatic attestations keep running while the wallet is locked:**
the Lock-wallet button and the idle auto-lock (15 min) lock only spending and never stop the
daemon; and if the dashboard itself restarts (crash, watchdog), the new dashboard **adopts** the
still-running daemon (from v2.2.0-rc2) so it continues attesting with the wallet shown "locked
for spending". Only **Stop automatic attestations**, switching wallet mode, stopping the app
service or an APK install end the daemon (after an install, unlock and start it again).

**Units:** the dashboard shows storage in decimal GB (1 GB = 1000³ bytes, 1 MB = 1000² bytes),
converted from the device's and node's KiB/MiB values; the native screen, `manager.state` and
the node's prune log use binary MB/MiB (1024-based), so the same size can read slightly
differently in the two places. Per-process memory is in MB; epoch/time estimates derived from
block height are prefixed with `≈`.

**The old v5 page** is still available at `/classic` (it now also requires the CSRF token).

**v2.2.0-rc4 additions.** The dashboard header/title now reads **"Gabara z0 Node"**.
**Settings → About** has an **About the Developer** section (the developer's G emblem, bio and
an optional Z0 donation address with click-to-copy, a "Address copied!" confirmation and an
optional QR code — donations never unlock anything, all features work without them). **Settings
→ Performance** offers six profiles (Automatic, Low resource, Balanced, High performance,
Dedicated 24/7 server, Custom) that change only non-essential behaviour (dashboard refresh
interval, animations, optional miner thread cap) — consensus, syncing, staking and voting are
never reduced. **System → Device** shows the detected phone/tablet hardware, per-feature
compatibility verdicts, storage sizing from real chain growth, and a manufacturer-specific
background-reliability guide. Devices without an ARM64 (arm64-v8a) CPU are rejected with a
clear message instead of failing half-way. Section sub-tabs now wrap onto multiple lines so
every tab is visible on narrow screens.

## What's new in v2.2.0-rc7

- **Available balance in the Stake Z0 and Send Z0 dialogs.** Both dialogs open with an
  **Available balance** strip at the top, e.g. `Available balance · 12.96787040 Z0 · spendable
  now` (on narrow screens it wraps onto two lines). The amount is the wallet's spendable
  balance — the official wallet balance's `unlocked` amount (`payable_now` as fallback), the same
  figure shown as **Spendable Balance** in the Wallet hero and **Available Balance** on Overview —
  at full 8-decimal precision. It is not the total balance (immature rewards are not spendable
  yet) and not bonded funds. When the balance is unknown the strip shows `—`. The send amount and
  fee (or the stake amount/bonds and fee) come out of this balance.
- Everything from rc6 below is included (My address modal).

## What's new in v2.2.0-rc6

Only the **Wallet → My address** modal changed (everything else is identical to rc5; included in
rc7):

- The full-address copy button is now labelled **Copy full address** (was "Copy address").
- The **Short address** row has its own **Copy short address** button (copies the short address).
- **Show full QR code** opens a **Full QR code** view (the modal title changes to "Full QR code").
  Click the QR code itself, or **Hide QR · back to My address**, to close the QR code and return
  to the My address view. The **Close** button still closes the whole modal.
- The native screen's version line then reads `App: Gabara Z0 Node 2.2.0-rc6 (20)` (rc7:
  `App: Gabara Z0 Node 2.2.0-rc7 (21)`).

## What's new in v2.2.0-rc5

- **Launcher = dashboard inside the app.** Opening the app shows the dashboard directly
  (in-app WebView, loopback only); the native screen described below is the sidebar entry **Node screen** (below **System**; on phones **System → Services**).
  The app signs in automatically and remembers the session — you do not type the dashboard token
  on the tablet.
- **Settings → Access & security** (new): token strength (256-bit for fresh installs; existing
  installations keep their token and can regenerate to upgrade), **Show token / Hide token**,
  **Copy token**, **Regenerate token** (old token and every browser session stop working
  immediately; this device stays signed in; wallet keys/bonds/voter are untouched), **Forgot
  access token? Recover with device lock**, the **device-lock protection** switch ("Lock the
  dashboard when the device locks or the app is left", on by default), the security facts + Log out / Open classic dashboard (desktop browsers only; hidden in the Android app, which keeps you signed in on this device) (moved here from
  Advanced), and **Stop all services**. In the app, "Forgot access token?" on the sign-in page
  also recovers access with your device PIN/password/biometric (offline).
- **Device lock.** When the screen turns off, the device locks, or the user leaves the app
  (Home/Recents/another app) from the dashboard, the Node screen or the QR scanner, a native
  "Dashboard locked" screen covers the dashboard and its rendering/polling pause; **Unlock with
  device lock** asks for the system PIN/pattern/password/biometric. Returning to the dashboard
  from any app-launched system prompt (file picker, screen-lock confirmation, Settings or
  permission dialog — including the notification permission dialog, the Node screen's
  battery-optimisation Settings prompt and the QR scanner's camera permission dialog) asks
  for your device lock again; a successful screen-lock confirmation that just ran for a
  sensitive action (unlocking the dashboard, saving or unsealing the saved passphrase,
  recovering the access token, activating restored signing) counts as that authentication, so
  there is no second prompt, while a cancelled confirmation locks the dashboard. Returning from
  the backup export/import file picker does ask for the device lock again (the export's
  confirmation happened before the picker). Your own screens (the Node screen and the QR
  scanner) return without an extra lock, except the QR scanner's camera permission dialog
  (a system prompt, which re-locks the dashboard when the scanner returns). The locked state
  survives an activity relaunch (for example rotation, changing font or display size, or a
  language change) or a process restart; the pending-prompt markers are persisted too, so a
  recreated dashboard locks on return unless a screen-lock confirmation just returned OK. The
  no-second-prompt behaviour relies on Android delivering the prompt result before the activity
  resumes; a device that delivers it later shows an extra prompt, never a missing lock. Node,
  staking, voting and mining keep running; the wallet's own auto-lock still applies to the
  spending session (the dashboard device lock does not lock the spending session), and with
  spending locked the restricted staking daemon keeps attesting. Turning the "Lock the
  dashboard when the device locks or the app is left" switch off disables all of this; if the device has no secure lock screen, nothing can be required.
- **Screen capture.** One-time secrets (recovery phrase, backup + recovery key, view key, voter
  key setup, pairing code) set FLAG_SECURE while shown, as do the locked screen and the
  background (FLAG_SECURE is set in `onPause`/`onStop` so the Recents snapshot is protected on
  every supported Android version: deterministic on Android 13+ where the Recents snapshot is
  also disabled with `setRecentsScreenshotEnabled(false)`; best effort on Android 9–12 /
  API 28–32 where the snapshot is taken right after `onPause()`). The ordinary dashboard in the
  foreground remains capturable by the owner (screenshots and recordings still work).
- **First-time setup (5 steps).** On a fresh installation: Welcome & device compatibility →
  Permissions & background settings (notifications, battery exemption, screen lock, what the app
  handles automatically, your manufacturer's guide) → Wallet (create / import / skip to
  voting-only) → Dashboard security → Services (node & voter on, staking always set up later,
  miner off by default). Existing installations are not asked again; run it from Settings →
  Advanced → Run setup wizard.
- **Mining page:** the Hashrate card, shares, z0 blocks, miner uptime and the hashrate history
  chart now come from the real `z0-miner` log (previously the hashrate showed "—" because of a
  parser mismatch). Nothing is shown unless the miner reports it; guards and defaults unchanged.
- **Settings → Updates / Node → Updates:** **Gabara App Updates** (separate from official z0
  upstream releases) — installed version, the update source (defaults to the project repository
  `gabara88/gabara-z0-android`; enter another `owner/repo` or GitHub URL to override it, or
  **Clear** to disable checks — the card then shows **Update source not configured.**), **Check
  for Updates**, latest version and release notes, **download size** and update package,
  automatic checks toggle (every 12 h while the node service runs), and inside the app
  **Download & verify update → Install update**: SHA-256 checksum, package name, a strictly
  newer versionCode and the signing identity are verified; an in-app confirmation and Android's
  installer confirmation are required; equal/older versions and differently signed builds are
  refused; installation is blocked while a wallet operation is running; wallet, voter key and
  journal, chain data, settings and Storage Saver settings are preserved by the in-place update.
  The updater selects the **highest version** among all published (non-draft) releases, not
  simply the newest-created one (equal versions tie-break by later `published_at`), and
  understands `vX.Y.Z`, `X.Y.Z` and `android-vX.Y.Z` tags (at least a `major.minor` core;
  date-like tags such as `2026-12-31` are not versions). A stable installation is offered
  stable releases only: a release whose tag carries a pre-release suffix (for example
  `v4.0.0-rc1`) is treated as a pre-release even when GitHub does not mark it as one. When only
  a newer pre-release exists it is shown with a **pre-release** chip and the status
  **Pre-release only — not offered to stable installs** (no download button; an info toast
  explains). Drafts are always ignored; tags that cannot be read as versions are listed in
  `ignored_tags`, and when at least one other tag is valid the valid releases are compared and
  reported. If the installed version (`run/app-version`) cannot be read as a version, or no
  published release tag can be read as a version, the card shows **Cannot compare versions**
  (header chip, warning banner naming the tag and the installed version, and no download
  button) — it never claims the app is up to date.
- **Settings → Backup & recovery → Full App Backup:** encrypted export/restore of the wallet,
  voter key and journals, staking keystore and settings (including update source and Storage
  Saver state) for moving devices or migrating to the release-signed build. The export needs a
  passphrase of at least 12 characters (older 8+ character backups still restore), the Android
  screen lock, and — while a full-mode signing wallet is unlocked — a fresh wallet passphrase
  confirmation (a voting-only or external wallet file needs the screen lock only). Not
  included: the dashboard/RPC tokens, P2P identity, `run/voter.addr` (LAN voter address),
  `run/app-lock.json` (device-lock setting) and `run/machine-id`. Restore is offered only on a
  fresh installation (no existing wallet, used voter identity or pending restore; an in-place
  app update marks the installation as not fresh). Restored journals, the staking keystore and
  a LAN pairing (the pairing file's own address, or `run/voter.addr` in older backups) are kept
  aside under `run/previous-device/` and signing stays locked until you confirm the previous
  device is retired (Settings → Backup & recovery; device lock required) — never activate while
  the old device still runs; a quarantined LAN pairing must be re-paired. After activation run
  **Recover bonds** (Staking → My Bonds) if a wallet was restored, then Start automatic
  attestations.

## The app screen

Opening the app goes straight to the in-app dashboard (`DashboardActivity`, WebView, loopback
only). The native startup screen (`MainActivity`) is the sidebar entry **Node screen**
(immediately below **System**; on phones **System → Services → Open node screen**). Since
v2.2.0 it is a dark card screen matching the dashboard (data from
`files/z0/run/manager.state` and the dashboard's `run/storage-saver.json`, refreshed every 2 s;
the dashboard keeps running in the background):

| Card / action | Meaning |
|---|---|
| Header | G mark, "Gabara Z0", status chip (Online / Starting / Stopped); Stopped after Stop all, or when `manager.state` is older than 45 s |
| **Node status** | running / starting / stopped / Paused — low storage (the low-storage hold stopped z0d; free space to at least 8 GB or tap Start node service), RPC, peer count (outbound), watchdog restarts N (since service start — the monotonic count for this service run), stale-state note |
| **App update / migration** | while the bundled-file update is being applied the Node card reads "Updating app files…" (sync card "Updating…"; the Storage card follows with the update wording instead of claiming an initial synchronisation) and the node card says the node starts automatically when it finishes; when the update cannot run the card reads **Update blocked** with the reason and the node stays stopped until it is resolved (see `docs/MIGRATION_V3.md`). In the control panel a native migration panel with **Retry** appears instead of a browser error page (also on the start screen while the dashboard token does not exist yet, where Retry refreshes the update state and opens the dashboard once the token exists), hides by itself and reloads the dashboard when the update finishes (on unlock when the app was locked; reloads keep the current page's `#/` route) |
| **Synchronisation** | Synchronised / Synchronising… / Stalled — no progress / Waiting for peers / Paused — low storage / Sync state unknown / Replaying saved blocks N% / Starting… / Node offline, with height, peers (outbound) and tip age; a `manager.state` older than 45 s, a stop marker or the stopped state shows Stopped/offline with zero PIDs |
| **Storage** | Available storage, Physical blockchain size, Actual space reclaimed, Measured daily growth, Estimated remaining lifespan ("Calculating after synchronisation" while syncing), Storage Saver status (Active / Waiting for initial sync / Activation pending / Disabled / Error) |
| **Battery temperature** | battery %, charge state, USB/AC, temperature with colour thresholds (amber ≥ 38 °C, red ≥ 42 °C) and Android thermal status |
| **Background operation** | battery-optimisation exemption state (must be ON for reliable 24/7 operation) with **Allow running in the background** when not exempt; foreground-service check from the keeper heartbeat file (`run/keeper.heartbeat`, 10 s freshness): "Foreground service is running (watchdog heartbeat N s ago)." / "Foreground service watchdog is stopped (last heartbeat N s ago)." (or "last heartbeat unreadable" for an empty/unparseable file — never a null age) / stopped after Stop all services (open the app again or tap Start node service) / "Foreground service not detected yet." — never a `/proc` process probe |
| **Open control panel** | brings the in-app dashboard to the front |
| **Reload control panel** | brings the dashboard to the front and reloads its page (same as a browser refresh) |
| **Start node service** | starts the foreground service (also started automatically on open/boot; clears a Stop All Services) |
| **Stop all services** | confirmation dialog, then stops the service and kills node, voter, wallet/staking, dashboard and miner; writes the terminal stopped state and removes the keeper files; stays stopped after a reboot until started again. To start again, open the Gabara Z0 Node app again (bring the app back to the screen) to restart the node service (or tap Start node service); the same stop-all from the dashboard's Settings restarts the same way. A racing 15-minute watchdog alarm never cancels this choice |
| **Advanced** (collapsed) | app version, device / Android / ABIs (with an UNSUPPORTED CPU notice on non-ARM64 devices), PIDs, sync state, RPC / height / peers / tip age, RPC sample age, thermal status, restarts (since service start), miner state (want / paused reason / rate limit; shown only from a live state, "—" when stale or stopped), state (live or stale/stopped, ignored), loopback URL `http://127.0.0.1:8080/`, the note that the dashboard token is hidden here (use Settings → Access & security → Show token), `adb forward tcp:18080 tcp:8080`, and log paths |

### Synchronisation states

The dashboard (Overview **Node Sync** card, voting-only hero **Local chain height**, Node & Storage →
Node panel and its **Synchronization** chip, Storage card and wallet banner) and the native
synchronisation card all use the same one state rule. "Synchronized" is never derived from
`rpc_ok` alone: it needs a running node answering RPC at a height above 0, not replaying, not
paused for low storage, at least one outbound peer, a stall report saying the tip is not stalled
with a top-level tip age of at most **600 s**, and a height that has not been frozen for **900 s**
(15 minutes). The first matching state wins:

| State | Web label | Native label | Meaning |
|---|---|---|---|
| `paused` | Paused — low storage | Paused — low storage | low-storage stop active — the node is held stopped until free space recovers (it resumes automatically above 8 GB); this state wins over offline |
| `offline` | Stopped | Node offline | no z0d process (and no low-storage hold), or no fresh state from the service |
| `replaying` | Replaying saved blocks N% | Replaying saved blocks N% | the node reopens the stored chain (first replay after a core update, or after an unclean stop) |
| `starting` | Starting… | Starting… | z0d is starting / RPC or the store is not open yet |
| `no_peers` | Waiting for peers | Waiting for peers | zero outbound peers |
| `stalled` | Stalled — no progress | Stalled — no progress | height unchanged for 15 minutes, or the stall report's tip is stalled with a tip age of at most 600 s (e.g. a finality conflict) |
| `unknown` | Sync state unknown | Sync state unknown | the stall report (tip age / lanes) is unavailable: never shown as "0 s" or "Synchronized" |
| `catching_up` | Catching up | Synchronising… | the node is behind or catching up — including a tip older than 600 s that the stall report flags as stalled (lane timestamps late) |
| `synced` | Synchronized | Synchronised | all conditions above hold |

The Node panel shows **Last block age** (the stall report's top-level tip age, "—" when
unknown), **Freshest tip lane age**, **Tip older than expected** (the stall report's own
`stalled` flag: lanes late or a finality conflict — normal while catching up unless the height
is also frozen), **Height progress** and the stall report's reasons as display-only detail.
Replay wording: the node reopens the stored chain from the last checkpoint (or the whole store
when no checkpoint is usable); proofs already verified are not checked again.
**First replay after the core update** is shown only once after an update that bundles a new
core (tracked by `run/replay-pending.json`); a replay after an unclean stop shows **Replaying
saved blocks**. "First replay after the core update" is shown while a first-after-update replay
is running at one of the 10 s RPC samples (both the dashboard banner and the native card
headline "First replay after the core update N%"); a first replay that finishes before the
first 10 s sample is not shown, and `logs/service.log` records it ("first replay finished
before the first RPC sample — run/replay-pending.json consumed"). The synchronisation table's
first-match order is `paused`, `offline`, `replaying`, `starting`, `no_peers`, `stalled`,
`unknown`, `catching_up`, `synced`.

## Dashboard v6 (v2.1.0-rc1 — superseded by v7; kept for reference)

Loopback-only web UI (`127.0.0.1:8080`, token login). From a PC use `adb forward tcp:18080
tcp:8080` and open `http://127.0.0.1:18080/`. It refreshes every 3 s. The old v5 page is still
available at `/classic`.

Twelve tabs:

| Tab | What it does |
|---|---|
| **Overview** | node/voter height, peers, finality, storage runway, wallet state, quick controls |
| **Wallet** | wallet mode flows, unlock/lock, balance, receive + QR, send, backup/keys, addresses, history |
| **Staking** | staking info, bonds, stake/unstake/withdraw/recover, staking daemon start/stop |
| **Voting** | voter status, finality, vote keys, registration schedule, voter pairing |
| **Rewards** | staking reward notes, reward account, claim, claimed history, rewards CLI |
| **Mining** | optional pool miner status, config, start/stop/restart, counters |
| **Node** | node info, start / restart / stop controls, RPC details |
| **Storage** | chain size, reclaimed bytes, grow rate, runway, filesystem / hole-punch capability |
| **System** | CPU/RAM/battery/thermal, keeper, processes, logs summary |
| **Updates** | release check per upstream repo |
| **Logs** | recent errors, log tail, wallet logs (`wallet-rpc.log`, `wallet-daemon.log`) |
| **Settings** | wallet mode, auto-lock minutes, Keystore vault, QR scanner info, setup wizard, about |

Controls that stop or change the node: **Start node**, **Restart**, **Stop node** (stops `z0d`;
`z0-voter` exits with it and the dashboard stays up; the node stays down until Start). Every
signing/financial action opens a confirmation dialog first.

### Onboarding wizard

Opens automatically on first run (and from **Settings → Advanced → Run setup wizard**) when
`run/onboarding.json` has no `done: true`. **Existing installations are not asked again:** on
the first service start after an upgrade (not a fresh install) the app writes
`run/onboarding.json` `{"done":true,"profile":"existing","seeded":true}` when the file is absent,
so the wizard stays closed; a fresh installation still gets it. The wizard has 5 steps:
1. **Welcome & device compatibility** (CPU architecture, RAM, free storage). On a fresh
   installation the Storage Saver note states the real default: Storage Saver is enabled and
   arms the **one-day profile (2,880 blocks, about one day)** after the first full
   synchronisation; the **seven-day profile (20,160 blocks)** is the opt-in in
   Node & Storage → Storage → Storage retention profiles.
2. **Permissions & background settings** (notifications, battery optimisation exemption,
   device screen lock, what the app handles automatically, manufacturer guide).
3. **Wallet**: Create a new wallet / Import an existing wallet / Skip for now — voting-only.
   The three choices are real buttons with a radio state (keyboard/TalkBack accessible).
4. **Dashboard security**: access token (Show token / Copy token / Regenerate token update the
   wizard itself) and the "Lock the dashboard when the device locks or the app is left" switch,
   which toggles both ways.
5. **Services**: node & voter (on), dashboard (always on), wallet/staking/automatic attestations
   (set up later — the wizard never starts the staking daemon), optional pool miner (off by
   default; needs a reward address).
Finishing writes `run/onboarding.json`; it does not create a wallet by itself.

### Wallet modes and flows

Settings → **Wallet mode** (switching locks the wallet and stops the staking daemon first):

1. **Voting-only** (default) — Wallet tab explains that no wallet exists; all wallet APIs are
   refused. Node and voter run as before.
2. **Full local wallet** — Wallet tab shows:
   - no wallet file yet: **Create a new wallet** (passphrase ≥ 8 characters, 24-word recovery
     phrase shown once) or **Import an existing wallet** (24-word phrase + birthday, or backup
     JSON + recovery key) — the official `z0-wallet` does the work;
   - wallet file exists and locked: passphrase field + **Unlock wallet**; after unlock you can
     choose **Remember passphrase** (asks for the device lock once and seals the passphrase with
     an Android Keystore key bound to the device lock; unlocking with it requires confirming the
     device lock right before each unseal. A saved passphrase from an older version is shown as
     the old format and is upgraded to the device-lock-bound key the next time you unlock with
     the device lock or save it again. Changing the screen lock invalidates the saved passphrase:
     tap **Unlock with device lock** once (it reports the change and removes the unusable save)
     or **Forget saved passphrase**, then enter the passphrase again and save it — the wallet
     file is unaffected).
     **Unlock with device lock** / **Forget saved passphrase** appear when a sealed passphrase
     exists;
   - unlocked: balance breakdown, receive address (**My address** modal: **Copy full address**,
     **Copy short address**, **Show full QR code** → **Full QR code** view that closes back to
     My address when the QR code or the Hide button is clicked — rc6), **Show QR code**, **QR with amount / label**
     (`z0:` payment request), send (**Preview (dry run)** → **Confirm & send…** → proof +
     broadcast job with progress; the preview is read-only — it never writes the wallet file or
     the address book and nothing is submitted; since rc7 the Send Z0 dialog opens with an
     **Available balance** strip showing the spendable amount (e.g. 12.96787040 Z0); the amount
     and fee come out of it), **Backup & keys** (export backup + recovery key, show recovery
     phrase, export view key incoming-only/full), subaddresses, transfer history, **Lock wallet**.
   - **Scan QR code** (device test pending) appears under the recipient field in the in-app
     panel; it opens the camera scanner and fills the address (and amount from a `z0:` link).
3. **External wallet signing** — watch-only: paste a view key exported from the signing wallet
   (`z0-wallet export-view-key --out viewkey.txt`, or `--full`) and a passphrase for the local
   watch-only file. Balances/history work; send/stake/claim are refused. Signing stays on the
   signing wallet.

Auto-lock: the unlocked wallet locks after N minutes without wallet activity (Settings →
**Automatic wallet lock**, default 15, 0 = never, max 240). Locking wipes the passphrase from the
dashboard and stops `z0-wallet-rpc`; the node and voter keep running. The passphrase is never
written in plaintext. Sensitive outputs (recovery phrase, backup + recovery key, view key,
voter pairing code) are shown once in the job dialog and cleared. Their dialog has no generic
Copy or Download button: **Copy securely** uses the Android clipboard with the sensitive flag
(Android 13+ hides the preview) and clears the clipboard after 45 seconds, and when you leave
the app if the clipboard is still readable (Android 10+ blocks background clipboard reads, so
the 45-second timer finishes the job); in a desktop browser the button arms on the first click
("Click again to copy (general clipboard)") and copies to the general clipboard on the second
click within 8 seconds, keeping the output dialog open.

### Staking

- **Staking info** card: from the node's `getstakinginfo`/`getfinality` (activation epochs, bond
  count, eligible weight, attestation window, registration schedule).
- **Bonds** card: `z0-wallet bonds` output (per-bond amount, claims, missed), parsed totals.
  Bond states are classified from the CLI's leading label, each with its own chip and totals:
  Active, Pending activation, Submitted, **Unbonding** (exit wait: exiting / unlocking),
  **Exitable — ready to withdraw**, **Exited**, **Unbond request submitted** (not Active, no
  Unbond button), **Ejected** (shown as Ejected, not Slashed; Unbond/withdraw stays available)
  and Slashed. A wallet with zero bonds stores the valid empty list and shows **No bonds yet**
  (the bond lookup is not re-run on every tab load).
- **Stake**: the Stake Z0 dialog opens with an **Available balance** strip (since rc7) showing
  the spendable amount — the amount staked plus the fee comes out of it. Choose amount (Z0) or
  denomination (100 / 1k / 10k / 100k Z0), optional max bonds; **Preview (dry run)** then
  **Confirm & stake** — proving runs `sa2-prover` and can take
  minutes. Dry-run previews are read-only: they never write the wallet file, the staking keystore
  or the stake queue and never submit anything (a wallet file from before v3 is upgraded once to
  the current format on its first open, as by any command). 1-epoch activation, max 16 open
  bonds, unbond exits after 8 epochs on mainnet (no cancel, no top-up).
- **Unfinished stake (resume)**: when a stake stops before its bonds are all created, the
  unfinished queue stays in the wallet. **My Bonds** shows an **Unfinished stake** banner with the
  `pending stake queue: N bond(s) not created yet: ...` line (also shown in the Stake Z0 dialog)
  and a new stake — an amount or a single denomination — is refused until the queued bonds are
  created. In the Stake Z0 dialog a refused Preview offers **Resume pending stake (dry run
  preview)**: it previews the queued bond(s), and **Confirm & stake** then resumes the queue. A
  queued bond that had already reached the registry (the wallet stopped right after submitting
  it) is recognised when you resume and removed from the queue, so it is never created twice.
  If the wallet already holds a live bond of a queued amount (for example a stale queued entry
  left by an older app version that recovered the bond), the Resume preview says so instead of
  guessing and offers two explicit choices: **Drop stale queued entries (existing bonds kept)**
  removes the matching queued entries and creates only the rest (nothing is created when nothing
  is left), while **Create the queued bond(s) anyway** creates another bond of the queued
  amount(s). The same choice exists on the CLI as `stake --resume --reconcile-existing` /
  `stake --resume --resume-existing` and `recover-bonds --reconcile-existing`.
- **Unstake** all / bond N / amount; **Withdraw** exited bonds; **Recover bonds**.
- **Staking daemon (auto-attestations)**: the official `z0-wallet staking-daemon` holds only the
  staking key in its own process memory and attests each epoch. **v2.1.0-rc1:** it could only be
  started while the wallet was unlocked, and while it ran idle auto-lock was suspended (the whole
  wallet stayed unlocked). **v2.2.0-rc1 (restricted signing):** starting it needs an explicit
  consent + fresh passphrase confirmation; once it is ready the panel stops `z0-wallet-rpc` and
  wipes the passphrase, so spending is locked while attestations continue, and auto-lock now
  applies (spending session only). Stop daemon (Stop automatic attestations), switching wallet
  mode, stopping the app service or an APK install stop it. While the spending session is locked
  the daemon keeps attesting with the restricted staking key; a full lock that ends the daemon
  happens only on a wallet-mode change.

- **Staking daemon:** when a voter is paired, the daemon loads the paired voter's keys at start
  and refreshes them before every step, so the first attestation after a restart already uses
  the paired voter's weekly key for the claim binding (a weekly key with more counted votes
  wins over the wallet's own per-period keys).

### Voting

- **Voter & finality** card: voter process/uptime, key and journal presence, votes reported, last
  vote line, finality mode, finalized height, period keys, weekly key registration, offences.
- **Pairing**: **Pair with local voter pairing file** (this device's `z0-voter` creates the
  pairing file; the wallet consumes it), **Show voter pairing code** (from `z0-voter code`; the
  button is enabled only while the spending wallet is unlocked and not busy, and showing the code
  requires a fresh passphrase confirmation — the code contains the pairing secret), paste
  a pairing code, **Offline request / import answer**, **Unpair**. These call official
  `z0-voter`/`z0-wallet` commands; the app never edits `voter.key`/`votes` itself and the voter's
  journal conflict rules still apply.
- Registration tasks come from `getfinality`/`getvotekeys` schedules and the `registration` RPC.

### Rewards

- **Staking reward notes** from the wallet transfer history (kind `staking`), separated from
  miner and received funds.
- **Reward account**: `get_reward_account` (claimable, credits, maturity, registered). If the node
  reports `supported: false`, claiming is unavailable on this node.
- **Claim rewards** asks for confirmation, then runs the official claim CLI (proof + submit).
- **Claimed history** from the transfer history; **Rewards CLI view** runs `z0-wallet rewards`.
  No automatic claiming.

### Mining (optional, off by default)

- **Start miner / Stop miner / Restart** are real controls. Start writes `run/miner.want` (the
  owner's enabled request; one-shot) and the service starts `z0-miner --address <addr>
  --network main --engine cpu --cpu-workers N --rig <rig> --pool-site <url>` only when allowed.
  **Stop miner** is enabled whenever the miner is enabled or running — also while a guard has
  it paused — and deletes `run/miner.want`, so a stopped miner stays stopped across charger
  changes, reboots, app updates, Stop all services and reopening the app. (Stop all services,
  the service-stop broadcast and a destroyed service also clear the request.) While the
  request exists and a guard is active the Mining page shows **Mining is enabled — paused
  (<reason>)** and the miner resumes automatically when the condition clears; before the first
  telemetry sample it shows **Mining is enabled — waiting to start**.
- **Configuration** (Mining tab): reward address — validated against the documented z0 mainnet
  format (`z01…`, 2873 characters, Bech32m checksum) before saving; an invalid, truncated,
  mixed-case or test-network address is refused with a clear message and nothing is stored, and
  an all-upper address (the form in the Receive QR code) is accepted and saved in lower case
  (z0-miner requires the lower-case `z01` prefix); pool site —
  **https only** (plain `http://` is refused: the pool configuration request and the reward
  address registration would otherwise be sent in clear text); rig name; CPU workers 1–64 (the
  Performance profile can cap them; the page shows the effective count, e.g. "1 thread(s) ·
  capped to 1 by performance profile low (configured 8)"); battery temperature limit 30–45 °C
  (saving clamps it to the 45 °C hard ceiling, so the saved value is the effective one; a value
  saved by an older version above 45 °C is still shown as 45 °C effective);
  charging-only (default on).
- **Saved vs running settings:** the running miner keeps the arguments it was started with
  (recorded in `run/miner.active.json`). Changing the reward address, pool site, rig or CPU
  workers while it runs marks the saved values **pending — press Restart to apply** (the save
  toast says so too) while the running arguments stay shown; the temperature limit and
  charging-only apply immediately. The miner is never restarted silently.
- **Guards** (`MinerGuard` in `NodeService`; the condition is evaluated every 2 s, but battery
  and thermal telemetry is sampled every 30 s, so a guard can take up to about 30 s to react):
  the miner is paused when Android thermal status ≥ 3, when battery temperature ≥ the
  effective limit, or (if charging-only) when not on USB/AC power. The **Thermal Protection**
  card is rendered from the service's own guard state: it says **Not mining** with the
  effective limit when the miner is stopped, **Paused (not charging / thermal / battery /
  rate limit / no reward address)** only while an enabled miner is paused, **OK** only while
  it runs, and shows "—" for missing telemetry. The 10 s resume cooldown is counted from the
  moment the condition clears (once per pause), and then the miner resumes automatically.
  Before the first battery/thermal sample the app only waits (an adopted miner is left running,
  nothing is started). A miner that was told to stop (guard pause, Stop/Restart, restore or
  update quiesce, duplicate cleanup) is waited for while it is still alive (shown as
  "stopping") instead of being started twice, and that exit is never counted as a crash. A
  miner that exits unexpectedly (or fails to start) is restarted automatically at most **5
  times in 10 minutes**; the sixth crash pauses with a rate-limit note ("press Start to retry
  now") and **Start**/**Restart** clears the budget and starts immediately. A healthy
  10-minute run clears the crash budget. Pause/resume reasons are logged once in `service.log`.
- **Hashrate:** reported only while the miner runs and its last `z0-miner` status line is fresh
  (≤ 60 s). The Hashrate card and the Hashrate History chart use the same adaptive units
  (H/s · KH/s · MH/s), and the chart plots only samples recorded while the miner ran. After a
  stop the card shows "—" and the Shares / z0 Blocks counters are labelled **last run**.
- **CPU priority and timing — what the app really does:** mining shares the tablet's CPU with
  the node, voter and dashboard; `z0-miner` runs at normal scheduling priority and nothing
  pauses it while the node replays saved blocks. Keep CPU threads low (1–2) so staking and
  voting stay responsive.
- **Counters**: hashrate/shares/blocks from `logs/miner.log`.
- **Solo mining is not supported on Android** (needs `z0-poold`); pool mining depends on the
  pool. Enabling the miner is a manual choice; mining uses CPU and battery.
- **Stopping the miner**: stopping the service from the app (or the dashboard) sends the miner
  one SIGTERM. The bundled `z0-miner` also watches the app process that started it (started
  with `Z0_MINER_PARENT_WATCH=1`): if the app process dies abruptly (OOM kill / native crash)
  the miner stops itself within about 1–2 seconds (exit code 0; `logs/miner.log` shows
  `parent process exited; miner stopping`). **Force-stop of the app remains the hard stop**
  for the miner (force-stop kills everything the app runs); a miner started outside the app
  (manual / host run, without the variable) is not watched.

### Device integrations (in-app control panel only; device test pending)

- **Keystore vault**: after a successful manual unlock the panel offers to remember the
  passphrase. It is sealed by an Android Keystore key bound to the device lock — a
  non-exportable AES-256-GCM key that Android allows to be used only for 30 seconds after a
  device-credential confirmation (PIN/pattern/password, or biometric where enrolled) — and
  stored in `run/wallet.sealed`. Saving asks for the device lock once (PIN/pattern/password or
  biometric). **Unlock with device lock** requires the system screen-lock prompt right before
  the passphrase is unsealed (the app also arms the single-use unseal only after the Keyguard
  confirmation succeeds). Legacy saved passphrases from older versions still open: until the
  first device-lock unseal (or a new save) they are labelled as the old format without
  device-lock binding, and a screen-lock change does not invalidate them; the first successful
  device-lock unseal (or saving again) upgrades them to the device-lock-bound format. Changing
  the screen lock invalidates a device-lock-bound (v2) saved passphrase only: tap **Unlock with
  device lock** once (it reports the change and removes the unusable save) or **Forget saved
  passphrase**, then enter the passphrase again and save it — the wallet file and its
  passphrase are unaffected, so there is no lockout. A temporary Keystore error while unsealing
  keeps the saved passphrase so it can be retried or forgotten.
  **Forget** deletes the file and both Keystore keys; creating/restoring a wallet clears it too.
  Settings shows whether the device has a screen lock and whether a passphrase is saved.
- **QR scanner**: uses the camera preview + ZXing core 3.5.3. CAMERA permission is requested the
  first time you tap **Scan QR code**; denying it leaves everything else working (type the
  address instead). No image is stored or sent; scanning stops when the screen closes.

## Configuration files (app-private `files/z0/`)

Reach them with `adb shell run-as com.gabara.z0node …` on the debuggable test-signed/sideload build (the
non-debuggable release-signed APK refuses `run-as`; use Settings → Backup & recovery there).

| File | Purpose |
|---|---|
| `run/voter.addr` | optional voter endpoint `host:port` (default `127.0.0.1:39771`, loopback only). Set the tablet's LAN address only if you really need to pair a wallet over Wi-Fi; see `config/voter.addr.example`. |
| `data/z0d.json` | optional `z0d` configuration. **Not created by NodeService; since v2.2.0 the dashboard writes the Gabara Storage Saver keys here when the user turns the switch ON or automatic mode verifies a fresh installation (other keys preserved, atomic write). Since the v3.1.0 safety patch Storage Saver only edits storage keys that match its recorded fingerprint: an `archive: true`, custom-depth or hand-edited configuration is never rewritten or restarted for automatically; only an explicit, confirmed ON / retention-profile choice in the app replaces an owner-managed configuration once (a one-shot claim), and that is the only way `archive` is switched off.** Keys accepted by upstream `z0d`: `archive`, `prune_depth`, `peers`, `seeds`, `proxy`, `dandelion`, `discovery`, `outbound`, `advertise`, `upnp`. Gabara's Android patches add the Gabara Storage Saver keys `prune_without_finality` and `statements_cache_mb`; the Storage Saver profile is `{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}`. Examples: `config/z0d.prune.json.example` (`{"prune_depth": 20160}`), `config/z0d.rc9-storage.json.example` and `config/z0d.archive.json.example` (`{"archive": true}`). Unknown keys are rejected by `z0d`. See [PRUNING.md](PRUNING.md). |
| `run/install.json` | v2.2.0: written by NodeService at the first service start — `{"fresh":bool,"at":…,"version":"…"}`; `fresh` is true only when `files/z0` did not exist then. An in-place app update rewrites an existing `fresh:true` entry to `fresh:false` (upgraded installations are never fresh; automatic Storage Saver never arms itself there), and a restore writes `fresh:false`. A missing `install.json` is treated as fresh (first start before the service wrote it). |
| `run/saver.auto.json` | Storage Saver decision state: `v` (2 since v3.1.0; a v1 file without the last two fields is a legacy state), `auto`, `user` (`on`/`off`/`auto`), `verify_since`/`verify_height`/`verify_last_at`, `verified_at`, `attempts`/`attempt_last_at`, `activated_at`, `error`/`error_at`, `initialized_at`, `profile_depth`, `fingerprint` (the storage keys Storage Saver wrote in `data/z0d.json`; absent or empty for a legacy state) and `claim` (one-shot fingerprint of an owner-managed configuration that an explicit, confirmed ON/profile choice may replace once). Kept across reboots and updates; a user `off` is never overridden, and an `Owner`-managed configuration (archive, custom keys, hand edit) is never rewritten or restarted for. |
| `run/storage-saver.json` | v2.2.0 compact Storage Saver state (`state`, `label`, `sub`, `detail`, `switch_on`, `auto`, `user`, `updated`, `chain_height`) written by the dashboard for the native startup screen. |
| `run/machine-id` | random per-installation host id (64 hex, 0600, never backed up), passed to the processes as `Z0_MACHINE_ID`; the vote journal is bound to it (only its hash is written into the journal header). Deleting it changes the host id: the existing vote journal is then refused as made on another machine and voting stops until the journal is moved aside (`data/voter/votes.old` — the new journal imports its vote history) or the app data is cleared; the release-signed APK refuses `run-as`. |
| `run/restore.pending.json` | present after an app-backup restore until the owner confirms the previous device is retired (Settings → Backup & recovery). While it exists `z0d` runs without `--voter`, `z0-voter` is stopped and the staking daemon is refused. |
| `run/previous-device/restore-<stamp>/` | the preserved previous-device archive: `local/` (this device's own voter identity `voter.key`/`voter.json`, journals, lock files and wallet journals moved aside before the restore), `backup/` (restored journals, staking keystore, LAN pairing — the pairing file's own address or `run/voter.addr` in older backups — kept aside, never active, must be re-paired) and, after activation, `recovery.json` (records `vote_history_imported` and the carried `.old` files). On activation the quarantined backup vote journals are copied to `data/voter/votes.old` and `data/wallet/z0-wallet.votes.old` (never overwriting an existing live journal or `.old`) so the new journals inherit the previous vote history. Never deleted by the app. |
| `run/ctl` | control file written by the dashboard (`start`, `stop`, `restart`, `miner-start`, `miner-stop`, `miner-restart`); the service consumes it within 2 s. |
| `run/stopped` | present while the node was stopped on purpose; removed by `start`/`restart`. |
| `run/storage.sim-mb` | **acceptance-test only**: simulated free space in MB (see below). |
| `data/installed-releases.json` | pinned upstream versions the app was built against (shown in dashboard Updates and as "upstream z0"). |
| `run/app-update-source.txt` | Gabara app update source. **Absent** = built-in default repository `gabara88/gabara-z0-android`; **empty** (written by **Clear**) = app update checks disabled ("Update source not configured."); non-empty = custom `OWNER/REPO`. |
| `run/app-update-auto` | `1` or `0` — automatic app update check every 12 h while the node service runs (default on). |
| `run/app-updates.json` | last Gabara app update check report from `z0-updater --app` (release metadata, APK and checksum asset names/URLs, release notes, selected `latest`/`tag`, `update_available` true/false/null). Additive diagnostic fields: `version_error` (why a comparison could not be made, null when it could), `ignored_tags` (non-draft release tags that were not a version), `candidates` (parseable non-draft releases considered), `prerelease_only` (only pre-releases are published and the newest is newer than the installed version, so nothing is offered to a stable installation; a release counts as pre-release when GitHub marks it prerelease or its tag carries a pre-release suffix), `message` (the human-readable status: `version_error`, the pre-release-only explanation, `No published releases yet`, or null). |
| `run/wallet.mode` | `full`, `external` or absent/anything else = `voting-only` (default). Written by Settings → Wallet security → Wallet Mode. |
| `run/wallet.lock_minutes` | auto-lock idle minutes (0 = never, max 240; default 15). |
| `data/wallet/` | wallet files (official format): `z0-wallet.json`, optional `.voter` pairing file, `export/` (backup, recovery key, view key — created on export; delete after copying). **Never exists unless you create/import a wallet.** |
| `run/wallet-rpc-token` | random token for the loopback hot-wallet RPC (0600, regenerated by the dashboard). |
| `run/wallet.sealed` | optional Keystore-sealed passphrase (ciphertext only; 0600). New saves are `v2:` — sealed by an Android Keystore key bound to the device lock (usable 30 s after a device-credential confirmation) and unsealed only right after confirming the device lock in the app; legacy `v1:` saves still open and migrate. A screen-lock change invalidates and removes it (enter the passphrase and save again). |
| `run/wallet.authguard.json` | failed passphrase-confirmation throttle counters (never a passphrase; 0600). |
| `run/autostake.json` | **v3.2.0** Automatic Staking state and owner authorisation (0600): enabled/authorised flags, approved term, fee limit in atoms, the wallet-identity binding, the single durable proposal/intent and the confirmed bond history. Never exported or restored. A corrupt file is kept as `run/autostake.json.corrupt` and the engine fails closed (Off/Paused) until re-authorised. |
| `run/watch.json` | **v3.2.0** live-balances settings (0600): opted-in flag, fallback interval (default 60 s, 30–600), alerts preference, the wallet-identity binding. Never exported or restored. |
| `run/watch.snapshot.json` | **v3.2.0** read-only live snapshot written atomically by the app's `WatchMonitor.java` from the isolated watch-only scanner (ledger atoms, heights, bond provenance, unclaimed reward-account diagnostics and up to 100 sanitized history rows; never the view key, addresses or txids). Without a snapshot the dashboard reports Unavailable (red). Not exported or restored; wiped on revoke. |
| `run/watch.scan.json` | **v3.2.0** scanner checkpoint ring (wallet identity, last good height/hash and up to 32 verified checkpoints within 2048 blocks, with their ledgers; no secrets) written atomically by `WatchMonitor.java`. Not exported or restored; wiped on revoke. |
| `data/watch/z0-wallet.json` | **v3.2.0** isolated read-only watch-only wallet created at enrolment from the full view key (`z0-wallet create-watch`): no spending keys, no staking state. Opened only by the scanner's watch-only `z0-wallet-rpc` on 127.0.0.1:9941. Wiped on revoke or identity change; never exported or restored. |
| `run/watch-rpc-token` | **v3.2.0** random bearer token for the scanner's watch-only `z0-wallet-rpc` (0600; never logged or shown in the page). Wiped on revoke. |
| `run/secrets/watchrpc-*.txt` | **v3.2.0** short-lived 0600 passphrase file handed to the watch-only `z0-wallet-rpc` at start (`--passphrase-file`); deleted as soon as the port accepts and on every failure path. |
| `run/watch.sealed` | **v3.2.0** Android `ViewVault` sealed watch-wallet passphrase envelope (`w1:<nonce>:<ciphertext>`, 0600; AES-256-GCM with the AndroidKeystore key `gabara_z0_watch_v1`; `{"v":1,"kind":"watch-wallet-passphrase","pass","identity","fingerprint"}` — decrypts only the read-only watch-only wallet). Never exported, logged or notified; wiped on opt-out or identity change. Its contents cannot be exercised on a host JDK (device verification item). |
| `run/wallet.birthday` | **v3.2.0** scan start height recorded when the wallet was created/restored; the watch-only wallet starts from the same height. Not a secret; not exported. |
| `run/wallet.bonds.json` | **v3.2.0** cached last successful `bonds` output, the separately verified source of the bonded / bond-count / staking-reward figures shown with the live snapshot. Not exported. |
| `run/wallet.staking.json` | **v3.2.0** public staking-claim metadata cache written by the signing wallet's bond refresh (`bonds --staking-json`: claim heights and amounts only — no keys, addresses or commitments), used to compute the immature staking-reward bucket. A present but unreadable, oversized or mismatched cache keeps the previous snapshot rather than guessing zeros. Not exported; do not copy between devices. |
| `run/alerts.json` | **v3.2.0** wallet alert settings, system-notification permission state and the deduplicated in-app alert history (generic kind/title/body/at; no amounts, addresses or txids; 0600). Never exported or restored. |
| `run/wallet.identity` | **v3.2.0** stable public wallet identity used to bind Automatic Staking and live-balances authorisations: a domain-separated SHA-256 prefix of the wallet file's public v2 header salt, written on the first successful unlock. Not a secret and not backed up; a different wallet, a missing/corrupt identity or a pending restore fails the authorisations closed. |
| `run/miner.json` / `run/miner.want` | optional miner config (address, pool_site, rig, cpu_workers, temp_limit_c, charging_only) and enable flag. `miner.want` absent = miner off. |
| `run/onboarding.json` | `{"done":true,"profile":"…","at":…}` after the setup wizard; `{"done":true,"profile":"existing","seeded":true}` is seeded once for an existing installation that has none (so the first-run wizard is not shown after an upgrade). |
| `run/voter-pairing-<time>.txt`, `run/voter-request-<time>.txt`, `run/voter-answer-<time>.txt`, `data/voter/new-voter-setup.txt` | temporary pairing files created by the pairing buttons (the `run/` ones are cleaned up by the dashboard). |

### Storage simulation (test hook)

The storage thresholds are 30 / 20 / 10 / 5 GiB free and the stop/resume thresholds are 5 GiB /
8 GiB. To test them without filling the tablet (see `config/storage.sim-mb.example`):

```bash
adb shell run-as com.gabara.z0node sh -c 'echo 25000 > files/z0/run/storage.sim-mb'  # 30 GiB warning
adb shell run-as com.gabara.z0node sh -c 'echo 4000 > files/z0/run/storage.sim-mb'   # below 5 GiB: graceful stop
adb shell run-as com.gabara.z0node sh -c 'echo 9000 > files/z0/run/storage.sim-mb'   # ≥ 8 GiB: resumes
adb shell run-as com.gabara.z0node rm -f files/z0/run/storage.sim-mb                 # back to real space
```

While the file exists the app uses its value instead of `StatFs` everywhere (manager.state,
forecast, tiers) and logs `storage simulation active`/`cleared` in `service.log`. **Never leave
it on a node you rely on.**

## Logs

| File | Content |
|---|---|
| `logs/z0d.log` | node + voter output: peers, blocks, voter start/pairing note, graceful stop (`SIGTERM, stopping` / `stopped`), prune messages |
| `logs/service.log` | app watchdog: service created, started processes, `ctl: …`, miner start/pause/resume, network available/lost, thermal status changes, storage warnings/recoveries, low-storage stop/hold cleared, simulation notices |
| `logs/dashboard.log` | dashboard start line, orphaned wallet-process cleanup notice |
| `logs/updater.log` | release check output |
| `logs/soak.jsonl` | one full status JSON per minute (rotates at 5 MB to `.1`) — the stability-test record |
| `logs/history.jsonl` | minute telemetry samples for the charts (rotates at 2 MB to `.1`) |
| `logs/wallet-rpc.log` | official `z0-wallet-rpc` output (wallet path, errors; never the passphrase) |
| `logs/wallet-daemon.log` | official staking-daemon output |
| `logs/miner.log` | official `z0-miner` output (shares, blocks) |

```bash
adb shell run-as com.gabara.z0node tail -n 40 files/z0/logs/service.log
adb exec-out run-as com.gabara.z0node cat files/z0/logs/soak.jsonl > soak.jsonl
```

## Reading the stability record

Each line of `soak.jsonl` is the full `/api/status` JSON. Useful fields for a soak summary
(`jq` makes this easy):

- node: `.node.running .node.rpc_ok .node.height .node.peers.count .node.uptime_secs .node.pid
  .node.sync_state .node.caught_up .node.progress_stalled .node.tip_age_secs
  .node.height_unchanged_secs .node.stall_reasons .node.tip_lanes_late`
- sync / replay: `.storage.sync_phase .wallet.sync.node_sync_state .wallet.sync.node_catching_up
  .core_replay_active .core_replay_kind .core_replay_percent` (`core_replay_kind` is
  `first_after_update` only for the first replay after a core update)
- voter: `.voter.running .voter.pid .voter.uptime_secs .voter.votes_reported`
- system: `.system.cpu_percent .system.mem_available_kb .system.battery_level
  .system.battery_temp_c .system.thermal_status .system.storage_avail_kb .system.uptime_secs`
- storage: `.storage.chain_logical_bytes .storage.chain_allocated_bytes
  .storage.reclaimed_bytes .storage.growth_mb_per_day .storage.days_left .storage.fs_type
  .storage.punch_supported .storage.eligible_height .storage.finalized_height
  .storage.whole_blocks .storage.digest_blocks`
- wallet (v2.1+): `.wallet.mode .wallet.unlocked .wallet.wallet_exists .wallet.rpc_running
  .wallet.daemon_running .wallet.last_error`
- errors: `.error_lines`, `.node.stalled`, `.keeper_alive`

Unexpected restarts show as a change of `.node.pid` / `.voter.pid` between consecutive lines;
network interruptions show as peer count 0 and `service.log` `network lost`/`available` entries;
node restart loops show up in `service.log`.

## The desktop scripts

- `bash scripts/storage_measure.sh <label>` — brief read-only ADB session that records apparent
  size, allocated blocks, `df`, `manager.state`, `z0d` I/O counters and soak.jsonl counters into
  `logs/storage-series.csv` (kills the ADB server afterwards unless `--keep-adb`).
- `bash scripts/update_android.sh` — check releases (an unreachable feed is reported as
  `check failed for <repo>` with a non-zero exit, never "up to date"); `--deploy [apk]
  [--graceful] [--force]` — verified install for a **debuggable test-signed build** (refused for
  a non-debuggable release APK/installed app; refuses while a wallet job or wallet/prover
  process is active — the optional long-running staking daemon `z0-wallet … staking-daemon` is
  not a wallet job and does not block — failing closed on an unreadable busy state unless
  `--force`; an older dashboard without `/api/wallet/busy` is read through `/api/status`;
  `--graceful` starts a running node again after the install, also when the install-time wallet
  guard refuses; waits through a replay while its percentage advances; verifies a node that was
  stopped on purpose / low-storage / user-stopped without RPC and never starts it); `--build` —
  rebuild everything from `native/` and deploy the debuggable APK this build produced
  (`dist/apk/z0node.apk`; `--apk` overrides) — `--build` with `Z0_RELEASE=1` is refused before
  building because the release APK cannot go through this flow (build it with
  `scripts/build_android.sh` + `Z0_RELEASE=1 bash scripts/build_apk.sh`; official releases are
  installed in-app or with `adb install -r`).
- **In-app update behaviour (v3.1.0):** a failed download re-enables **Download & verify
  update** immediately (retry without reload); create/create-watch/restore wallet jobs block
  **Install update** like every wallet job; a running staking daemon does not block the install,
  but the card and the confirmation dialog state that installing stops automatic attestations
  and they must be started again after unlocking; a cancelled or failed Android install is
  shown as a **Update not installed** banner on the Updates card; a verified download survives
  a page reload (re-validated from disk and re-offered when it still matches the release) and
  the ~48 MB file is removed after a successful install commit, a cancel/failure, a changed
  update source or when the installed version already reached it.
- `bash scripts/move_data_to_sdcard.sh` — **experimental draft, never run, not supported**:
  moving the chain database to a microSD card is not implemented in this build (chain data stays
  in app-private internal storage, and exFAT cards have no hole punching). Read the script and
  [PRUNING.md](PRUNING.md) before considering it.
