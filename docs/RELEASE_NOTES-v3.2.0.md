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
- **Fees (Phase 3 final completion).** The default fee limit is zero until the owner chooses one
  (capped at 10 Z0, `POST /api/autostake/fee`). The native patch 11 stake CLI (`patches/upstream-wallet-stake-json.patch`,
  eleventh/last patch) writes a strict plan JSON and result JSON and enforces `--max-fee-atoms`
  before every proof; the dashboard records bond fee, preparation payment fee (chain floor
  included), merge fees, total fee, prep inputs/change, remaining after and the fee limit in the
  approval sidecar (`run/autostake.prepared.json`), requires `owner_confirmed_fee:true` for any
  nonzero total fee, and re-plans read-only before committing so any changed input/fee/floor/tip
  demands a fresh approval. The denomination is never changed to absorb a fee; fees never exceed
  the approved total cap.
- **Same-wallet preparation (production, Phase 3).** When no exact 100 Z0 note exists, the
  approved plan may include a **self-payment to the same wallet only** (never an external
  destination, ordinary send, new beneficiary or limit change) plus any merges; the modal and
  confirmation dialog show the inputs, amount moved to self, chain floor, prep payment fee,
  merge fees, change, total fee and remaining after. The dashboard rejects client-supplied
  `fee`/`send_fee`/`max_fee_atoms`/plan/result paths and uses server-fixed files under `run/`;
  `POST /api/wallet/cmd` refuses those fields. `allow_preparation` is informational only.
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
  with the official `z0-wallet stake --amount 100 --max-bonds 1 --fee 0 --send-fee 0
  --max-fee-atoms <approved total> --plan-json run/autostake.commit.plan.json --result-json
  run/autostake.result.json`; the wallet relocks after the job. A durable Submitting intent, the
  bonds-cache baseline and a starting job marker are written under `ACC_LOCK` **before** the
  signer starts, so status polls cannot move a fresh submission to Unknown while the job starts.
  No consensus change, no locked signer, and the restricted attestation path is untouched.
- **Result reconciliation, prep-paid and unknown recovery (Phase 3).** The watcher classifies the
  result JSON (never stdout tokens): a submitted bond → **Pending** until the cached bonds list
  shows the matching new 100 Z0 index (conflicts/multiple new indices stay unresolved);
  preparation paid but bond missing → **PrepPaid (`prep_paid_bond_missing`)** with payment ids,
  fees, amounts and deadline; a clean pre-broadcast refusal → **Failed**; missing/malformed/
  digest-mismatch/timeout → **Unknown**. Unresolved proposals are shown with **Reconcile** and,
  only when server evidence proves no bond can exist (fresh bonds cache, zero new 100 Z0 indices,
  clean refusal result or passed unconfirmed deadline), a fresh-auth-confirmed **Dismiss** that
  records paid fees/payment ids in history and archives a late bond as `late_bond`. A timeout or
  unknown never auto-retries or replaces a transaction.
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
- **Keystore-backed sealing and enrolment (Phase 1 wiring).** `ViewVault.java` wraps the
  watch-wallet passphrase envelope (`{"v":1,"kind":"watch-wallet-passphrase","pass":"<64 hex>",
  "identity":"<z0w1:…>","fingerprint":"…"}`) with an AndroidKeyStore AES-256-GCM key (alias
  `gabara_z0_watch_v1`) and stores only the nonce and ciphertext in `run/watch.sealed`
  (owner-only, atomic write). The sealed file is never exported (the `BackupZip` allowlist does
  not include it or any other watch file), logged, shown in the WebView or placed in a
  notification; `wipe()` removes it and the Keystore alias on opt-out or identity change; `open()`
  returns nothing for a missing, corrupt, tampered or invalidated key/file. Enrolment runs from
  the app: `Z0Native.watchEnrol(fallbackSeconds)` generates the watch-only wallet's passphrase in
  Java (32 `SecureRandom` bytes, zeroized buffers, never sent to the page), POSTs
  `POST /api/watch/enroll` (fresh-auth window + unlocked full-mode wallet), seals the envelope and
  POSTs `POST /api/watch/enable`; the dashboard exports the full view key with `z0-wallet
  export-view-key --full` into a 0600 `run/secrets` temp, creates the isolated watch-only wallet
  `data/watch/z0-wallet.json` (`create-watch --birthday`, birthday from `run/wallet.birthday`
  else the hot wallet's lowest incoming transfer − 1 else the node height, clamped to 1..node
  height), deletes the temp secrets on every path and never logs or returns the view key.
  `Z0Native.watchRevoke()` (or the switch off) disables watching, wipes the seal and deletes the
  watch material.
- **Isolated read-only scanner (`WatchMonitor.java` + pure `WatchScanner.java`).** `NodeService`
  owns `WatchMonitor`, which runs the pure state machine (`WatchPolicy`, `WatchRpcJson`,
  `WatchBonds`, `WatchLedgerBuilder`, `WatchSnapshotBuilder`, `WatchRpcClient`, `WatchScanner` —
  all host-tested) and an isolated watch-only `z0-wallet-rpc` on `127.0.0.1:9941`
  (`--wallet data/watch/z0-wallet.json --listen 127.0.0.1:9941 --token-file run/watch-rpc-token
  --node http://127.0.0.1:9930 --node-token-file data/rpc-token --passphrase-file <0600 temp>
  --sync-every 0`; no prover/auto flags; hot-wallet passphrase and prover env vars scrubbed; logs
  to `logs/watch-rpc.log`; the passphrase file is deleted as soon as the port accepts). Each
  cycle brackets z0d `getinfo` (128-hex `tip`) around `refresh` + `get_height`/`get_balance`/
  `get_transfers {in:true,out:false}`/`get_reward_account`, proves the scan tip with
  `getheaders {from:h,count:1}`, cross-checks the exact-atom ledger (watch-only, by_role sum,
  unspent notes = balance, buckets <= balance, values < 2^53), verifies against the persisted
  checkpoint ring (reorg rollback newest→oldest, deep reorg = logged full-rescan requirement and
  no snapshot), writes `run/watch.scan.json` (≤32 checkpoints within 2048 blocks) and
  `run/watch.snapshot.json` atomically, and writes a disconnected snapshot that keeps the last
  canonical fields and `snapshot_at` (so the status ages to Stale/Red) on node/rpc failure.
  Scheduling: new node tip or node down/recovery within one 10 s sample, quiet-chain renewal at
  `min(fallback, 150)` s, failure backoff 2/4/8/15/30/60 s, coalesced follow-ups. Opt-out and
  identity mismatch stop the child, wipe `run/watch.sealed` + `data/watch/*` +
  `run/watch-rpc-token` + `run/watch.scan.json` + `run/watch.snapshot.json` + watch temp files
  (mismatch also POSTs `/api/watch/disable`). The watch-only rpc's command line is excluded from
  the hot-wallet process checks so it never blocks a backup restore; `stopForMigration`,
  `killAll`/Stop all services, `onDestroy` and restore quiesce stop the monitor first and
  `resumeAfterRestore` wakes it.
- **Honest provenance in the status and UI.** `GET /api/watch/status` (and `status.watch`) gains
  additive `bonds_known`, `bonds_source` (`verified_cache`/`unknown`/`unavailable`),
  `bond_cache_at`, `bond_cache_height`, `transfers` (≤100 sanitized history rows: direction/kind
  tokens, exact atoms, height, confirmations, final/spent; never addresses/txids) and `rewards`
  (unclaimed reward-account diagnostics, never part of the balance). When the signing wallet's
  bond cache (`run/wallet.bonds.json`) is absent or unparseable the snapshot reports
  `bonds_known:false` and the bonded / bond-count / staking-reward figures and the total (which
  includes bonded) are withheld as **Unavailable**, never shown as zero. The Settings → Wallet
  card shows **Read-only scanner: ready / not ready**, bond provenance, reward-account
  diagnostics and the recent transaction history; enabling from a locked spending session unlocks
  only for the gesture and locks again afterwards, and retries once after `reauth_required`.
- **Delivered in this candidate (Phase 1):** the read-only state machine, exact-atom ledger
  accounting, canonical/reorg rollback, catch-up planning, field provenance and JSON contract
  (`dashboard/src/viewwatch.rs`), the `/api/watch/*` routes including `POST /api/watch/enroll` and
  the `status.watch` object, the Android scanner (`WatchMonitor.java` + pure `WatchScanner.java`
  and helpers, `WatchPolicyTest`-style host suites `WatchHelpersTest` 517 checks and
  `WatchScannerTest` 301 checks, golden snapshot fixture accepted by the Rust parser and evaluated
  Live/Green), the bridge methods `watchEnrol`/`watchRevoke`, the `NodeService` hooks, the UI
  card/scanner status/history/bond provenance and the Keystore sealing class.

> **Verification status — emulator-validated (Phase 4).** The scanner state machine, strict RPC
> parsers, ledger cross-checks, snapshot builder, bridge/bridge-security contracts and the UI
> wiring are host-tested. On a local isolated x86_64 Android 16 emulator (actual ARM64 APK
> through NDK translation, synthetic devnet) the Keystore seal/open round-trip, Live snapshots
> with spending locked, block-driven/screen-off/forced-Doze refresh, restart, bridge-loss and
> reboot (after first unlock) recovery were exercised. The physical tablet was not accessed;
> first-scan latency, large-wallet history above the 16 MiB parser bound (fails closed, keeps
> the previous snapshot) and pruned-node behaviour remain unexercised on a physical device.
> Until the scanner writes its first snapshot the dashboard reports **Unavailable** (red) —
> *"read-only scanner is not running (no full-view snapshot yet)"* — and never falls back to a
> public RPC or a cached/incoming-only scan to show fresh numbers. The scan also needs the
> separately verified bond cache for bonded/pending figures: with no cache it reports
> `bonds_known:false` and those figures stay unavailable until the signing wallet refreshes bonds
> (done automatically once right after enrolment while unlocked, and from Staking).

### 8. Private wallet alerts (additional scope; opt-in; delivery wired in Phase 2)

- **Policy:** `dashboard/src/alerts.rs` (host-tested) and Android `WalletAlertsPolicy.java`
  (pure Java; 453 + 433 host checks in `WalletAlertsPolicyTest` and `WalletAlertsDeliveryTest`)
  define the private-by-default policy for ten alert kinds — **deposit**, **mining_reward**,
  **mining_mature**, **staking_reward**, **staking_mature**, **autostake_proposal**,
  **bond_confirmed**, **bond_failed**, **monitor_failed** and **monitor_recovered**: a generic
  lock-screen text with no amounts, addresses, txids, heights or identifiers, dedupe of
  replayed event IDs, lifecycle markers (`restart`, `replay_same_events`) that are not alerts,
  and graceful in-app history when notification permission is denied. The same file carries the
  Phase 2 delivery policy: strict outbox parsing (`parseOutbox`), cursor + delivered-id dedupe
  (`DeliveredSet`, ≤256 ids), per-category toggles, `deliver` (unknown/disabled/duplicate/
  permission-denied/poster-failure handling and the `more` cursor rule) and `ackBody`
  (integers and enum strings only).
- **Engine and routes:** `run/alerts.json` version 2 (0600, atomic, not backed up; corrupt file
  moved aside once to `run/alerts.json.corrupt`, silent baseline) holds the bounded outbox
  (256), redacted history (200), seen ids (512), per-category toggles, ack cursor/counters,
  monitor state and autostake watermarks. `GET /api/alerts/outbox?after=N&limit=M` runs the
  alert tick (which also evaluates automatic staking so a warranted 100 Z0 proposal is queued
  and becomes an alert with no UI open) and returns `events:[{seq,id,kind,at,amount_z0}]`;
  `POST /api/alerts/ack` applies the idempotent cursor + delivered-seq accounting and the
  permission/blocked report; `POST /api/alerts/settings` accepts `categories` (the ten canonical
  kinds) next to `notifications` (which still needs fresh authentication to enable).
- **Android delivery (`z0-alerts` poller):** `NodeService` starts a `z0-alerts` thread inside
  the foreground service. It polls the loopback outbox with the `run/dashboard-token` cookie
  (bounded timeouts, 256 KiB reply cap, exponential backoff 10/20/40/60 s on failure, static log
  lines only), posts through `WalletAlerts.post` (channel `z0-wallet-alerts`,
  `IMPORTANCE_DEFAULT`, `VISIBILITY_SECRET`, generic `setPublicVersion`, generic text while
  locked at post time, unlocked detail only while unlocked, PendingIntent to `DashboardActivity`
  with `EXTRA_OPEN_ALERTS`), commits the cursor + delivered ids + queued acks to
  SharedPreferences `z0_alerts` before acknowledging, and `POST /api/alerts/ack`s with the
  per-process `X-Z0-CSRF` token (cached in memory, refreshed once on 403) when a delivery, a
  cursor move, a permission/blocked change or the 60 s heartbeat requires it. Woken by service
  start, app resume (`NodeService.alertsWake`), network return, restore resume, migration
  completion and the dashboard spawn; paused during migration/restore quiesce; stopped cleanly
  on Stop all services / destroy without losing the cursor. A tap opens Settings → Alerts only
  after the app lock is dismissed.
- **Where:** **Settings → Alerts → Wallet notifications** (`#setAlerts` master switch, ten
  per-category `aswitch` switches `#alertCat_<kind>` grouped Payments / Rewards / Automatic
  staking / Monitoring, `#alertsBlocked` with **Allow notifications** and **Android settings**
  buttons, the lock-screen privacy note, and the deduplicated `#alertsHistory`). Enabling
  requires fresh authentication; disabling and category toggles are immediate; settings and the
  redacted history are stored in `run/alerts.json` (0600). `GET /api/alerts/status` returns only
  generic public titles/bodies per kind.

> **Verification status — emulator-validated (Phase 4).** The delivery pipeline is host-tested
> (`WalletAlertsPolicyTest` 453 checks, `WalletAlertsDeliveryTest` 433 checks). On the local
> isolated Android 16 emulator with the actual APK, system notifications on channel
> `z0-wallet-alerts` were delivered and acknowledged for deposit, mining_reward,
> autostake_proposal, bond_confirmed, bond_failed, monitor_failed and monitor_recovered, with
> `vis=SECRET` + generic public version, no duplicates after restart and no notification
> content on a secure keyguard; the ten category switches rendered and persisted. The physical
> tablet was not accessed; `staking_reward`, `mining_mature` and `staking_mature` were not
> triggered on the devnet (host policy and synthetic acceptance tests cover their delivery
> text/policy).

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
- **The Android live-balance scanner is wired and emulator-validated (Phase 4; physical device not accessed).** Phase 1 adds bridge enrolment/revocation (`Z0Native.watchEnrol`/`watchRevoke`), `WatchMonitor.java` with the isolated watch-only `z0-wallet-rpc`, the pure `WatchScanner.java` state machine, the atomic snapshot/checkpoint writer, opt-out/identity wipes, restore/migration hooks and the UI scanner status / history / bond provenance. Host tests cover the logic and contracts; the local isolated Android 16 emulator (actual ARM64 APK, synthetic devnet) exercised the Keystore seal/open round-trip, Live snapshots with spending locked, block-driven, screen-off and forced-Doze refresh, and recovery after restart, bridge loss and reboot (after the first unlock). First-scan latency, large-wallet history and pruned-node behaviour on a real device remain unexercised. Until the first snapshot exists the dashboard reports Unavailable (red) and the eye stays closed. With no verified bond cache (or a stale one, >30 min/256 blocks) the bonded figures are withheld (Unavailable) rather than shown as zero.
- **Wallet-alert delivery is wired and emulator-validated (Phase 4; physical device not accessed).** The alert engine/outbox/ack routes, the Android `z0-alerts` poller, `WalletAlertsPolicy` delivery policy, `WalletAlerts.post` (channel, `VISIBILITY_SECRET`, generic public version, PendingIntent to Settings → Alerts), the ten category switches, the blocked banner actions and the notification-tap route are implemented and host-tested. On the local isolated Android 16 emulator with the actual APK, notifications were delivered and acknowledged for deposit, mining_reward, autostake_proposal, bond_confirmed, bond_failed, monitor_failed and monitor_recovered; the tray showed `vis=SECRET` with a generic public version, a secure keyguard showed no notification content, restart produced no duplicates, and category toggles persisted. `staking_reward`, `mining_mature` and `staking_mature` were not triggered on the devnet (synthetic/host coverage only).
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

- Native: eleven-patch stack on v3.0.2 applies cleanly; Docker rust:1.96 test list including
  `vote_recovery` (14) and `vote_journal_recovery` (3) — see the engineering report for the
  final counts and the storage pruning target on Linux.
- Additional scope modules (working tree, Windows host): `autobond.rs` 51 unit tests,
  `viewwatch.rs` 50 unit tests, `alerts.rs` 38 unit tests, `autostake_plan.rs` 7 unit tests and
  `forecast.rs` 18 tests (4 new
  contract tests) — included in the dashboard Rust suite **359 passed, 0 failed** on Windows at the completion phase (Phase 1 was 331: 299 at the Rust stage: 12 new route
  tests plus a watch-snapshot fail-closed parser test; Phase 1 added the golden-fixture test (331); Phase 3 adds 22 staking tests (359
  total on Windows)) and a successful `cargo build --release`. Java host tests **3080 passed, 0 failed**
  including `WalletAlertsPolicyTest` (453 checks, ten alert kinds),
  `WalletAlertsDeliveryTest` (433 checks: outbox parsing, delivered-id set, category toggles,
  duplicate prevention across restarts, locked/unlocked content + public version, permission
  denied, poster failure, cursor/more rules, the bounded-retention trimmed_below jump, the server
  sequence-regression rewind and the ack body), `WatchHelpersTest` (517 checks: identity
  vectors, settings/decisions, strict RPC parsers incl. the >1 MiB history bound, bond cache +
  claims, ledger cross-checks, the golden snapshot fixture, loopback HTTP client) and
  `WatchScannerTest` (301 checks: the pure refresh/canonical/reorg/catch-up/backoff state
  machine); the app Java compile check is clean with the new `ViewVault`, `WalletAlerts`,
  `WalletAlertsPolicy`, `WatchMonitor`, `WatchScanner`, `WatchPolicy`, `WatchRpcJson`,
  `WatchBonds`, `WatchLedgerBuilder`, `WatchSnapshotBuilder` and `WatchRpcClient` classes
  (plus the Phase 2 `NodeService` `z0-alerts` poller and `DashboardActivity` notification route).
  `tests/ui/api_smoke.sh` 392 passed / 0 failed; the existing 666-step UI self-test stays
  666/666/0 (it has no new steps for the additional-scope cards; re-run against the rebuilt
  fixture server with the Phase 2 card); the Android hardening contract (2015 checks with the
  Phase 2 pins; route rows/arms and the bridge pin stay as pinned by the Rust stage) gains 210
  Phase 2 pins for the delivery/category wiring (all passing). The
  new UI cards are styled through the existing theme tokens so all five themes apply; Phase 4
  captured all five themes (Eclipse, Nineveh, Kyoto, Light, Dark) showing the live balance
  snapshot and Automatic Staking card on the local isolated Android 16 emulator
  (`v321/evidence/phase4-final/themes/`).
- Acceptance harness (final candidate): 62 approval-mode scenarios from the owner's package ran
  through the production UI (`tests/acceptance/run_acceptance.sh` / `acceptance.js`, test-only
  `ACC_MODE=1` fixture server) against the final candidate APK
  `867623ae4452b03cc64f9df075444c956a959cc1c0106163d3413ef069795ca5` at commit
  `e105a6024225378f7c4b16668731a1a9c0e7f33a`: **ACCEPTANCE ok=True total=62 passed=62 failed=0**,
  and the owner's comparator `check.py --mode approval check` exited 0 ("62 supplied scenarios
  agree with the contract"). Evidence: `v321/evidence/phase4-final/acceptance/`.
- Phase 4 emulator verification (local isolated x86_64 Android 16 API 36 emulator, actual ARM64
  APK through NDK translation, local synthetic devnet): live scanner enrolment/Live-while-locked,
  block/screen-off/forced-Doze refresh, restart/bridge/reboot recovery, notifications on channel
  `z0-wallet-alerts` (`vis=SECRET`, generic public version) for seven kinds, restart dedupe,
  automatic-staking prepare→commit→devnet bond #1 at height 115→confirmation at height 117,
  failed-attempt classification and retry, five-theme screenshots, and the upgrade chain
  v3.0.3 (33) → v3.1.0 (34) → v3.1.1 (35) → v3.2.0 (36) `UPGRADE_OK` with data preserved.
  Evidence: `v321/evidence/phase4-final/`; matrix: `v321/phase4/TEST_MATRIX.md`. Remaining
  limitations are listed in the README Known limitations and the Phase 5 engineering report.
- Dashboard Rust (Windows / Linux Docker), Java host checks, UI self-test (five themes, guided
  recovery and Storage Saver steps), Android hardening contract, API smoke test, update tooling
  tests, secret/privacy scan, isolated upgrade simulations and two clean builds: recorded in
  `v320` engineering report with exact counts.
