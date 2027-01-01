# Gabara Z0 Android v3.2.0

**Feature release — app 3.2.0 (versionCode 36), published 2027-01-02.** Package
`com.gabara.z0node`, embedded core **Z0 v3.0.2** (upstream commit
`634501b2083c47bebe2b03067f4345696a4d50fe`) with the eleven client-side patches plus
`miner-parent-watch` on z0-Miner v1.0.0 — no consensus change. Production-signed with the same
release key as v3.0.3–v3.1.0 (certificate SHA-256
`12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`); installs in place over
v3.1.0, the private v3.1.1 hotfix (versionCode 35) and v3.0.3.

> **Production-signed release build (2027-01-02):** built from approved source commit
> `e459b254cba0bad7b0a36a3ab239171920699a83` after verifying documentation HEAD
> `8355da5430e7600eb241a70a9370a76a3a0b9740` differed only in markdown (CHANGELOG, README, release notes); two later
> markdown-only commits (`d5faa43`, `cca639e`) finalised the documentation, and the source
> archive is cut at `cca639e`. Production-signed APK
> **`GabaraZ0Node-v3.2.0-release.apk`** — **49,414,667
> bytes**, SHA-256
> `c33ae9c409bff33565589b93b74e67a8dec7dcfc892fd164967b9ab592831ca3`, non-debuggable,
> versionCode 36, versionName 3.2.0, embedded core `3.0.2 (g634501b)`, APK Signature Scheme v3
> only, one signer, certificate SHA-256
> `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02` (identical to the
> production v3.1.0 and the private v3.1.1 hotfix); a second build with the same clean tree,
> binaries and key was byte-identical. This phase resolved the stale staking queue after a
> clean pre-submission failure, added the chain-scoped dev-native prover gate without changing
> mainnet consensus or proof verification, hardened the automatic-staking preview fingerprint
> hold, made the watch layer fail closed on reward-maturity and claim-cache errors, verified
> automatic bond preparation and input merging on an isolated real-payment-proof devnet,
> triggered the Android reward notifications on an isolated emulator, verified Storage Saver
> pruning and physical storage reclamation on an isolated mainnet-store copy, and passed direct
> in-place upgrades. The **production-signed APK** was then verified on the isolated emulator
> with synthetic wallets: installed bytes equal the release APK, non-debuggable (`run-as`
> refused), live balances live/enrolled, automatic-staking bond created with the bundled prover
> on a dev-native node and confirmed at height 81, actual Android notifications for
> `mining_reward`, `mining_mature` (heights 2881 and 2962), `staking_reward` (2940) and
> `staking_mature` (5820), and a production-signed v3.1.1 → v3.2.0 in-place upgrade with data
> preserved. Verification evidence is retained in the project's private audit records (not
> included in the repository).

## Release assets

Published on GitHub as [release v3.2.0](https://github.com/gabara88/gabara-z0-android/releases/tag/v3.2.0):

- `GabaraZ0Node-v3.2.0-release.apk` — production-signed, non-debuggable, versionCode 36,
  versionName 3.2.0, ARM64 (Android 9+); SHA-256
  `c33ae9c409bff33565589b93b74e67a8dec7dcfc892fd164967b9ab592831ca3`; `49,414,667` bytes.
- `GabaraZ0Node-v3.2.0-release.apk.sha256` — SHA-256 sidecar of the APK (`sha256sum -b`).
- `GabaraZ0Node-v3.2.0-source.zip` — sanitised source archive of the release commit `cca639e`
  (executable trees identical to approved source `e459b25`; `e459b25..cca639e` changes
  markdown only); `54,989,963` bytes; SHA-256
  `d1395aabd0877aa7df6733759051eab1de2662ff62989d4e8c165d5f2a3b3baa`; checksum in
  `GabaraZ0Node-v3.2.0-source.zip.sha256` and `SHA256SUMS`.
- `GabaraZ0Node-v3.2.0-source.zip.sha256` — SHA-256 sidecar of the source archive.
- `SHA256SUMS` — checksums of the APK and source archive.
- `RELEASE_NOTES.md` — the release notes copy attached from the release bundle.
- `BINARIES-SHA256SUMS.txt` — SHA-256 of the nine ARM64 binaries built for this release.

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
- All eleven Android patches and `miner-parent-watch` re-checked on the v3.0.2 source and apply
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

> **Verification status — real isolated devnet (2027-01-02 remediation).** With the final
> final v3.2.0 dashboard code on an isolated one-day devnet that verifies **real upstream PA2-V1
> payment proofs** (the upstream `z0d` with two test-only devnet profile patches — payment suite
> beside dev-native staking and upstream-suite proof limits — and no product code patched), the
> approval flow ran end to end. Wallet A (60 + 50 Z0 notes): plan fee 0.005 Z0, change 9.995 Z0;
> a 0.001 Z0 fee limit refused the plan, commit without `owner_confirmed_fee` was refused with
> the disclosure; after raising the limit to 0.01 Z0 and confirming, the preparing payment
> (`2aaf550a…e11`, reference 65, mined at 90) created the exact 100 Z0 note from 60 + 50 Z0 and
> the bond (`536c01be…bc1d6b`, index 0, reference 112) was accepted; the bonds cache showed exactly
> `#0 100 Z0` and reconcile confirmed it at height 151; final balance 18.02102997 Z0 = 9.995
> unlocked change + 8.02602997 immature miner note; no second proposal or bond. Wallet B
> (14 × 8 Z0 notes): plan total 2,800,000 atoms (0.028 Z0) — refused at a 0.001 Z0 limit, run
> under a 0.03 Z0 limit with owner fee confirmation: three consolidation merges (4 × 8 Z0 →
> 31.993 Z0 each, 0.007 Z0 fee each) and a 4-input preparing payment (100 Z0 to self, 3.972 Z0
> change, 0.007 Z0 fee), bond (`cc664ba7…7586`, index 0, reference 385) accepted and confirmed at
> height 437; final balance 19.99802997 Z0 = 11.972 unlocked + 8.02602997 immature; state
> `waiting`/`below_threshold`, no duplicate. Exact evidence files and the observed limitation are
> in the private verification records (not included in the repository).
>
> **Disclosed limitation — chain tip movement between commit re-plan and the real run.** If a
> block arrives after the commit route's read-only re-plan and before the real `z0-wallet stake`
> job plans, the real-run plan digest differs (heights) and the dashboard records the outcome as
> **Unknown** ("Outcome unknown — reconcile") although the result JSON recorded a submitted bond.
> No replacement or duplicate is created; once the bonds cache shows the single new 100 Z0 bond
> index, reconcile (and the next status poll) confirms the recorded index. Reproduced once on
> wallet B and recovered to confirmed at height 437.
>
> **Disclosed limitation — no unattended signing while locked.** Unattended bond-only signing
> while spending is locked is **not supported** by the native wallet today: creating a bond needs
> the owner keys, the restricted attestation keys cannot spend, and `z0-wallet-rpc` has no bond
> method or scoped capability. `background_permission` and `locked_capability` are always
> `false`; restricted mode stays disabled; **every bond requires per-bond owner approval**.
> Implementing a locked bond-only capability needs a new key/relation design and an independent
> security review, which is not part of this release.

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
- **Delivered in v3.2.0 (Phase 1):** the read-only state machine, exact-atom ledger
  accounting, canonical/reorg rollback, catch-up planning, field provenance and JSON contract
  (`dashboard/src/viewwatch.rs`), the `/api/watch/*` routes including `POST /api/watch/enroll` and
  the `status.watch` object, the Android scanner (`WatchMonitor.java` + pure `WatchScanner.java`
  and helpers, host suites `WatchHelpersTest` 565 checks and
  `WatchScannerTest` 315 checks, golden snapshot fixture accepted by the Rust parser and evaluated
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
> tablet was not accessed. The 2027-01-02 remediation run triggered and verified the remaining
> reward kinds on a local one-day synthetic devnet: `staking_reward` at height 2940 (11,553.47012742
> Z0, outbox `staking_reward:2940:5a4bbe0b52b66042`), `mining_mature` at heights 2881 and 2962
> (8.02602997 Z0 each; no spurious mature alert when the staking claim cache arrived) and
> `staking_mature` at height 5820 (11,553.47012742 Z0, `staking_mature:5820:832b2fb66ec32dbd`), all
> on channel `z0-wallet-alerts` with the generic public version (verification evidence
> retained privately).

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
  multiplied by 30 as a monthly forecast. Physical reclamation was exercised in the 2027-01-02
  remediation on an isolated host ext4 copy of a real mainnet store (height 49,157) with the
  seven-day Storage Saver profile and host `z0d 3.0.2` (`--features pqzk`): `dropped the proofs of
  134 stored blocks (465 MiB reclaimed)`; `blocks.z0` allocated size fell 45,320,069,120 B →
  44,832,440,320 B (**487,628,800 B = 465.0 MiB physically released**) while its logical size
  stayed 45,320,017,638 B; `blocks.z0.statements` was compacted from 1,330,196,457 B to
  243,067,848 B (under the 256 MiB cap). On-device physical measurement on the tablet's F2FS
  remains **unverified**; verification evidence is retained privately and is not included in the repository.

## Upgrade and compatibility

- v3.2.0 keeps the guided vote-journal recovery from the private v3.1.1 hotfix; versionCode 36 is
  higher than the hotfix's 35, so a hotfixed installation upgrades normally.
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
  release; device acceptance checks are listed in the Known limitations section of the README
  and in this document.

## What is NOT enabled / unverified in this release

- **Unattended bond signing while spending is locked is NOT enabled.** Automatic Staking is
  approval mode only: `background_permission` and `locked_capability` are always `false`,
  restricted mode stays disabled, and every bond needs per-bond fresh owner authentication and
  confirmation. The acceptance evidence is approval-mode (owner-confirmed), never a locked
  signer.
- **The Android live-balance scanner is wired and emulator-validated (Phase 4; physical device not accessed).** Phase 1 adds bridge enrolment/revocation (`Z0Native.watchEnrol`/`watchRevoke`), `WatchMonitor.java` with the isolated watch-only `z0-wallet-rpc`, the pure `WatchScanner.java` state machine, the atomic snapshot/checkpoint writer, opt-out/identity wipes, restore/migration hooks and the UI scanner status / history / bond provenance. Host tests cover the logic and contracts; the local isolated Android 16 emulator (actual ARM64 APK, synthetic devnet) exercised the Keystore seal/open round-trip, Live snapshots with spending locked, block-driven, screen-off and forced-Doze refresh, and recovery after restart, bridge loss and reboot (after the first unlock). First-scan latency, large-wallet history and pruned-node behaviour on a real device remain unexercised. Until the first snapshot exists the dashboard reports Unavailable (red) and the eye stays closed. With no verified bond cache (or a stale one, >30 min/256 blocks) the bonded figures are withheld (Unavailable) rather than shown as zero.
- **Wallet-alert delivery is wired and emulator-validated (Phase 4 and 2027-01-02 remediation; physical device not accessed).** The alert engine/outbox/ack routes, the Android `z0-alerts` poller, `WalletAlertsPolicy` delivery policy, `WalletAlerts.post` (channel, `VISIBILITY_SECRET`, generic public version, PendingIntent to Settings → Alerts), the ten category switches, the blocked banner actions and the notification-tap route are implemented and host-tested. On the local isolated Android 16 emulator with the actual APK, notifications were delivered and acknowledged for deposit, mining_reward, autostake_proposal, bond_confirmed, bond_failed, monitor_failed and monitor_recovered; the tray showed `vis=SECRET` with a generic public version, a secure keyguard showed no notification content, restart produced no duplicates, and category toggles persisted. The remediation run then triggered and verified `staking_reward` (height 2940, 11,553.47012742 Z0), `mining_mature` (heights 2881 and 2962, 8.02602997 Z0 each; no spurious mature alert when the staking claim cache arrived) and `staking_mature` (height 5820, 11,553.47012742 Z0) on the local one-day synthetic devnet with the generic public version. The reward notifications were repeated on the production-signed release APK with the same event ids and titles (see Verification summary).
- **Physical storage reclamation was exercised on host ext4, not on the tablet's F2FS.** On
  2027-01-02 an isolated host ext4 copy of a real mainnet store (height 49,157) with the
  seven-day Storage Saver profile and host `z0d 3.0.2` (`--features pqzk`) logged `dropped the
  proofs of 134 stored blocks (465 MiB reclaimed)`; `blocks.z0` allocated size (`st_blocks × 512`)
  fell from 45,320,069,120 B to 44,832,440,320 B (487,628,800 B = 465.0 MiB released), its logical
  size stayed 45,320,017,638 B, and `blocks.z0.statements` was compacted from 1,330,196,457 B to
  243,067,848 B (under the 256 MiB cap). On-device physical reclamation on the tablet's F2FS, the
  app-driven Storage Saver restart flow on a physical device and the `reclaim` path for hole-less
  store copies remain unverified. **Projected storage savings and forecasts** (projected bytes or
  GB per day, projected free space at fill end and estimated lifespan/time-to-reserve) are model
  projections, not measured savings, until enough post-fill measurements exist. An on-demand
  `getblockinfo` for an old height took 479–488 s
  with the bounded statements cache and timed out during capture. The forecast contract
  arithmetic is verified on the host and against the synthetic fixture; the 6.63 GB/day fill
  trend is a fixture input, not a monthly forecast. Verification evidence is retained
  privately and is not included in the repository.
- **Real-UI acceptance evidence is recorded in the final report.** The test-only adapter core and
  the headless self-test driver cover the owner's 62 approval-mode scenarios at API/runtime level
  (0 mismatches against the comparator contract at that level). The browser-driven real-UI run
  (`tests/acceptance/run_acceptance.sh` with `acceptance.js` against the test-only `ACC_MODE=1`
  fixture server) passed on the production-signed release APK. Production signing was performed
  locally with the owner's approval; the APK was not installed on a personal device.
- **CI status.** GitHub Actions `ci`: pull request #1 run 53210903282 passed (host-tests, ui-selftest, wallet-lock-tests); main run 53211820303 failed only in the `tests/host/test_update_android.sh` harness (a SIGPIPE race under `pipefail`: 11 false missing-code checks; product code unaffected), fixed in test-harness-only commit `f37190f`; main run 53212457433 passed; the manual `android-build.yml` workflow was not run.
- **Existing device acceptance still applies:** Android WebView rendering of the new cards and
  the three illustrated themes, the guided-recovery flow and in-app update installation on a real
  device remain device acceptance. The v3.2.0 APK is published as GitHub release v3.2.0; the
  previous stable release is v3.1.0. The physical tablet was not accessed.

## Verification summary (production-signed release)

- Native (production source): the eleven-patch stack on v3.0.2 applies cleanly; patch 11
  `patches/upstream-wallet-stake-json.patch` is 5,414 lines (292,195 B, sha256 `122905c7…c2c6`),
  10 files (+4667/−176). Docker rust:1.96: `z0-wallet` lib **224 passed**, `stake_preview` **20**,
  `stake_dry_run` **25**, `stake_run` **2**, `stake_timing` **2**; CI lock list **61 passed**
  (os_lock 13, rpc_refresh_save 2, stake_history 14, stake_journal 9, stake_signer 12,
  vote_duty 8, vote_journal_recovery 3); `cargo clippy -p z0-wallet --all-targets --no-deps -D
  warnings` clean with the two pre-existing lints allowed (`clippy::map_entry`,
  `clippy::needless_borrows_for_generic_args`).
- **Production-signed release build (2027-01-02):** clean LF clone of documentation HEAD
  `8355da5430e7600eb241a70a9370a76a3a0b9740` (verified markdown-only over approved source
  `e459b254cba0bad7b0a36a3ab239171920699a83`: CHANGELOG, README, release notes only) built the
  nine ARM64 binaries with all 11 patches, then `Z0_RELEASE=1 scripts/build_apk.sh` with the
  original production keystore produced `GabaraZ0Node-v3.2.0-release.apk`: **49,414,667 bytes**,
  SHA-256 `c33ae9c409bff33565589b93b74e67a8dec7dcfc892fd164967b9ab592831ca3`, non-debuggable,
  versionCode 36, versionName 3.2.0, embedded core `3.0.2 (g634501b)`, APK Signature Scheme v3
  only, one signer, certificate SHA-256
  `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02` (identical to the
  production v3.1.0 and the private v3.1.1 hotfix). A second build with the same clean tree,
  binaries and key was byte-identical. Production binaries (`BINARIES-SHA256SUMS.txt`): z0d
  `f349c0c4…`, z0-voter `b3cd4d27…`, z0-wallet `993d8508…`, z0-wallet-rpc `a56b97f8…`, z0-miner
  `49e94371…`, z0-dashboard `d8ed761f…`, z0-updater `75afd107…`, sa2-prover `7d4d9ac2…`,
  pa2-prover `25a55cb7…`; the seven non-prover binaries match the test-signed candidate, while
  the two upstream provers are rebuilt fresh (they are not bit-for-bit reproducible across
  builds).
- **Production-signed APK emulator verification (isolated x86_64 Android 16 API 36 emulator,
  production-signed ARM64 APK, synthetic wallet and fresh one-day devnet only; physical tablet
  not accessed):** installed base APK bytes equal the release APK; non-debuggable (`run-as`
  refused); synthetic wallet unlock and balance 218.02602997 Z0 (210.00000000 spendable,
  8.02602997 immature at height 80); live-balances enrolment from the UI and a Live/Green
  full-view snapshot at height 81 (spendable 110 Z0, immature 8.02602997 Z0, 1 bond 100 Z0);
  automatic staking with the bundled `sa2-prover` present (`prover_sa2_ready:true`) on a
  `verifier:"dev-native"` node created bond `f0c2e413…57bb` (100 Z0, reference height 80,
  accepted) and reconciled it confirmed at height 81; actual Android notifications on channel
  `z0-wallet-alerts` (`VISIBILITY_SECRET`, generic public version) for `mining_reward` (id
  23006, height 82, 8.02602997 Z0), `mining_mature` (id 23001, heights 2881 and 2962, 8.02602997
  Z0; immature 1,605,205,994 → 802,602,997 → 0), `staking_reward` (id 23007, height 2940,
  11,553.47012742 Z0) and `staking_mature` (id 23002, height 5820, 11,553.47012742 Z0), with
  delivered to the alert outbox and acknowledged by the poller (each event was acked on the next tick; the final event was captured immediately before its ack tick) with no spurious mature alert before the claim matured; production-signed
  v3.1.1 (35) → v3.2.0 (36) in-place upgrade `PROD_UPGRADE_OK` with marker/settings hashes
  preserved; acceptance harness 62/62 with the owner comparator exit 0 against the
  production-signed APK; in-app updater metadata recognition in an isolated loopback test;
  privacy/secret scan of the clean source, production APK and production binaries 0 hits.
  Verification evidence is retained privately and is not included in the repository.
- Additional scope modules and dashboard Rust: `autobond.rs` 51 unit tests, `viewwatch.rs` 50,
  `alerts.rs` 38, `autostake_plan.rs` 7, `forecast.rs` 18 — included in the dashboard Rust suite
  **359 passed, 0 failed** on Windows and **377 passed, 0 failed** on Linux in Docker
  (rust:1.96-bookworm, `--release --locked --test-threads=1`, including the unix-only tests
  `preview_hold_restores_the_hot_rpc_that_it_stopped` and
  `bonds_job_passes_private_staking_cache_path`) and a successful `cargo build --release`.
  Java host tests **3142 passed, 0 failed** (14 suites, including `WalletAlertsPolicyTest` 453,
  `WalletAlertsDeliveryTest` 433, `WatchHelpersTest` 565 with the public staking claim cache and
  reward maturity, `WatchScannerTest` 315); the app Java compile check is clean. `tests/ui/api_smoke.sh`
  392 passed / 0 failed; the 666-step UI self-test **666/666/0** against the rebuilt fixture
  server (one earlier run had two headless-Chrome `requestAnimationFrame` timing flakes in the
  eye no-animation steps; the clean rerun is recorded in the remediation evidence); Android
  hardening contract **2026/0**; update simulation **97/0**; `update_android.sh` **220/0**;
  update-health **20/0**; v2.2.0 updater compatibility **44/0**; deterministic APK check **20/0**
  (two builds in different timezones byte-identical); the test-signed pre-production APK was
  independently rebuilt from `git archive e459b25` (upgrade-test builder) and from the clean
  `e459b25` build tree (`scripts/build_apk.sh`) with the same binaries and was byte-identical
  (`b241812f…d5b6`); the production-signed release APK was reproduced byte-identically
  (`c33ae9c4…1ca3`). The five-theme screenshots and the additional-scope cards (settings
  staking automation, live balances, alerts enabled/blocked, automatic-staking overview,
  approval dialog, unresolved state, locked live snapshot, storage forecast) were re-captured
  from the final v3.2.0 UI with fixture-only states (72 numbered shots + 5 banner clips;
  9 new published PNGs; identity gate checked `app 3.2.0 (36)` / core `3.0.2 (g634501b)` and the
  new DOM/routes; synthetic data only, no metadata chunks).
- Acceptance harness: 62 approval-mode scenarios from the owner's package ran through the
  production UI (`tests/acceptance/run_acceptance.sh` / `acceptance.js`, test-only `ACC_MODE=1`
  fixture server) against the **production-signed release APK**
  `c33ae9c409bff33565589b93b74e67a8dec7dcfc892fd164967b9ab592831ca3` at commit
  `e459b254cba0bad7b0a36a3ab239171920699a83`: **ACCEPTANCE ok=True total=62 passed=62 failed=0**,
  and the owner's comparator `check.py --mode approval check` exited 0 ("62 supplied scenarios
  agree with the contract"). The earlier test-signed candidate `b241812f…d5b6` also passed.
- Phase 4 emulator verification (local isolated x86_64 Android 16 API 36 emulator, actual ARM64
  APK through NDK translation, local synthetic devnet): live scanner enrolment/Live-while-locked,
  block/screen-off/forced-Doze refresh, restart/bridge/reboot recovery, notifications on channel
  `z0-wallet-alerts` (`vis=SECRET`, generic public version) for seven kinds, restart dedupe,
  automatic-staking prepare→commit→devnet bond #1 at height 115→confirmation at height 117,
  failed-attempt classification and retry, five-theme screenshots, and the upgrade chain
  v3.0.3 (33) → v3.1.0 (34) → v3.1.1 (35) → v3.2.0 (36) `UPGRADE_OK` with data preserved.
  Remaining limitations are listed in the README Known limitations and in this document.
- Dashboard Rust (Windows / Linux Docker), Java host checks, UI self-test (five themes, guided
  recovery and Storage Saver steps), Android hardening contract, API smoke test, update tooling
  tests, secret/privacy scan, isolated upgrade simulations and two clean builds: exact counts
  are recorded in this verification summary.
