# Changelog

All notable changes to Gabara Z0 Android. The released line follows the version progression
`2.2.0` → `3.0.0` → `3.0.1` → `3.0.2` → `3.0.3` → `3.1.0` → `3.2.0` (each release increments `versionCode`);
**v3.2.0** (versionCode 36) is the latest published release (2027-01-02), production-signed with
the same production key as v3.0.3–v3.1.0 and listed under `[3.2.0]`. **v3.1.0** (versionCode 34)
is the previous release, published 2027-01-01. Earlier `v2.x.0-rcN` entries are
pre-release history; dates are the year-month of the local build. The `2.2.1` / `2.2.2` / `2.3.0`
progression mentioned in older entries below was superseded by the v3.0.0 release.

## [3.2.0] — 2027-01-02 (published)

- **v3.2.0 production signing and final verification (2027-01-02) — published.** Clean LF clone of documentation HEAD `8355da5430e7600eb241a70a9370a76a3a0b9740` (verified markdown-only over approved source `e459b254cba0bad7b0a36a3ab239171920699a83`: CHANGELOG, README, release notes only) built the nine ARM64 binaries with all 11 patches; `Z0_RELEASE=1 scripts/build_apk.sh` with the original production signing key produced `GabaraZ0Node-v3.2.0-release.apk`: **49,414,667 bytes, SHA-256 `c33ae9c409bff33565589b93b74e67a8dec7dcfc892fd164967b9ab592831ca3`**, non-debuggable, versionCode 36, versionName 3.2.0, embedded core `3.0.2 (g634501b)`, APK Signature Scheme v3 only, one signer, certificate SHA-256 `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02` (identical to the production v3.1.0 and the private v3.1.1 hotfix). A second build with the same clean tree, binaries and key was byte-identical. Production binaries: z0d `f349c0c4…`, z0-voter `b3cd4d27…`, z0-wallet `993d8508…`, z0-wallet-rpc `a56b97f8…`, z0-miner `49e94371…`, z0-dashboard `d8ed761f…`, z0-updater `75afd107…`, sa2-prover `7d4d9ac2…`, pa2-prover `25a55cb7…` (the seven non-prover binaries match the test-signed candidate; the two upstream provers are rebuilt fresh and are not bit-for-bit reproducible). Verified on the actual production-signed APK on the isolated x86_64 Android 16 emulator with a synthetic wallet and fresh one-day devnet only (physical tablet, live wallet and funds not accessed): installed APK bytes equal the release APK and the app is non-debuggable (`run-as` refused); synthetic wallet unlock and balance; live-balances enrolment and Live/Green full-view snapshot at height 81; automatic-staking bond `f0c2e413…57bb` created with the bundled `sa2-prover` present (`prover_sa2_ready:true`) on a `verifier:"dev-native"` node and reconciled confirmed at height 81; actual Android notifications on channel `z0-wallet-alerts` (`VISIBILITY_SECRET`, generic public version) for `mining_reward` (id 23006, height 82), `mining_mature` (id 23001, heights 2881 and 2962), `staking_reward` (id 23007, height 2940) and `staking_mature` (id 23002, height 5820), delivered to the alert outbox and acknowledged by the poller (the final event captured immediately before its ack tick), with no spurious mature alert before maturity; production-signed private v3.1.1 (35) → v3.2.0 (36) in-place upgrade `PROD_UPGRADE_OK` with marker/settings hashes preserved; acceptance harness 62/62 with the owner comparator exit 0 on the production-signed APK; in-app updater recognises the prepared release metadata in an isolated loopback test; privacy/secret scan of the clean source, production APK and production binaries 0 hits. Published as GitHub release v3.2.0 on 2027-01-02 (source commit `e459b25`, final documentation commit `cca639e`; the APK was not installed on a personal device). GitHub Actions `ci`: pull request #1 run 53210903282 passed (host-tests, ui-selftest, wallet-lock-tests); main run 53211820303 failed only in the `tests/host/test_update_android.sh` harness (a SIGPIPE race under `pipefail`: 11 false missing-code checks; product code unaffected), fixed in test-harness-only commit `f37190f`; main run 53212457433 passed; the manual `android-build.yml` workflow was not run.
- **v3.2.0 pre-signing remediation phase (2027-01-02) — pre-production test-signed candidate.** Local commits
  `087cba72`, `a32e9959`, `0715b36` and `e459b25` on `feat/v3.2.0`; at that phase nothing was
  pushed, merged, tagged, published or installed, and the owner's tablet, live wallet and funds
  were not touched (production signing followed in the entry above).
  **(1) Stale staking queue after a confirmed pre-submission failure.** Patch 11
  (`patches/upstream-wallet-stake-json.patch`, 5,414 lines, sha256 `122905c7…c2c6`) adds
  `StakeRunReport.submission_attempted`, `restore_stake_queue_after_clean_failure` and the
  `error_before_submit` / `partial` result phases: a clean pre-submission failure restores and
  persists the pre-run queue (only `queue_left` after a successful save); any accepted or lost
  submission keeps the queue and is never retried or discarded automatically. Verified on a real
  devnet (payment-refused failure: `phase:"error_before_submit"`, `queue_left:[]`, next dry run
  `queue_before:[]`, balance unchanged) and by native tests (lib 224, stake_preview 20,
  stake_dry_run 25, stake_run 2, stake_timing 2, CI lock list 61/0, clippy allowed clean).
  **(2) Automatic bond preparation and input merging on an isolated real devnet.** With real
  upstream PA2-V1 payment proofs (host upstream `z0d` with two test-only devnet profile patches:
  payment suite beside dev-native staking; upstream-suite proof limits — no product code
  patched) and the candidate host dashboard: wallet A (60 + 50 Z0) — a 0.001 Z0 fee limit
  refused the 0.005 Z0 plan and a commit without owner fee confirmation was refused with the
  disclosure; preparing payment `2aaf550a…e11` (fee 0.005 Z0, change 9.995 Z0) created the exact
  100 Z0 note and bond `536c01be…bc1d6b` was confirmed at height 151; wallet B (14 × 8 Z0) — a
  0.001 Z0 limit refused the 0.028 Z0 plan, then 3 consolidation merges (4 × 8 Z0 → 31.993 Z0
  each, 0.007 Z0 each; merge fees 0.021 Z0) plus a 4-input preparing payment (100 Z0 to self,
  3.972 Z0 change, 0.007 Z0) created bond `cc664ba7…7586`, confirmed at height 437. Both left
  balances below 110 Z0 with no second proposal or bond. Observed limitation: a block mined
  between the commit route's re-plan and the real run's planning snapshot made the outcome
  Unknown until reconcile confirmed the recorded bond index (no duplicate or replacement).
  The preview-hold fix restores the hot wallet RPC that the automatic-staking preview
  fingerprint hold stopped (`preview_rpc_was_running`, restart in `preview_fingerprint_end`),
  so prepare/commit also work without the optional live-balances monitor. Security-review
  hardening: the restart is skipped beside a running wallet job, daemon start, recovery or a
  locked session; other non-dry wallet commands are refused while a preview hold is open; the
  prepare route closes the hold and restarts the RPC before re-evaluating its approval inputs;
  the commit route keeps the hold open through its approval decision, evaluates its inputs from
  the flushed pre-window facts (`preview_hold_rpc_flushed`) while the cached balance/height
  must still match the node height, and on success keeps the RPC down for the real stake job
  (`keep_rpc_down_after_preview`; the job's own stop/restart path applies); a refusal restores
  the RPC as usual. New unix tests cover the restart conditions, busy-job case and keep-down.
  **(3) Devnet SA2 prover precedence.** `stake_prover.rs` now gates the dev-native raw transport
  on both the chain and the node capability: `chain_allows_dev_native` reads the network name
  from the padded chain id (dev networks only; never main, test or unknown chains),
  `dev_native_transport(info, dev_network)` requires that check and the node's `dev-native`
  verifier, and `stake_daemon.rs` applies the same chain check. On a devnet node reporting
  `verifier:"dev-native"` the wallet uses the dev-native suite and transport before any
  configured SA2 prover (so the dashboard's bundled `--sa2-prover` works without renaming);
  main/test wallets never take the raw transport even if an untrusted node claims `dev-native`,
  omits the verifier or reports it disabled, and still consult a configured SA2/OpenVM prover.
  OpenVM nodes still require and use the configured prover (no mainnet consensus or
  proof-verification change; native tests cover dev-native on a dev chain, main/test refusal,
  the main/test refusal including a node reporting staking disabled, and `chain_allows_dev_native` for main/test/dev/unknown). Verified
  on an unmodified candidate emulator install with the bundled `sa2-prover` present
  (`prover_sa2_ready:true`, interim pre-review remediation build `46d42d48…19d7`): automatic
  bond `44cb8699…5745` created at reference height 80 and confirmed at height 81 against
  `verifier:"dev-native"`; the chain-scoped hardening added after the security review is covered
  by the native unit tests.
  **(4) Android reward notifications.** On an isolated emulator with a one-day synthetic devnet
  the previously untriggered kinds fired and were acknowledged on channel `z0-wallet-alerts`
  (`VISIBILITY_SECRET`, generic public version): `staking_reward` (id 23007, height 2940,
  11,553.47012742 Z0), `mining_mature` (id 23001, heights 2881 and 2962, 8.02602997 Z0 each; no
  spurious mature alert when the staking claim cache arrived) and `staking_mature` (id 23002,
  height 5820, 11,553.47012742 Z0). **(5) Storage Saver pruning and physical reclamation.** Host
  x86_64 `z0d 3.0.2` (`--features pqzk`) on an isolated ext4 copy of a real mainnet store
  (height 49,157) with the seven-day profile (`prune_depth:20160`, `prune_without_finality:true`,
  `statements_cache_mb:256`) replayed the store, logged `dropped the proofs of 134 stored blocks
  (465 MiB reclaimed)`, released 487,628,800 B physically (`st_blocks × 512` 45,320,069,120 →
  44,832,440,320 B) with logical size unchanged (45,320,017,638 B), and compacted
  `blocks.z0.statements` from 1,330,196,457 B to 243,067,848 B; on-device F2FS remains
  unverified. **(6) Direct upgrades.** On the isolated emulator, direct in-place upgrades from
  v3.0.3 (33), v3.1.0 (34) and v3.1.1 (35) to the final v3.2.0 APK each succeeded
  (`DIRECT_UPGRADE_OK`), preserving the data marker and settings and launching app 3.2.0 (36) /
  core 3.0.2 (g634501b). **(7) Regressions, review and final build.** Independent security
  re-review of the remediation fixes found and resolved: main/test wallets never take the
  dev-native raw transport (chain-scoped gate; all stake call sites use
  `chain_allows_dev_native(&chain_id)`; positive configured-prover test); dashboard preview
  holds also refuse staking-daemon starts and direct RPC starts (unlock/`start_rpc`), and a
  hold closing beside a timed-out dry preview records a deferred restart honoured by the
  dry-job finalizer; the watch ledger uses a valid claim cache's own reward maturity on legacy
  nodes, restores the staking-only legacy fallback, and fails closed on a malformed /
  unreadable / oversized claim cache even while `bondsKnown=false`. Dashboard Rust 359/0
  Windows and 377/0 Linux (Docker, incl. unix-only tests); Java 3142/0 (WatchHelpers 565,
  WatchScanner 315); hardening 2026/0; API smoke 392/0; UI self-test 666/666/0; update
  simulation 97/0, update_android 220/0, update-health 20/0, v2.2.0 compatibility 44/0;
  deterministic APK 20/0; docs links 306/0; native patch 11: lib 224, stake_preview 20,
  stake_dry_run 25, stake_run 2, stake_timing 2, CI lock list 61/0, clippy (pre-existing lints
  allowed) clean; acceptance 62/62 with the owner comparator exit 0 at `e459b25`; direct
  in-place upgrades v3.0.3/v3.1.0/v3.1.1 → final APK; screenshots re-captured from the final UI
  (72 numbered shots + 5 banner clips, 9 new published PNGs, identity-gated, synthetic only).
  Pre-production test-signed candidate APK from `e459b25` + clean-build binaries: **49,414,667 B,
  SHA-256 `b241812fdd71effc8ca71b31aaaaa9593ffb120f5ab914462f7cce41c576d5b6`** (test-signed
  throwaway `z0-test-upgrade.jks`, cert `1dde7f39…e5d2`, debuggable — NOT production; independent
  `build_apk.sh` rebuild byte-identical; superseded by the production-signed release APK above). Verification evidence is retained privately and is not included in the repository.
  Remaining limitations: physical tablet not accessed; host-test-only devnet profile patches;
  the tip-move race above; emulator reward-notification and prover-precedence runs used the
  interim pre-review remediation build (`46d42d48…19d7`; the final candidate differs in the
  dashboard preview-hold hardening, the watch-layer fail-closed fixes covered by host tests
  and the chain-scoped native prover gate covered by native unit tests; acceptance and direct
  upgrades ran on the final APK); on-device F2FS reclamation unverified; upstream SA2/PA2
  prover binaries are not bit-for-bit reproducible.
- **v3.2.0 final completion — Phase 4 emulator verification, Phase 5 security re-review and final candidate build (superseded by the production-signed release above).**
  Local isolated x86_64 Android 16 (API 36) emulator + local synthetic devnet, actual ARM64 APK
  through NDK translation: watch enrolment/Keystore-sealed view material and Live snapshots while
  spending is locked; block-driven (114→117), screen-off (117→118) and forced-Doze deep-idle
  (118→119) refresh; restart, bridge-loss and reboot (after first unlock) recovery with alerts
  `monitor_failed`/`monitor_recovered`; Android notifications on channel `z0-wallet-alerts`
  (`vis=SECRET`, generic public version, no duplicates after restart, no content on a secure
  keyguard) for deposit, mining_reward, autostake_proposal, bond_confirmed, bond_failed,
  monitor_failed and monitor_recovered; automatic-staking prepare→commit→devnet bond #1 (height
  115, id `7c36c77b…5159`) → bonds-cache confirmation at height 117, plus a failed pre-submit
  attempt classified `error_before_submit`/Failed with `bond_failed`; all five themes screenshots;
  upgrade chain v3.0.3 (33) → v3.1.0 (34) → v3.1.1 (35) → v3.2.0 (36) `UPGRADE_OK` with data
  preserved. Security re-review fixes: preview fingerprint hold + dry-job finalizer RPC-restart
  skip (the emulator prepare failure root cause: a job finalizer restarting the hot wallet-rpc
  rewrote the wallet file after the dry run), identity-mismatch guards on status/reconcile/dismiss,
  alert tick baseline ordering, ledger fail-closed when `bonds_known:false`, matured-fallback
  removal and per-kind immature attribution, NodeService SharedPreferences commit checks,
  notification-tap extra consumption, stale stake-queue/retry limitation documented, docs/counts
  reconciled. Candidate at that phase (superseded by the 2027-01-02 production-signed release
  above): commit `a1915f9fc079a190b8b312c4a8b548f43507b734`; APK
  49,410,571 B SHA-256 `867623ae4452b03cc64f9df075444c956a959cc1c0106163d3413ef069795ca5`
  (test-signed throwaway `z0-test-upgrade.jks`, cert `1dde7f39…e5d2`, debuggable; NOT production);
  Rust 359/0, Java 3080/0, hardening 2015/0, API smoke 392/0, UI selftest 666/666/0, update
  97/0 + 220/0 + 44/0 + 20/0, deterministic APK 20/0, 62/62 acceptance + comparator exit 0,
  upgrade verification 99/0. Residual limitations: physical tablet not accessed; devnet bond
  creation used the dev-native transport with the bundled SA2 prover renamed on the test device
  (upstream `stake_proof_suite` prefers a configured SA2 prover before checking dev-native;
  mainnet OpenVM nodes use the prover normally); after a clean pre-submit failure the wallet
  stake queue keeps the planned entry and the next automatic prepare refuses until it is
  resumed/cleared; `staking_reward`/`mining_mature`/`staking_mature` and the prep/merge path were
  not triggered on the devnet (synthetic/route tests cover them); reboot monitoring resumes after
  first unlock; Storage Saver real pruning/mode not exercised on the devnet emulator; upstream
  SA2/PA2 prover binaries are not bit-for-bit reproducible. Verification evidence and the test matrix are retained privately and are not included in the repository.
- **v3.2.0 final completion — Phase 3 automatic staking: same-wallet preparation, accurate fee
  preview and enforced fee cap, result-JSON reconciliation and recovery.** Native patch 11
  `patches/upstream-wallet-stake-json.patch` (5414 lines, sha256 `122905c7…c2c6`, eleventh/last in
  the stack; wallet-only, no consensus change) adds `stake --plan-json PATH --result-json PATH
  --max-fee-atoms ATOMS`, a shared planner/executor (`next_queue_step`), exact-note/prep/merge fee
  preview, runtime fee-cap refusal before every proof, lost-`submitbond` recording under the
  expected stake id and atomic write-through results. Dashboard: `dashboard/src/autostake_plan.rs`
  validates plans/results strictly; `POST /api/autostake/approve/prepare` runs the read-only patch-11
  dry run with server-fixed plan/result paths and the owner fee limit, records the full approval
  fields + `run_id`/`plan_digest` in `run/autostake.prepared.json` and returns bond fee, prep fee
  (chain floor included), merge fees, total fee, prep inputs/change, remaining after and fee limit;
  `POST /api/autostake/approve/commit` rejects client fee/path fields, requires
  `owner_confirmed_fee:true` for any nonzero fee, re-plans read-only and compares the full plan,
  persists Submitting + baseline + marker under `ACC_LOCK`, executes the normal `z0-wallet stake
  --amount 100 --max-bonds 1 --fee 0 --send-fee 0 --max-fee-atoms <approved total> --plan-json
  run/autostake.commit.plan.json --result-json run/autostake.result.json`, and classifies the
  result JSON (Pending / PrepPaid `prep_paid_bond_missing` / Failed pre-broadcast / Unknown);
  reconcile matches the recorded bond index against the cached bonds with manual-conflict
  detection; `POST /api/autostake/dismiss` (fresh auth, server-computed evidence only; zero new
  100 Z0 indices + clean refusal or passed unconfirmed deadline/not in stake pool) records history
  with prep/merge/bond ids and fees paid and archives late bonds as `late_bond`; `/api/wallet/cmd`
  rejects client-supplied stake plan/result paths and fee overrides; status adds `approval`,
  `approval_phase`, `can_dismiss`, `can_reconcile`, outcome/result details. UI shows the full fee
  breakdown and preparation inputs/change in the approval modal and confirmation dialog, sends
  `run_id` + `owner_confirmed_fee` when a fee is due, and renders unresolved/prep-paid/unknown
  proposals with **Reconcile** and fresh-auth-confirmed **Dismiss** (never auto-retry/replace).
  Tests: Rust dashboard **359 passed**, including 22 new Phase 3 tests (plan parser, argv/paths,
  prepare/commit with prep, fee cap, result outcomes, reconcile/conflict, prep-paid, dismiss,
  late bond); native patch 11 tests (`stake_preview` 20, `stake_dry_run` 25, `stake_run` 2, lib
  224 + integration suites) and clippy no-deps pass in `patches/upstream-wallet-stake-json.md`.
- **Independent Phase 1 security review fixes.** Primary-wallet-header identity for the watch
  material (watch-only wallet has its own random salt), enrolment hold across enrol→seal→enable,
  material-generation guard cancelling in-flight snapshot/checkpoint writes on revoke/enrol,
  watch-rpc port ownership verified via the child's serving log line + alive settle before any
  bearer token is sent, sign-in-probe + process guard before the mismatch-disable cookie,
  stop/revive lifecycle fixes, hot-wallet scan-tip birthday on empty history (never node height),
  disable clears the stale bound identity (re-enrol after wallet change works), stale bond cache
  (>30 min/256 blocks) withheld as Unavailable, rewards flags fail closed, export-view-key temp
  sweep, direct aapt2 discovery in the repro test, ui ordering/connected/missing-snapshot fixes,
  and a golden snapshot produced end to end by `WatchLedgerBuilder.build`.

- **Automatic Staking — owner-approval mode (release-checks additional scope; backend + UI + tests).**
  New pure-std engine `dashboard/src/autobond.rs` (51 unit tests) and routes `GET /api/autostake/status`,
  `POST /api/autostake/{enable,fee,disable,approve/prepare,approve/commit,cancel,reconcile}` (state
  `run/autostake.json`, 0600; a corrupt file is kept as `run/autostake.json.corrupt` and fails closed).
  Opt-in by default off per wallet; enabling and changing the fee limit require the fresh-auth
  window and bind the authorisation to the stable wallet identity (`run/wallet.identity`, a
  SHA-256 prefix of the wallet's public v2 header salt written on first unlock); fails closed on
  restore pending, wallet journal recovery, identity mismatch or missing/corrupt state. Exact
  integer atoms: trigger confirmed spendable ≥ 110 Z0 (11,000,000,000 atoms), exactly one 100 Z0
  bond (10,000,000,000 atoms) owned by the wallet; immature/bonded/pending/reserved notes
  excluded once; fee cap default 0 and capped at 10 Z0; `fee > max_fee` or a nonzero fee leaving
  < 10 Z0 is an explicit disclosure requiring owner confirmation; subsequent Phase 3 completion (top of this section) enables same-wallet preparation with a
  strict patch-11 plan preview, enforces the owner fee limit with `--max-fee-atoms`, requires
  `owner_confirmed_fee:true` for any nonzero fee and reconciles from the result JSON; no ordinary sends, beneficiaries or limit changes. **While spending is locked it never signs or submits**: it
  queues one durable proposal shown as **Approval required**; after fresh authentication the
  preview is refreshed with a read-only stake dry-run (`approve/prepare`) and the owner must
  confirm (`approve/commit`); changed inputs/fees/term/identity/tip require fresh authentication
  and confirmation again (`inputs changed; fresh authentication and confirmation required`).
  Approval mode executes only through the normal dashboard wallet job path with the official
  `z0-wallet stake` (Phase 3: `--amount 100 --max-bonds 1 --fee 0 --send-fee 0 --max-fee-atoms
  <approved total> --plan-json … --result-json …`) while unlocked with the fresh-auth window,
  then relocks; a durable Submitting intent is persisted
  before the signer (with a starting job marker so status polls never resolve it to Unknown
  while the job starts); a job exit never confirms a bond (only exactly one new exact 100 Z0
  bond index versus the pre-commit baseline in a cached bonds list fetched at/after approval
  does; ambiguous multiple new bonds stay Pending); lost response/service death/reboot reconciles the
  original transaction (`/reconcile`, foreign txids refused) and never replaces on timeout; one
  pending bond at a time; history has amount, fee, state, confirmation height and next action;
  disabling is immediate, needs no fresh auth, stops new signatures and keeps only broadcast
  intents for reconciliation. No consensus change, no locked signer. UI: Settings → Staking
  automation card `#autoStakeCard` (switch `#setAutoStake`, fee limit `#asFeeLimit`, background
  permission line always "not available — every bond needs your approval while spending is
  locked", revoke `#asRevoke`, approval banner `#asApprovalNeeded`), Staking & Voting →
  Overview `#asCard` (`#asState` Off/Waiting/Paused/Approval required/Pending/Confirmed/Failed,
  `#asReason`, `#asNext`, `#asConfirmedCount`, `#asHistory`, `#asReviewBtn`), approval modal
  `#asApprovalModal` (`#asApproveBtn`, refreshed preview, `#asConfirmBondBtn`). **Disclosed
  limitation:** unattended bond-only signing while spending is locked is **not supported** by the
  native wallet today (bond creation needs the owner keys; restricted attestation keys cannot
  spend; `z0-wallet-rpc` has no bond method or scoped capability); `background_permission` and
  `locked_capability` are always false, restricted mode stays disabled and every bond needs
  per-bond owner approval. A locked bond-only capability needs a new key/relation design and an
  independent security review, which is not done.
- **v3.2.0 Phase 1 — live-balance scanner wired (Android `WatchMonitor`, bridge enrolment,
  honest provenance/history UI).** `POST /api/watch/enroll` (fresh-auth window + unlocked
  full-mode wallet; `WalletMon::watch_enrol`) exports the full view key with `z0-wallet
  export-view-key --full` into a 0600 `run/secrets` temp, creates the isolated watch-only wallet
  `data/watch/z0-wallet.json` (`create-watch --birthday`; birthday = `run/wallet.birthday` (now
  written 0600 on successful `create`/`restore`) else lowest incoming transfer height − 1 else
  node height, clamped 1..node height; hot RPC failure refuses "unlock the wallet first"), wipes
  previous watch material, removes temp secrets on every path, never logs/returns the view key or
  the watch-wallet passphrase and verifies the watch-wallet public v2 header/network. Bridge
  `Z0Native.watchEnrol(fallbackSeconds)` (single-flight; `SecureRandom` 64-hex watch-wallet
  passphrase generated in Java; byte-body POST; `ViewVault.seal` w1 envelope
  `{"v":1,"kind":"watch-wallet-passphrase","pass","identity","fingerprint"}`; `POST
  /api/watch/enable`; zeroized buffers; rollback on failure; `reauth_required` retried once by
  the UI) and `Z0Native.watchRevoke()` (disable, wipe seal + watch material, stop scanner).
  Pure-Java scanner: `WatchPolicy` (identity/argv/settings/decision, canonical + reorg-rollback
  ports, backoff), `WatchRpcJson` (strict z0d `getinfo`/`getheaders` and wallet-rpc `refresh`/
  `get_height`/`get_balance`/`get_transfers`/`get_reward_account` parsers, 16 MiB history bound),
  `WatchBonds` (`run/wallet.bonds.json` rows + claims, exact atoms), `WatchLedgerBuilder` (exact
  ledger mapping + fail-closed cross-checks), `WatchSnapshotBuilder` (strict snapshot JSON,
  atomic 0600, golden fixture `tests/host/fixtures/watch-snapshot.golden.json` also read by the
  Rust test feeding `acc_parse_watch_snapshot` + `evaluate` → Live/Green), `WatchRpcClient`
  (loopback HTTP, bounded, never logs bodies/tokens), `WatchScanner` (3-attempt tip bracket,
  `getheaders` tip proof at the scan height, ≤32-entry checkpoint ring within 2048 blocks,
  reorg rollback newest→oldest, deep reorg = full-rescan log without a snapshot, behind /
  disconnected snapshots, quiet-chain renewal at `min(fallback, 150)` s, backoff
  2/4/8/15/30/60 s, coalesced follow-ups). Android `WatchMonitor.java` (owned by `NodeService`):
  isolated watch-only `z0-wallet-rpc` on 127.0.0.1:9941 (`--wallet data/watch/z0-wallet.json
  --token-file run/watch-rpc-token --node http://127.0.0.1:9930 --node-token-file data/rpc-token
  --passphrase-file <0600 temp deleted on port accept> --sync-every 0`; no prover/auto flags;
  hot-wallet passphrase/prover env scrubbed; `logs/watch-rpc.log`), atomic snapshot/checkpoint
  writes, opt-out/identity-mismatch wipe (+ `/api/watch/disable` on mismatch), restore quiesce
  exclusion of watch-only rpc pids (`hotWalletPids`) and stop hooks in `killAll`, migration,
  `onDestroy`, restore quiesce/resume plus `watchWake`/`watchWipe`. Additive status/snapshot
  fields: `bonds_known`, `bonds_source`, `bond_cache_at`, `bond_cache_height`, `transfers`
  (≤100 sanitized rows, no addresses/txids), `rewards`; bond-derived figures (and the total) are
  withheld as Unavailable when the verified bond cache is absent. UI: `setWatch` uses the bridge
  in the app (unlock-first fresh-auth helper with relock, `reauth_required` retry once, browser
  fallback unchanged), honest `#watchScannerState` ready/not-ready text, `#watchLiveData` with
  bond provenance, unclaimed reward-account diagnostics and `#watchHistoryList` transaction
  history (all escaped, theme tokens). Tests: `WatchHelpersTest` (517 checks), `WatchScannerTest`
  (301 checks), Rust golden test, golden fixture; Java host total 1696 → **2338** at Phase 1 → **3080** after Phase 2 (WalletAlertsPolicyTest 453 + WalletAlertsDeliveryTest 433); docs/API.md
  66 route rows / 64 arms, bridge 32 methods (Phase 3 added POST /api/autostake/dismiss).
- **Live balances while locked — read-only full view key state machine, routes, snapshot cards and
  Android sealing class (additional scope; opt-in; scanner wired in Phase 1 above).** New pure-std
  `dashboard/src/viewwatch.rs` (50 unit tests) and routes `GET /api/watch/status`,
  `POST /api/watch/{enable,fallback,disable}` plus the additive `status.watch` object (settings
  `run/watch.json`, 0600; device snapshot interface `run/watch.snapshot.json`; the view key is
  never accepted through the HTTP API). Default off; enabling and changing the fallback interval
  (default 60 s, clamped 30–600 s) require fresh authentication and bind to the wallet identity;
  disabling is immediate, wipes the snapshot and records `secret_accessible:false`; identity
  mismatch fails closed. Official full view key capability only (`z0-wallet export-view-key
  --full`, watch-only wallet, no spending keys, no spending RPC, no public RPC fallback):
  exact spendable via nullifiers, immature, incoming deposits/mining rewards; incoming-only is
  an upper bound → Unavailable; bonds and staking claim rewards come from separately verified
  read-only sources or are marked unavailable; pending change/outgoing kept separate; reward
  counters are subsets, never added twice. One consistent snapshot across Overview
  (`#ovSnapshot`/`#ovSpendableExact`/`#ovTotalExact`/`#ovBalanceState`/`#ovIndicator`), Wallet
  (`#wSnapshot`, exact spendable/immature/bonded/total, pending change/out, bond count, deposits,
  mining/staking rewards, scan/node heights, `#wStatusText`, field provenance) and Rewards
  (`#rwSnapshot`); text + colour states **Green — Live**, **Yellow — Catching up or cached**,
  **Red — Failed or disconnected**; balance state Live/Stale/Unavailable/Cached; a fresh partial
  scan never turns stale totals green; spending-lock text `#spendLockState` and eye text
  `#eyeStateText` keep the eye closed while spending is locked/disconnected/unknown/backgrounded.
  Android `ViewVault.java`: AndroidKeyStore AES-256-GCM wrapping key alias `gabara_z0_watch_v1`,
  sealed `run/watch.sealed` (`w1:` nonce+ciphertext, atomic 0600 write), never exported/logged/
  notified (not in the `BackupZip` allowlist), `wipe()` on opt-out/identity change, `open()` fails
  closed on missing/corrupt/tampered/invalidated material; compile-checked. **Disclosed
  limitation at that point (resolved by Phase 1 above — the scanner is now wired):** the Android
  background scanner that would export/enrol the full view key through the Keystore-sealed vault,
  run the isolated watch-only `z0-wallet-rpc` and write `run/watch.snapshot.json` was not yet
  wired; without a built snapshot the dashboard reports Unavailable (red) "read-only scanner is
  not running (no full-view snapshot yet)". Screenshot/lock-screen state, Doze catch-up and the
  Keystore round-trip on Android remain device-unverified.
- **Private wallet alerts — policy, engine and Android delivery (Phase 2; opt-in).**
  `dashboard/src/alerts.rs` (38 unit tests) implements the private-by-default policy for ten
  kinds — `deposit`, `mining_mature`, `staking_mature`, `bond_confirmed`, `bond_failed`,
  `monitor_failed`, `mining_reward`, `staking_reward`, `autostake_proposal`, `monitor_recovered`
  (the bare aliases `mining_reward`/`staking_reward` now name the new "reward received" kinds;
  `*_mature` keeps the matured kinds) — and the detection/outbox state machine: ledger deltas
  between consecutive Live watch snapshots (deposit, rewards received, maturities; reorg/
  rollback guard; hashed opaque ids), autostake proposal/confirmed/failed watermarks, monitor
  interruption/recovery (red immediately, yellow after 600 s, once per episode), bounded outbox
  256 / history 200 / seen 512, per-category toggles, idempotent ack accounting, silent baseline
  on enable/corrupt state. `run/alerts.json` version 2 (0600, atomic, not backed up; corrupt
  file moved aside once to `run/alerts.json.corrupt`); routes `GET /api/alerts/status`,
  `POST /api/alerts/settings` (`notifications` still fresh-auth to enable; `categories` for the
  ten kind keys), `GET /api/alerts/outbox?after=N&limit=M` (runs the tick — which evaluates
  automatic staking first so a warranted 100 Z0 proposal is queued and alerted with no UI open —
  and returns `events:[{seq,id,kind,at,amount_z0}]`) and `POST /api/alerts/ack` (cursor,
  delivered seqs, permission/blocked report, duplicate count; idempotent); history in
  `/api/alerts/status` stays generic (never an amount). Android: `WalletAlertsPolicy.java`
  (pure Java; `WalletAlertsPolicyTest` 453 checks + `WalletAlertsDeliveryTest` 433 checks)
  parses the bounded outbox reply, dedupes by cursor + delivered-id set (≤256), applies the
  category toggles, keeps permission-denied events in-app only (never retro-posted), handles
  `more`/poster failure, drops a backlog older than the retained outbox window (`after <
  trimmed_below - 1` jumps the cursor to `seq`, old events are never replayed) and rewinds the
  cursor to the server's ack cursor after a server sequence reset (corruption recovery), exposes
  the generic public version and builds the integer/enum-only
  ack body; `WalletAlerts.java` keeps the `z0-wallet-alerts` channel (`IMPORTANCE_DEFAULT`,
  `VISIBILITY_SECRET`), adds `systemBlocked`/`canPost`/`permissionState`, posts every
  notification `VISIBILITY_SECRET` with a generic `setPublicVersion`, generic text while locked
  at post time, unlocked detail only while unlocked, and a PendingIntent to `DashboardActivity`
  with `EXTRA_OPEN_ALERTS`; `NodeService.java` runs the `z0-alerts` poller thread inside the
  foreground service (loopback cookie, CSRF-protected ack cached in memory with one 403 retry,
  bounded timeouts, 256 KiB reply cap, backoff 10/20/40/60 s with static log lines, SharedPreferences
  `z0_alerts` cursor/delivered ids/queued acks committed before acking, woken on service start,
  app resume, network return, restore resume, migration completion and dashboard spawn, paused
  by migration/restore, exits cleanly on Stop all services / destroy). `DashboardActivity.java`
  applies the notification-tap route only while unlocked (`#/settings/alerts` via
  `openTab('settings','alerts')`). UI: Settings → Alerts → Wallet Notifications keeps
  `#setAlerts`, `#alertsBlocked` (now with **Allow notifications** → `requestNotifications` and
  **Android settings** → `openSecuritySettings` buttons), the lock-screen privacy note and
  `#alertsHistory`, and adds ten per-category `aswitch` switches `#alertCat_<kind>` grouped
  Payments / Rewards / Automatic staking / Monitoring (the three legacy `.switch` toggles are
  untouched); `window.z0PermRefresh` also re-reads `/api/alerts/status`. **Disclosed limitation
  (device verification pending):** the pipeline is host-tested and compile-checked; lock-screen
  rendering, the Android 13+ POST_NOTIFICATIONS dialog, Doze catch-up, tap routing and the
  emulator `adb dumpsys notification` scenarios have not yet run on an emulator or device.
- **Storage Saver forecast verification contract view.** `forecast.rs` adds `contract_eval` /
  `ContractView` (`GET /api/storage/forecast`, also `status.storage_saver.forecast.contract`) with
  exact two-decimal decimal strings: `phase`, `measured_gb_day`, `logical_gb_day`, `eligibility`
  (`first_full + depth`), `remaining_blocks`, `days_to_eligibility`, `extra_gb`, `free_after_gb`,
  `model_label` ("projected"), `projected_mb_day`, `projected_30d_gb`, `reserve_warning`,
  `reclaim_warning`, `cutoff` (`tip − depth`), `unconditional_days_left` (always false),
  `assumes_reclaimed` (always false), `eligible_now`, `substituted_model_for_measurement`
  (always false). Measured physical allocated growth is kept separate from logical growth, actual
  reclamation, prune-log counters and conditional projections; the model is never substituted
  for a measurement; insufficient samples give null values and "Insufficient samples". Owner
  fixture regression: 6.63 GB/day fill trend, eligibility 73,161, from 57,793 → 15,368 blocks /
  5.34 days / 35.38 GB extra / 39.62 GB free; model 219.15 MB/day and 6.57 GB/30d; capped model
  104.00 MB/day and 3.12 GB/30d. The earlier 209 MiB/day model (= 219.15 MB/day), the pre-cap
  recalculation (≈ 196–211 MB/day) and the capped model (≈ 104 MB/day) are separate estimates;
  the fill trend is not a monthly forecast. UI `#saverForecastV2` on Storage/Pruning (`#fcPhase`,
  `#fcMeasured`, `#fcEligible`, `#fcRemaining`, `#fcDays`, `#fcExtra`, `#fcFreeAfter`, `#fcModel`,
  `#fcProjMb`, `#fcProj30`, `#fcReserveWarn`, `#fcReclaimWarn`, separate measured/logical/
  reclaimed/projection lines). `forecast.rs` 18 tests incl. 4 new contract tests
  (`contract_fill_and_boundaries`, `contract_profiles_and_specials`,
  `contract_models_are_not_measurements`, `contract_json_has_all_fields`). Physical reclamation
  is verified only by the existing Linux hole-punch tests; on-device physical measurement on
  Android remains unverified.
- **Acceptance harness (test-only) and verification for the additional scope.**
  `tests/acceptance/acc_adapter.rs` includes the production `autobond`/`viewwatch`/`alerts`/
  `forecast` modules via `#[path]` unchanged and drives a synthetic offline chain/ledger over the
  owner's release-checks package; `tests/acceptance/acc_selftest.rs` drives all **62
  approval-mode cases** headlessly, writes `tests/acceptance/acc_selftest_out.json` and compares
  api/runtime values with the comparator contract via `--oracle`. The real-UI side is
  `tests/acceptance/acceptance.js` (injected by `tests/ui/fixture_server.rs` only when it is
  started with `ACC_MODE=1` and the page is opened with `?acceptance=1`; test-only `/__acc/*`
  routes and `/acceptance.js` are absent otherwise), driven by
  `tests/acceptance/run_acceptance.sh` / `run_acceptance.ps1` in headless Chrome: it operates the
  real production UI controls for the 62 cases, reads UI values from the visible DOM, records
  real API JSON and adapter runtime facts, and writes per-case `api.json`/`ui.txt`/`runtime.json`
  plus `observations.json` and `acceptance-report.json` under the evidence directory (default
  `tests/acceptance/out/`); `ACC_CHECK_PY` optionally runs the owner's `check.py --mode approval
  check` inside WSL. Documented in the new `tests/acceptance/README.md` (build with
  `rustc --edition 2021`, `check.py --mode approval`, evidence format, synthetic-chain nature,
  test-only and never in the APK). Adapter core verified with 0 mismatches at API/runtime level;
  the verified real-UI acceptance run result, evidence path, and the final release commit/APK
  hash are recorded in the [v3.2.0 release notes](docs/RELEASE_NOTES-v3.2.0.md) (no claims here). Counts on the working
  tree: dashboard Rust **359 passed / 0 failed** at completion (299 at Phase 1; 12 new route tests; `cargo build --release`
  OK), Java host tests (1696 at the Rust stage; **3080 passed / 0 failed** after Phase 1 and
  Phase 2, incl. `WalletAlertsPolicyTest` 453 and `WalletAlertsDeliveryTest` 433),
  `api_smoke` 392/0, app Java compile clean, 666-step UI self-test unchanged at 666/666/0 (no new
  steps for the additional-scope cards; new cards are styled via the five-theme tokens, no
  screenshots captured yet), hardening contract **2015** checks passed at completion (1566 when the release-prep draft entry was written; route pins updated to 64
  rows / 60 arms). Docs updated in this scope: `README.md`,
  `CHANGELOG.md`, `docs/RELEASE_NOTES-v3.2.0.md`, `docs/USER_GUIDE.md`,
  `docs/FEATURE_INVENTORY.md`, `docs/SECURITY.md`, `docs/RECOVERY.md`, `docs/INSTALLATION.md`,
  `docs/TROUBLESHOOTING.md`, `docs/PRUNING.md`, `docs/BUILD_GUIDE.md`, `tests/ui/README.md` and
  the new `tests/acceptance/README.md` (`docs/API.md` and `docs/ARCHITECTURE.md` were updated
  with the backend wiring).
- **Release preparation, deterministic checkouts and GitHub front page (local).** Version bumped to **3.2.0 (versionCode 36)** — coordinated with the owner-approved private v3.1.1 hotfix (versionCode 35) so a hotfixed tablet can later upgrade normally; manifest, fixture status, selftest/docs/hardening pins updated. New `.gitattributes`: `* text=auto eol=lf` with binaries never converted and the network manifest/legacy list, `app/assets/network/**`, build/test scripts and patches pinned to LF; the two CRLF-stored files (`app/AndroidManifest.xml`, `native/z0-Wallet/examples/e2e_live.rs`) were renormalized. Clean Windows default (`autocrlf=true`), Windows LF and Linux checkouts now produce byte-identical `app/assets/network-manifest.txt` (`82fe9269…73d3`), `network-legacy.txt`, `scripts/build_android.sh`, `AndroidManifest.xml` and `README.md` (evidence `LF_CHECKOUT_VERIFICATION.md`); checksum verification unchanged; 13 hardening pins added (hardening 1553 → 1566). README front page prepared for v3.2.0 while the public download then still pointed at the published stable v3.1.0 (banner-v3.2.0.png, five-theme gallery + phone/tablet shots, refreshed Appearance picker, recovery banner/review and filling-phase Storage Saver screenshots, all fixture-server synthetic data and metadata-clean; donation details and "Made by Gabara" unchanged; `tests/ui/capture_v320.ps1` with fixture identity gate on the assigned port range). Guided-recovery Review: the "Current backup" status text is now itself a keyboard-reachable button opening the Export app backup dialog (live tablet finding: taps on the status text beside the small button did nothing); selftest assertion strengthened, 666/666 on the identity-verified fixture (port 18143 / DevTools 9343).

- **Guided recovery for a vote journal made on another device (native helper + dashboard +
  Android bridge + UI).**
  - Native (`patches/android-journal-safety.patch`, 1049 → 3723 lines, sha256 `c70318c2…515c`;
    still the eighth of ten patches): new `z0-wallet vote-journal-status` read-only probe (typed
    status precedence; a confirmed device-binding mismatch only for a clean, structurally valid
    journal of the confirmed chain whose header names another host; SHA3-256 `digest`; no host
    hash, installation id, chain id or path emitted; `writer_locked` probe) and
    `z0-wallet vote-journal-migrate` history-preserving helper (reviewed-bytes digest binding;
    archive original bytes as `<journal>.old`, exclusive create, never overwritten; fresh
    installation id and this device's host; same floor and records through the shared journal
    serializer; wallet/voter identity derived from the staking keystore or voter key and the old
    installation; counted-link continuity against the node; recovery + journal locks; resumable
    state machine; idempotent `already_migrated`; refusals `not_host_mismatch`, `missing`,
    `damaged`, `wrong_format`, `wrong_chain`, `inconsistent_history`, `untagged_history`,
    `target_below_floor`, `identity_unavailable`, `identity_mismatch`, `stale_history`,
    `pre_existing_archive`, `writer_locked`, `writer_running`, `state_changed`,
    `confirmation_required`, `wallet_upgrade_required`, `node_unavailable`, `chain_mismatch`,
    `node_not_synced`, `io`). Unit tests 14 and process tests 3 with synthetic keys only; the
    native ten-patch list passes (281 tests).
  - Dashboard: `vote_journal` module (probe runner with 2 s timeout and whitelisted output,
    expected-chain resolution, 10 s probe cache, helper argv/stdout handling, backup-manifest
    SHA-256 matching, daemon_progress parser); `/api/status` adds `wallet.vote_journal`,
    `voter.vote_journal` (`recoverable`, `recovery_phase`, `recovery_at`), `wallet.update_pending`,
    `wallet.daemon_progress`, `wallet.recovery_at`, `wallet.balance_fresh_after_recovery`,
    `signing_eligibility`, `finality.params`, `backup.last`; new session+CSRF routes
    `POST /api/wallet/vote-journal/{status,prepare,recover}` (fresh-auth re-check under the state
    lock, single-flight `recovering`, staking daemon stopped for the wallet path, passphrase only
    in the child environment).
  - Android: pure-Java `VoteJournalRecovery` policy (typed-status-only detection, digest choice
    including the resume variant, pre/post-prompt blockers, redacted details, exact copy);
    `DashboardActivity.recoverVoteJournal` / `preflightVoteJournal` with Keyguard
    `REQ_RECOVERY_CRED`; `NodeService.quiesceForVoterRecovery` (stops only `z0d` and `z0-voter`);
    `BackupZip`/`BackupManager` write `run/backup.last.json` (`v:1`, `at`, `files`, `bytes`,
    per-file SHA-256 manifest) after a successful export — the verified-current-backup gate.
  - UI: typed-status banners on Wallet and Staking & Voting with the exact copy ("Automatic
    attestations stopped" / "This wallet's voting history belongs to another device. Confirm the
    previous signer has stopped before reviewing recovery." / Review recovery / View redacted
    details / Cancel), redacted-details modal, Review recovery modal (checkbox requiring the
    previous signer stopped and automatic restart mechanisms retired, preflight, verified-backup
    row + Export app backup, what changes / does not change, no reward promise), cached balance
    until the first scan after recovery, post-recovery card with independent bond / spending
    lock / node / voter / daemon health / signing-eligibility lines, safe blocked-code messages
    (no paths, no raw helper text, no manual rename advice). Selftest 547 → 593 steps (+46
    recovery steps), 593/593.
  - Tests: dashboard Rust 159 passed (Windows) / 171 passed (Linux, including unix stub tests);
    Java 1351 checks (VoteJournalRecoveryTest 276) 0 failed; app `javac` compile-check clean;
    hardening contract 1472 passed 0 failed; `api_smoke` 392 passed 0 failed.
- **Truthful Storage Saver retention phase and forecast.** New `dashboard/src/forecast.rs` model
  derives the phase (Saver enabled / Filling retention window / Eligible for pruning / Reclaiming
  space / Steady growth measured / Paused or blocked / Insufficient data; network finality shown
  separately; a 0 B prune report while filling is normal) from the running z0d policy, an
  incremental in-memory store index (one full walk at start, incremental every 60 s — `status`
  no longer walks the store), tip/finalized/reorg base, the compiled checkpoint (claimed only for
  the bundled core version), measured growth and free space against the configured stop reserve.
  New status fields (`storage.forecast`, phase/headline/summary, scan/prune/reorg/checkpoint/
  post-fill, `chain_allocated_growth_*`, `blocks_per_day_measured`) are additive; legacy fields
  kept. Estimated time to the stop reserve replaces the linear lifespan headline; post-fill
  rates come only from a measured post-fill window, otherwise the projection is labelled and the
  old constant-rate figure appears only as a labelled scenario. App-wide vs chain-only figures
  and allocation difference / prune-reported bytes / one-time cache compaction stay separate and
  are never added together. Android `StoragePolicy.estimateSince` + `NodeService` pass exact
  available/reserve bytes, physical rate quartiles and the post-fill marker `run/storage.fill-since`.
  UI: one readable summary + expandable details per Storage Saver surface, duplicated retention
  explanations removed, reserve/prune warnings kept visible, overview/Node/Settings cards
  updated. Regression fixture with the owner's device numbers (tip 57,793, depth 20,160, first
  full-proof 53,001, free 75.0 GB, reserve 5.37 GB, 6.63 GB/day over 355 min, checkpoint 56,400 →
  cutoff 37,633, eligible at tip 73,161 = 15,368 blocks ≈ 5.34 d, fill ≈ +35.4 GB, ≈ 39.6 GB
  free) is a test input only; boundary tips 73,160 / 73,161 tested. Further savings work stays
  separate; retention/validation rules unchanged. Tests: dashboard Rust 175 passed; Java 1376
  checks (StoragePolicyTest 88) 0 failed; UI selftest 624/624 (+31 storage steps); hardening
  1472/0; `api_smoke` 392/0.
- **CI failures of the published v3.1.0 run 53064541189 fixed (test-only defects, no assertion
  weakened).** (1) Hardening contract, 65 failures on the Ubuntu runner: `grep -q` closed its
  pipe at the first match, the producer died with SIGPIPE and `set -o pipefail` reported the
  pipeline failed for large method bodies; the harness now uses pipe-draining matchers
  (`match_f`/`match_e`/`match_g`: `grep -c` reading to EOF), a pure-bash `line_of` and awk loops
  that read to EOF while printing the same lines. Verified on Windows Git Bash and Linux Docker
  (mawk): 1472 passed, 0 failed on both (was 1381/91 on Linux before the fix). (2) Native pruning
  test `a_store_that_cannot_punch_holes_is_not_rewritten` (`android-v3-storage-tests.patch`,
  unix-only): expected 12 records but the test's own depth 4 at tip 12 gives cutoff
  `tip − depth = 8`; the two expectations are corrected to 8 with a comment (patch 621 → 624
  lines, sha256 `58a34cd2…ccd2`, BUILD_GUIDE refreshed); production pruning code unchanged. All
  ten patches re-apply cleanly to v3.0.2 and the prune target passes on Linux (see the v3.2.0
  release notes).
- **Five themes: Original Dark, Original Light, Eclipse, Nineveh, Kyoto (Theme Kit integration).**
  Settings → Appearance → Theme offers the two original designs (unchanged, Dark default) plus
  the three illustrated themes from the Gabara Z0 Theme Kit: Eclipse (dark nebula with the large
  realistic eye in the overview hero), Nineveh (sunset walls and palms) and Kyoto (paper, red
  sun, pines). Previews and theme artwork are drawn locally in the page (no external assets,
  fonts, network requests, storage or timers; preview data stays in the app). Selection is
  immediate, persists in the existing `z0ui` preferences cookie across restarts/upgrades, an
  unknown value falls back to Dark, and the top-bar toggle still alternates the original
  Dark/Light base designs. `?theme=` accepts the custom themes in memory only. Eclipse uses the
  kit eye renderer at a sharper scale for the large hero (`canvas.gz-real-eye`) with a
  scale-keyed pigment cache and a per-host instance guard, a contained classic-eye SVG/canvas
  fallback, and the existing confirmed-unlocked state mapping: decorative only, opens only for a
  confirmed unlocked spending session, closes for spending lock, attestation-only mode, unknown
  state, disconnect and backgrounding, waits for fresh status on return, respects reduced
  motion/low-power settings and has no idle animation; dark, light, Nineveh and Kyoto keep the
  original small status eye (`gabara-wallet-eye.js` untouched). Fixes against the kit review:
  removed the `.hero::after` rule that conflicted with the hardening contract; mobile
  `.gz-real-eye` `inset:auto` (eye sized ~272×155 instead of ~109×62 at 390 px); Nineveh status
  colours overridden (`--blue #8cc0ff`, `--red #ff9a9a`, `--violet #c0adff`, `--emerald #3fe0aa`)
  and Kyoto `--dim`/`--violet` adjusted so all probed text/chip/button pairs meet WCAG AA
  (worst probed per theme: dark 4.90, light 4.51, eclipse 4.70, nineveh 5.67, kyoto 4.63);
  recovery banner `.vj-also` readable in Light/Kyoto; Nineveh/Kyoto 55 px ring is round
  (`border-radius:50%`); Appearance/Layout wording updated to five themes and toggle-button
  semantics; the three custom themes render the v3.2.0 recovery banner/modals and Storage Saver
  panel without overflow. UI selftest 624 → 666 steps (+42 theme/eye/contrast/a11y steps; 666/666,
  tracked report regenerated); hardening contract 1472 → 1553 passed (+81 theme pins), 0 failed on
  Windows and Linux (mawk). Docs: USER_GUIDE (five themes, eye sizes, reduced motion),
  FEATURE_INVENTORY, ARCHITECTURE, tests/ui/README. Known exclusions: hover tints on
  `--surface-3` for status chips in base Dark/Light (unchanged by design) and Eclipse do not
  occur in the UI and were not altered; real Android WebView rendering remains device acceptance.
- **Embedded core updated to official Z0 v3.0.2 (upstream commit
  `634501b2083c47bebe2b03067f4345696a4d50fe`).** `native/z0` replaced with the verified v3.0.2
  source (51 files changed over v3.0.1, including the compiled checkpoint `main.bin` to 56,400
  ids; checkpoints are a superset of v3.0.1's, so v3.0.1 restart data is reused without a
  replay). All ten Android patches and `miner-parent-watch` re-checked on v3.0.2 and apply
  unchanged; the extended journal-safety patch applies byte-identically. Pins: `Z0D_GIT_DESCRIBE`
  `g634501b`, default core `3.0.2 (g634501b)`, `AssetSync.CORE_VERSION "3.0.2"` / `CORE_BUILD
  "634501b"`, `config/installed-releases.json` z0 → `v3.0.2`, dashboard
  `MAIN_COMPILED_CHECKPOINT` 56,400. App network bundle unchanged (114 files byte-identical to
  the v3.0.2 release `network/`; three archive metadata files are not read by `z0d`). `z0-Miner`
  stays pinned `v1.0.0`; `z0-Wallet` v3.0.2 is desktop GUI-only and is reported for review
  without changing the v3.0.1 inventory pin. Interim ARM64 build from v3.0.2 + ten-patch stack
  passed (nine binaries, privacy guard clean).
- **Docs:** `patches/android-journal-safety.md` (section 5 guided recovery + deviations),
  `docs/BUILD_GUIDE.md` patch table/notes, `docs/RECOVERY.md` section 5c, `docs/API.md` routes
  and bridge rows, `docs/FEATURE_INVENTORY.md` / `tests/ui/README.md` selftest counts.

## [3.1.0] — 2027-01-01 (published)

- **v3.1.0 published (2027-01-01):** production-signed `GabaraZ0Node-v3.1.0-release.apk`
  (versionCode 34, same production key as v3.0.3, certificate SHA-256
  `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`), published as the GitHub
  `v3.1.0` release (Latest) with `.sha256` sidecar, `GabaraZ0Node-v3.1.0-source.zip` and
  `SHA256SUMS`; the v3.0.3 in-app updater selects it; README, release notes and this changelog
  updated to the published wording.

- **F024 re-assessment and Linux runtime verification of F119–F126 (evidence, tests and wording;
  no behaviour change):**
  - **F024 stays Partially fixed** (`wp2/F024_REASSESSMENT_2027-01-01.md`): shipped 3.0.0–3.0.3
    wrote `run/install.json` once (`fresh:true` + the 3.x version) and never rewrote it on update,
    so a hit fresh install is proven fresh at 3.1.0 and keeps its config (`KEEP`); the
    legacy-stock `data/z0d.json` + `run/saver.auto.json` v1 stay until the owner explicitly picks
    a profile. No complete or durable discriminator exists in data 3.0.x wrote (the only trace,
    `migration-v3.json` `config_action:"LEGACY_STOCK"` at the hit update itself, is overwritten by
    a later 3.0.x update and by the 3.1.0 migration), so F024 cannot become Fixed without
    overriding an existing setting or adding a new behaviour. Corrected stale wording only:
    `AssetSync.java` Javadoc, `BackupManager.java` comment, `docs/PRUNING.md`,
    `docs/MIGRATION_V3.md` ("no complete or durable persisted evidence", transient marker note).
    New regression tests: dashboard
    `saver_tests::f024_hit_install_v1_saver_state_keeps_legacy_stock_until_owner_chooses_profile`
    (the exact 3.0.x hit files: `data/z0d.json` byte-identical, no restart, v1 saver record not
    rewritten, view Disabled (stock-legacy); the owner's one-day choice applies with one restart)
    and `AssetSyncTest` +5 checks (later-3.0.x marker `KEEP`, restore nuances, carried hit
    backup) → 126 checks. Dashboard Rust 131 on Windows / 135 on Linux.
  - **Linux runtime verification of F119–F126** (`wp2/LINUX_F119_F126_VERIFICATION.md`): the
    ten-patch native stack was built and tested on Linux (WSL2 Ubuntu → Docker `rust:1.96`,
    x86_64 Debian bookworm, clean LF copy of the source): `run_native_tests.sh` **272 passed, 0
    failed** (z0-wallet lib 207, os_lock 13 (all, incl. the `cfg(unix)`
    `locking_does_not_need_a_writable_directory`), rpc_refresh_save 2, stake_history 14,
    stake_journal 9, stake_signer 12, vote_duty 8, z0d 7) — real-process concurrent locking and
    journal protection verified. The dashboard Rust suite also passed on Linux (135, incl. the 4
    `cfg(unix)` wallet tests). F119–F126 reclassified Fixed (register: Fixed 147 · Partially
    fixed 1 (F024) · Unverified 0 · Deferred 0 · Remaining 0). The GitHub CI
    `wallet-lock-tests` job itself has still not run on a runner; Android arm64 runtime remains
    an acceptance-plan item.
  - Counts updated: Java 1075 (AssetSync 126), dashboard Rust 131 Windows / 135 Linux, hardening
    1472.
  - **Prover reproducibility root cause** (`wp2/PROVER_REPRO_FINDINGS.md`): `pa2-prover` /
    `sa2-prover` are checkout-path dependent, not run-to-run random — the standalone `pqzk`
    workspaces use path dependencies outside the workspace directory, which Cargo hashes by
    absolute path into the crate disambiguator (`-C metadata`), perturbing symbol hashes and
    code layout; same-path clean rebuilds produce byte-identical binaries (the APK file differs
    only in build-time ZIP timestamps of `classes.dex`/`META-INF/*`; all entries are identical).
    The `docs/BUILD_GUIDE.md`
    reproducible-build note records the measured behaviour and the canonical-path rule.

- **Eclipse wallet eye (visual refinement; replacement of the circular wallet eye only):**
  - `dashboard/src/gabara-wallet-eye.js` now draws the supplied **Eclipse eye** locally on a
    2D Canvas (`makeEye`, procedural pigment/lashes cached across navigation) inside the same
    wallet badge slot on Overview and Wallet; the earlier SVG indicator is kept as `mountClassic`
    and used automatically when Canvas is unavailable. The `mount(host)` / `setState(state,
    animate)` / `destroy()` contract, the separate screen-reader label (`role="status"`) and the
    confirmed spending-state mapping in `ui.js` are unchanged: the eye opens only when
    `/api/status` confirms `wallet.unlocked === true` for a full local wallet, and stays closed
    for locked, attestation-only (restricted staking), unknown, disconnected and hidden states
    (including after a failed unlock and until the refreshed status returns from the background).
  - No continuous animation: a transition renders frames only while it runs (about 0.38 s
    opening, 0.26 s closing) and snaps without `requestAnimationFrame` for reduced motion, the
    Performance → Reduce animations setting and non lock/unlock states. The eye is not clickable
    and has no wallet access. Dark and Light themes, all layouts and colours are unchanged; only
    the old ring/conic-gradient badge and black disc CSS were replaced (`ui.css` `.hero-ring`
    rules). No new themes, buttons, permissions, assets or services.
  - `tests/ui/selftest.js` eye checks now inspect rendered canvas pixels (open iris, closed lids;
    the probe reports a mid-transition frame as "transition") and the new badge geometry; the
    state-mapping, rapid-change, idle-rAF, return-from-background, reduced-motion and teardown
    steps are kept. The tracked self-test report is regenerated (547/547).
  - Published screenshots regenerated with the Eclipse eye (`tests/ui/capture_v310.ps1`), and
    `docs/images/gabara/wallet-eye.gif` is replaced by a new animated demonstration of the
    Eclipse eye produced from the real component (`tests/ui/capture_eye_gif.ps1`). Eye docs
    updated (`docs/USER_GUIDE.md`, `docs/RELEASE_NOTES-v3.1.0.md`).

- **GitHub presentation refresh (README, banner, screenshots):**
  - **README.md** merged with the supplied front-page redesign: banner
    `docs/images/gabara/gabara-android.png`, the then-latest published release (v3.0.3) as the
    download and an accurate **v3.1.0 · Release candidate** block at that time, later replaced
    by the published v3.1.0 block (see the publication entry above; versionCode 34, embedded
    core Z0 v3.0.1 `db20455` + ten client-side patches + `miner-parent-watch`, asset
    `GabaraZ0Node-v3.1.0-release.apk`), sections
    for the full node, wallet management, staking and automatic attestations, voting and
    rewards, restricted signing while spending is locked, CPU pool mining, Gabara Storage Saver
    (projected 96–97 % labelled as a projection plus the measured note, anchor
    `docs/PRUNING.md#measured-results-and-projections`), background services and watchdog,
    in-app updates, security and privacy protections, backup and recovery, known limitations,
    the full document index, build/contribute, the unchanged donation address
    (`z01zrpa7…ld2cfc`, byte-identical to `DONATION_ADDR` in `dashboard/src/ui.js`) and
    "Made by Gabara". Valuable WP5 details are kept: verification/test summary, privacy-scan
    counts, repository layout and the full disclaimer. Counts reconciled (final, including the
    eye and F024 re-assessment additions below): Java 367 + 63 + 126 + 102 + 97 + 204 + 30 + 41
    + 45 = 1075 checks, hardening 1472, dashboard Rust 131 Windows (135 on Linux incl. the 4
    unix-only tests; Linux run verified 2027-01-01), updater 13, API smoke 392,
    update-simulation 97, UI
    self-test 547/547, update_android 217, update-health 20, v2.2.0 compatibility 44, native
    10-patch stack + miner parent-watch patch, privacy scan 93/0 default and 108/0 with the
    term list.
  - **Screenshots:** new `tests/ui/capture_v310.ps1` (CDP + headless Chrome, rc11 pattern,
    `state/saver/extra query/tab/sub/theme/wait/prep` fields, full-page and element clips)
    regenerates 33 v3.1.0 fixture screens into the git-ignored `screenshots\v3.1.0\` (Overview,
    Wallet, Staking & Voting, Rewards, Mining, Node & Storage, Storage Saver, System Resources,
    Services, Device, Settings, security controls, Updates, phone/tablet layouts, dark and light
    themes). `-PublishDir docs\images\gabara` refreshes the curated published set: new
    `overview.png`, `wallet.png`, `rewards.png`, `mining.png`, `node-storage.png`, `security.png`,
    `updates.png`; regenerated `staking-voting.png`, `phone-storage.png`,
    `settings-appearance.png`, `storage-saver.png`, `system-resources.png`,
    `system-services.png`, `tablet-device.png` and `attestations.webp` (canvas
    `toDataURL('image/webp')`); the supplied banner is kept with its Inkscape `tEXt` chunk
    stripped and `wallet-eye.gif` was kept unchanged at that stage (later replaced by the
    Eclipse-eye demonstration, see the entry above). The regenerated captures use synthetic
    fixture data only and the PNG/WebP files carry no descriptive metadata. README image tables
    updated (Wallet, Rewards, Mining, Node &
    Storage, Storage Saver, Services, Security, Updates, phone/tablet, light theme); README
    candidate "App screens" note, `tests/ui/README.md` and `docs/BUILD_GUIDE.md` updated.
  - **Docs link checker:** new `tests/host/check_docs_links.sh` (Perl core) checks every
    relative link, image and `#anchor` in README.md and docs/*.md (plus optional extra files)
    against the files and GitHub heading slugs; current run: 22 files, 200 relative
    targets, 14 anchors, **0 broken**.

- **v3.1.0 remediation (published 2027-01-01; production-signed with the same production key as v3.0.3):**
  - **Phase 1 remediation (2027-01-01, audit follow-up): F090 miner parent-process watch.**
    New `patches/miner-parent-watch.patch` (763 lines, sha256
    `61663f19dd98ddd4d9b2951dca737bab2bdaa82347aef856b8608b3c44def80f`; companion
    `patches/miner-parent-watch.md`) for `native/z0-Miner` (upstream z0-Miner v1.0.0, applied
    by `scripts/build_android.sh`; client-side, no consensus change): with
    `Z0_MINER_PARENT_WATCH=1` (set by `NodeService.spawn` for `z0-miner` only; argv unchanged)
    the miner records its parent pid at startup, stops at once if already re-parented (ppid
    0/1), and a dedicated 1 s `getppid()` thread calls `std::process::exit(0)` after logging
    `parent process exited; miner stopping` when the app process dies (crash / OOM) — a crashed
    service can no longer leave `z0-miner` hashing unsupervised. A `#[cfg(windows)]` host
    implementation (Toolhelp32 parent snapshot + `OpenProcess`/`WaitForSingleObject(0)` handle
    wait; kernel32 via `extern "system"`, not compiled into the Android binary) lets the same
    semantics run on a Windows host; without the variable the miner is unchanged. Tests in
    the patched crate: 7 `parent_watch` unit tests (incl. the Windows parent-handle test) and
    5 integration tests on Windows (incl. the real runtime tests that force-kill a helper
    supervisor process and assert the real miner exits within 5 s with the watch enabled and
    keeps running without it; the Unix `sh`-stub clean-exit test is Unix-only and was not run
    on this Windows host); the patched copy builds for the host and cross-compiles for
    `aarch64-linux-android` (CPU-only, locked, privacy remaps). NOTICE, BUILD_GUIDE,
    ARCHITECTURE, TROUBLESHOOTING, USER_GUIDE, COMPATIBILITY_MATRIX and MIGRATION_V3 updated.
  - **Phase 1 extension / Phase 1B reconciliation remediation (2027-01-01):**
    F073/F128: new cross-platform dashboard test
    `daemon_start_window_refuses_rpc_cmd_and_unlock_without_a_child` (RPC, CLI commands and
    unlock are refused with "staking daemon is starting" while the start-window flag is set;
    the shell-stub in-flight cancellation test stays `cfg(unix)`); F130: the dashboard
    `stop_rpc_waits_for_refresh_answer_before_sigterm` test now runs on Windows (long-running
    `ping` child instead of Unix `sleep`), and `tests/host/run_native_tests.sh` runs the
    `rpc_refresh_save` target of `patches/upstream-wallet-rpc-flush-save.patch` (2 tests pass
    on Windows); dashboard Rust 128 → **130** on Windows (134 on unix expected, 4 `cfg(unix)`
    tests not run here). Hardening contract 1360 → **1454** (+94 since the WP4 matrix: the
    F090 parent-watch/Windows/runtime checks and the Phase 1B gap pins G1–G11: USER_GUIDE
    45 °C clamp sentence, `exportState` on a worker thread, `restoreActivateInFlight`
    double-tap guard, machine-id and hostless-journal wording, tracked 547-step selftest
    report row + JSON consistency, `EXTRA_IS_SENSITIVE` / 45 s clipboard timer, kernel-lock
    patch pins, API.md 400 rule). Documentation: `tests/ui/README.md` checked-in self-test
    row now names the 547-step v3.1.0 report (stale 527/478 "checked-in" claims fixed, history
    kept in past tense); `docs/PRUNING.md` statements-cache projection note (196–211 MB/day
    without the cap → 96.6–97.2 %; ≈ 98.4 % once the 256 MiB cap binds; 96–97 % kept as the
    conservative headline); release-notes privacy wording (108/1 matrix incl. the git-ignored
    exe/pdb artefact; clean tree 108/0) and precise seven-day vs fresh-install one-day default
    wording; `docs/DATABASE_RECOVERY.md` retired "hardening patch" name replaced by the
    current patch names and the v3.1.0 test suites (see the Phase 1 extension section of
    PHASE1A-notes.txt).
  - **F024 reassessment (Phase 1):** the residual claim that an already-hit fresh 3.0.x install
    cannot be proven fresh was wrong: 3.0.0–3.0.3 wrote `run/install.json` once
    (`{"fresh":true,"version":"3.0.x (NN)"}`) and never rewrote it on update, so the 3.1.0
    migration still proves the fresh origin (`origin:"fresh"`, `configAction` KEEP) and leaves
    the legacy-stock `data/z0d.json` that 3.0.1–3.0.3 created untouched. No safe discriminator
    exists to auto-replace that config (the same keys + `run/saver.auto.json` v1 state can come
    from an owner hand-edit on a fresh 3.0.x install), so F024 stays Partially fixed until the
    owner picks a profile. PRUNING.md / MIGRATION_V3.md corrected; `AssetSyncTest`
    `testF024HitInstallReassessment` +15 checks (106 → 121).
  - Storage Saver storage-key ownership: `run/saver.auto.json` v2 records a `fingerprint` of the
    storage keys Storage Saver wrote and a one-shot `claim` for an explicit confirmed ON / profile
    choice; a `data/z0d.json` edited outside Storage Saver (archive, custom depth/cache, hand
    edit) is never rewritten or restarted for; OFF on a custom configuration reports Disabled
    (custom) and keeps the file unchanged; restart requests are paused while `run/manager.state`
    reports `replay_active`; `/api/status` `storage_saver` gains `custom_policy` and
    `saver_managed`.
  - Wallet auto-lock: only user actions (unlock, fresh auth, signing/address CLI and RPC
    actions, job finalize of those jobs, daemon start/stop) extend the idle timer; read-only
    polling and automatic/read-only CLI jobs (bonds, rewards, balance, ...) do not.
  - Wallet sync status: `sync.error_active`, `sync.error_age_secs` and `sync.node_catching_up`;
    a sync error kept while locked is shown as history with its age; "Wallet synced" only after a
    successful scan in this session ("Checking sync…" before); the balance-lag stale rule uses
    the freshest wallet height and is suppressed while the node is catching up.
  - Honest refresh outcomes: `ensureWallet`/`ensureBonds` return `{ok, skipped, error}`; Refresh
    balances toasts only on a real success; the completion card no longer claims balances (or
    bonds) were refreshed when the refresh was skipped; a server-confirmed lock clears the live
    client cache and labels the snapshot as cached.
  - Busy window and daemon start: create / create-watch / restore reserve the busy slot
    atomically; the staking-daemon start window rejects rpc/cmd/unlock, a Stop cancels an
    in-flight start, the finalize restart order is daemon (start-up save) before
    `z0-wallet-rpc`; passphrase copies are wiped (`SecretBytes`).
  - Seventh patch `patches/upstream-wallet-rpc-flush-save.patch`: an explicit `refresh` RPC saves
    the wallet file unconditionally; `stop_rpc` waits for that answer before stopping the server.
  - Consolidation preview/fresh-auth and dry-run bridge: the dashboard wallet bridge derives a
    job's preview mode only from the `--dry-run` flag it hands to `z0-wallet` (send, stake,
    unstake, consolidate), refuses `dry_run: true` on every command without a CLI preview mode
    (withdraw, claim-rewards, recover-bonds, voter-*, backup, …, and every other command:
    create, create-watch, restore, voter-code and staking-daemon included) at the very top of
    `cmd()`, before any job, daemon start or temporary file is created, instead of running it
    for real marked as a preview, and requires fresh authentication for the CLI `consolidate`
    like the RPC method.
  - Side-effect-free previews (`patches/upstream-wallet-dry-run-safety.patch` extended): every
    `--dry-run` path is read-only on disk — send/send_many skip their wallet saves and load the
    address book read-only, `consolidate` skips its pre-save, `stake`/`unstake` use
    `refresh_bonds_preview` (no keystore prune) and skip recovery/claim-key top-up/save, and
    `stake --dry-run` without an amount now previews the queue instead of running it. (A wallet
    file from before v3 is still upgraded once to the current format on its first open, as by
    any other command; after that previews never write the wallet.)
  - Unfinished stake queue: `z0-wallet stake` gains `--resume`, `--reconcile-existing` and
    `--resume-existing` (`recover-bonds` gains `--reconcile-existing`); a new `--amount` or
    single `--denomination` is refused while the queue is non-empty unless `--resume` is passed
    (preview and real); a resume whose queued entry matches a live bond already in the wallet
    (a stale queue left by an older build that recovered the bond) is refused unless
    `--reconcile-existing` (drop the stale entry, one per existing bond, then resume the rest)
    or `--resume-existing` (create the queued bond anyway) is passed, in preview and for real;
    `bonds` and `stake` print the `pending stake queue:` line; `recover-bonds` /
    `find_bonds_elsewhere` drop one queued entry per newly recovered registry bond of the same
    denomination (`recover_bonds_reconciling_queue`, saved with the recovery). UI: **Unfinished
    stake** banner in My Bonds and the Stake Z0 dialog, **Resume pending stake (dry run
    preview)** button after a refused preview, resume preview/confirm flow (`resume: true`) with
    in-flight button lock and a preview generation guard; an ambiguous resume offers **Drop
    stale queued entries (existing bonds kept)** and **Create the queued bond(s) anyway**;
    `parseBonds` marks a valid bond list (including a valid empty `no bonds` list) so the
    banner clears when the queue is emptied. Tests: 10 new CLI regression tests in
    `tests/stake_dry_run.rs` (19 total: file hashes, no submit RPC, queue refusal/resume/
    recovery, single-denomination refusal, the resolution flags, unstake keystore, send_many,
    legacy address book, `bonds` queue line, synthetic `getunbond`/configurable registry fake
    node), 2 new `stake.rs` + 1 `address_book.rs` unit tests, 6 cross-platform + 2 `cfg(unix)`
    dashboard Rust tests (73 on the Windows host, 78 on unix), 20 new UI self-test steps (353
    total).
  - Android file locks (`patches/android-lock-fallbacks.patch` rewritten): `os_lock` now takes
    the kernel `flock(2)` lock on the opened file descriptor on unix (Android and Linux; one
    audited `#[allow(unsafe_code)]` module, crate lint `forbid` → `deny`) and keeps the std file
    lock elsewhere; the `<file>.owner` sidecar (pid file, `/proc` liveness check, path-keyed
    name, Drop-only release, ignored write errors) is removed. Locks are atomic, inode-based
    (hard links share them) and released by the kernel on close, crash, SIGKILL or SIGTERM; a
    failed journal open releases the lock, so the staking daemon can move a zero-length or
    damaged journal aside and restart in the same process; unlocking by a non-holder is a
    no-op; a lock error is returned, never reported as acquired. `scripts/update_android.sh`
    health check now requires a single `z0-voter` pid and `data/voter/votes.lock` instead of
    `votes.lock.owner` (leftover `*.owner` files from ≤3.0.3 are ignored); docs updated. Tests:
    new `z0-wallet` `tests/os_lock.rs` (13 on unix, 12 on Windows) and
    `stake_journal::zero_length_and_damaged_journals_restart_the_daemon_in_the_same_process`
    (18 tests on the Windows host, 20 on unix); new CI job `wallet-lock-tests` (Ubuntu host
    runs the same `cfg(unix)` flock code as Android) and an android-build `cargo test --no-run`
    compile step for `aarch64-linux-android`; update-health 20 checks.
  - Encrypted backup export/restore and journal safety (F006, F007, F008+F070, F137+F071,
    F039/F136, F138, F139, F143, F095): the export passphrase minimum is **12 characters**
    (`BackupCrypto.passphraseProblem`; restore keeps accepting legacy 8-character backups).
    `BackupPolicy` (new pure-Java policy) holds the export gate and file classification:
    device lock + confirmed Android Keyguard prompt, and when a full-mode signing wallet exists
    an unlocked wallet with a fresh passphrase window re-checked by `BackupManager` after the
    picker (voting-only and external wallet files need the Keyguard confirmation only; an
    unknown mode with a wallet fails closed as signing); the gate runs in Java
    (`DashboardActivity.exportAppBackup` / `REQ_BACKUP_EXPORT_CRED`), so page JavaScript cannot
    skip it; the pre-Keyguard gate and the post-Keyguard re-check are separate predicates, and
    the wallet state is read off the UI thread. The archive no longer carries
    the dashboard/RPC tokens, the P2P identity, `run/voter.addr`, `run/app-lock.json` or
    `run/machine-id` (12 allowlisted files in the base fixture). Restore is two-phase:
    `BackupZip.readRestorePlan` decrypts/validates before anything is stopped (every entry read
    through a 128 MiB decompressed-size cap; the pairing file's own address also drives the LAN
    quarantine), `NodeService.quiesceForRestore()` stops
    `z0d`/`z0-voter`/`z0-dashboard`/miner/updater under
    the watchdog lock (refusing while a wallet operation runs), freshness is re-checked
    immediately before writing (`BackupZip.applyRestore`), and D5 preserves signing history:
    this device's own voter identity (`voter.key`/`voter.json`), journals/locks and wallet
    journals move to `run/previous-device/restore-<stamp>/local/`, the restored
    vote/staking journals, staking keystore and a LAN pairing (the pairing file's own address,
    or `run/voter.addr` in older backups) are written verbatim to
    `.../backup/` (not live, to be re-paired), `run/restore.pending.json` is written before any
    live file, and
    while it exists `NodeService` starts `z0d` without `--voter` and stops any `z0-voter` while
    the dashboard (`wallet.rs`) reports `restore_pending` and refuses the staking daemon (the
    daemon action and the `staking-daemon` command, without leaving `daemon_starting` set).
    `BackupZip.activateRestore` (device-credential confirmation via
    `Z0Native.activateRestoredSigning`, double-tap guarded in the UI and the activity) writes
    `recovery.json`, removes the marker and restarts
    the node; settings-only backups restore with no activation lock. Freshness is strict:
    `run/install.json` fresh:true (an in-place app update rewrites an existing fresh:true entry
    to fresh:false when the app version changes; a missing install.json is treated as fresh),
    no `z0-wallet.*` file, pristine `voter.key`+`voter.json`
    with `ever_issued:false` (a legacy voter.json without the field: non-empty issued/counted
    is treated as used on first open; empty lists stay unknown and need a floor-less header
    only) and a serde-exact
    single-line `z0-vote-journal` v1 header (0-byte/whitespace/malformed rejected).
    `data/voter/*` is signing state (activation-gated, preserved locally). Sensitive
    one-time job outputs (backup, recovery phrase, view key, voter pairing code) lose the
    generic Copy/Download buttons and use **Copy securely** → `Z0Native.copySensitive`
    (`ClipboardManager`, `EXTRA_IS_SENSITIVE` on Android 13+, cleared after 45 s and when
    leaving the app if the clipboard is still readable, otherwise the 45 s timer clears it;
    browser fallback is an armed two-click confirm on the same button, keeping the dialog).
    The offline voter key request is not secret: it keeps the normal Copy and Download
    (`voter-key-request.txt`) buttons. UI: updated export/restore modal warnings, restored-pending
    card with activation modal, daemon buttons disabled while restored-pending. New native
    patch `patches/android-journal-safety.patch` (+ companion `patches/android-journal-safety.md`,
    520 lines, applied last after `android-v3-storage-tests` in `scripts/build_android.sh` and
    appended to both CI patch loops): `vote_duty::machine_id()` reads `Z0_MACHINE_ID` first
    (per-install `run/machine-id`, only its hash in the journal header), `voter.rs` adds the
    never-aged `ever_issued` marker (`Option<bool>`: absent/null = legacy unknown kept absent
    on save, `false` = identity created by this build, `true` = used; seeded from a legacy
    voter.json's non-empty issued/counted lists; set on first key issue, survives ageing),
    `StakeHistory::create_new_with_barrier` writes HEADER + restore barrier in one fsynced write
    and the staking daemon adds a barrier when reopening a barrier-less journal, with the
    third-party node limit/admits refusal hoisted before both paths; regression
    tests `tests/vote_duty.rs` (`Z0_MACHINE_ID` against the spawned `z0-voter`) and
    `tests/stake_journal.rs` (F143). Tests: Java helpers 86 → **280** checks (`BackupPolicy`
    added to `run_java_tests.sh`), dashboard Rust 73 → **74** (Windows; 79 on unix), API smoke
    228 → **235**, UI self-test 353 → **378**, native host tests (`vote_duty` 6, `stake_journal`
    8, `voter::` 10, plus the new `ever_issued` cases and the `stake_daemon` reopen-limit test)
    green; docs updated (SECURITY, RECOVERY §5b, USER_GUIDE, DATABASE_RECOVERY,
    ARCHITECTURE, MIGRATION_V3, BUILD_GUIDE, README, tests/ui/README).
  - Security hardening (F066, F038, F092, F093, F094, F091, F067+F096): the voter pairing code
    (`voter-code`) now requires an unlocked wallet, no running job and a fresh passphrase
    confirmation (the **Show pairing code** button is disabled while locked/busy and goes
    through the existing reauth dialog; the fixture server mirrors the gate). The in-memory
    passphrase confirmations (`/api/auth/fresh` and unlocking an already-unlocked wallet) are
    throttled server-side: 5 free failures, then 1/2/4/8 s progressive delays, and a 300 s
    lockout after 10 failures within 10 minutes, persisted in `run/wallet.authguard.json` so a
    dashboard restart cannot reset it (the delay sleeps outside the wallet mutex; a correct
    confirmation or a full Argon2id unlock clears it; concurrent confirmations are serialized by
    a gate and the throttle/lockout is re-evaluated after the sleep before comparing). Request
    bodies are capped (16 KiB for `/login`, 2 MiB otherwise, checked from Content-Length before
    reading; 400/413 responses), JSON nesting is bounded at 64 containers and malformed `/login`
    JSON returns 400. Log text returned by `/api/status`, `/api/logs` and `/api/wallet/logs` is
    redacted at the API boundary (current dashboard/CSRF/node-RPC/wallet-RPC tokens, `z0dash=`
    cookies, Bearer tokens, `token=<hex>`, `"token":"<hex>"` and `z0v1:` pairing codes including
    bracketed IPv6 literals and zone ids; the prune lines `last_prune_event`/`last_prune_error`
    and the `storage_saver` detail derived from them, the wallet `busy_progress`/`last_error`
    fields and wallet-rpc/daemon/z0-voter stderr excerpts embedded in wallet error strings are
    redacted as well, and job tails are redacted before truncation; redaction precedes the log
    search filter, so a query cannot probe for a token; raw files on disk are untouched).
    Android: the manifest uses a loopback-only network security config
    (`app/res/xml/network_security_config.xml`: cleartext only to 127.0.0.1/localhost; targetSdk
    stays 28) instead of `usesCleartextTraffic="true"`, with build_apk.sh manifest/xmltree
    guards; FLAG_SECURE is scoped to the locked state and one-time secret overlays
    (`Z0Native.setSensitiveScreen`; sensitive result modals and the pairing-code modal), the
    Recents snapshot is disabled on Android 13+. Leaving the app (Home/Recents/another app from
    the dashboard, the Node screen or the QR scanner) and screen-off/device-lock re-lock the
    dashboard (recorded even before the WebView exists; the locked state is persisted across an
    activity relaunch or process restart); the app's own system prompts (selfNav: QR scanner +
    camera permission dialog, SAF pickers, screen-lock confirmations, Node screen, permission
    dialog, battery settings) do not trigger the lock, and leaving the app while one of those
    prompts is on top re-locks on return only when the screen turned off or the device locked
    meanwhile (the docs state this residual precisely). The in-app switch description and the
    pairing-code/token wording now match the behaviour. `WalletVault.unseal` is armed only after
    a verified Keyguard result (single-use, disarmed on every exit path) and the docs now state
    that the Keystore key is not user-auth-bound (strict binding tracked as a follow-up).
    Tests: dashboard Rust 74 → **88** on Windows (93 on unix; incl. IPv6 pairing-code redaction,
    concurrent-throttle serialization, wallet excerpt/status-field redaction, redacted prune
    selection, process-restart lock protection and restricted-daemon continuity), 41 new API
    smoke checks (**276**), 8 new UI self-test steps (**386**), new
    `tests/host/test_android_hardening.sh` (129 source-contract checks, also run by CI; CRLF-safe
    brace-depth method extraction, build_apk.sh guards matched on code, REQ_CRED ordering), docs/UI
    claims corrected.
  - WP1 safety follow-up (R1, R2, R4 hook, R5, R3 carry-over; Android side):
    - R1 re-lock after system prompts: new pure-Java `RelockPolicy.shouldLockAfterPrompt`; the
      dashboard tracks external prompts (SAF pickers, Keyguard confirmations, Settings, the
      notification permission dialog) and locks on return (`DashboardActivity.onResume`) unless
      a Keyguard confirmation just returned RESULT_OK; cancelled/failed confirmations lock too;
      the Node screen's battery-exemption Settings prompt and the QR scanner's camera permission
      dialog report back through `DashboardActivity.notePromptReauth()`. The pending-prompt
      markers are persisted (`z0node_lock`: `prompt_pending`, `battery_prompt_pending`) so a
      prompt open across an activity relaunch (rotation/font/display/locale) or process death
      still locks on return (a recreated instance that records a Keyguard RESULT_OK is not
      double-prompted). Own screens (Node screen, QR scanner) return without an extra lock;
      returning from the backup file picker asks for the device lock again. The no-second-prompt
      exception relies on Android delivering the result before onResume (vendor variance causes
      an extra prompt, never a missing lock). Docs/UI texts updated.
    - R2 auth-bound Keystore vault: new pure-Java `VaultPolicy` (`v1:`/`v2:` formats, aliases
      `z0-wallet-unlock-v1` legacy and `z0-wallet-unlock-v2` auth-bound, format/alias rules used
      by `WalletVault`, format exposed to the UI as `Z0Native.sealedFormat()`). New seals use
      `v2:` with a time-bound key (`setUserAuthenticationRequired(true)`; API 30+
      `setUserAuthenticationParameters(30, AUTH_DEVICE_CREDENTIAL | AUTH_BIOMETRIC_STRONG)`,
      API 28–29 `setUserAuthenticationValidityDurationSeconds(30)`); saving asks for the device
      lock first (`DashboardActivity` `REQ_SEAL`, Keyguard intent inside the try/catch; an
      interrupted save reports a callback), `WalletVault.seal` throws `AuthRequiredException`
      when the Keystore requires authentication and regenerates an unusable v2 alias;
      legacy `v1:` files keep opening (labelled as the old format in the UI; a screen-lock
      change does not invalidate them) and are upgraded to v2 on the next device-lock unseal or
      save (migration failures keep the v1 file and still return the passphrase); a screen-lock
      change deletes only the unusable v2 sealed file and the v2 alias with clear guidance that
      fits the error-toast length (the wallet file and passphrase stay usable — no permanent
      lockout; "Forget" deletes both aliases); a transient Keystore error while unsealing keeps
      the saved file so it can be retried or forgotten. Docs/UI texts updated (lock-change
      recovery order, old-format wording).
    - R4 log privacy (Android side): `NodeService` passes `Z0_NO_PAIRING_CODE_LOG=1` to its
      child processes so z0d (with `patches/android-log-privacy.patch`) no longer writes the
      voter pairing code to `logs/z0d.log`, and before starting z0d it scrubs `logs/z0d.log` in
      place with the pure-Java `LogScrub` (every `z0v1:…` code written by an earlier version
      becomes `z0v1:[redacted]`, count logged); docs updated.
    - R5 Recents protection: `DashboardActivity` sets `backgroundSecure` and FLAG_SECURE in
      `onPause()`/`onStop()` before the super call (cleared in `onResume()` after the lock
      decisions) so the Recents snapshot is protected (best effort on API 28–32, where the
      snapshot is taken right after `onPause()`; deterministic on API 33+ via
      `setRecentsScreenshotEnabled(false)`).
    - R3 carry-over: `BackupZip.activateRestore` copies the quarantined backup vote journals to
      `data/voter/votes.old` / `data/wallet/z0-wallet.votes.old` (from the backup's live journal
      name, or from its `.old` name for a backup taken on a restored device; regular file
      1 B–8 MiB, never overwriting an existing live journal or `.old`, before the pending marker
      is removed) so the new journals inherit the previous vote history (records and floor;
      cross-installation/registration-period matching applies to bond-tagged records, legacy
      untagged records contribute their floor only). Backups include `data/voter/votes.old` when
      present (kept quarantined on restore); `recovery.json` records `vote_history_imported` and
      `vote_history_files` for the `.old` files actually present after activation; exporting a
      backup is refused while a restore is pending (the restored vote journals are still
      quarantined).
  - WP1 safety follow-up (R3 carry-over, R4; native side):
    - R3 native carry-over: `patches/android-journal-safety.patch` (520 → 1049 lines)
      `VoteJournal::open_on` → `start_new_installation`: when the journal is absent and a
      moved-aside `<path>.old` exists (`mv votes votes.old`, `mv z0-wallet.votes
      z0-wallet.votes.old`) the new journal takes the `.old` journal's records and floor with a
      new random installation id and this machine's host (one atomic write); `.old` is read-only
      (cap 8 MiB), and a damaged/oversized/wrong-format/version/chain `.old` is refused
      fail-closed. Double votes and surroundings against the old installation's votes (including
      the next registration period surrounding an old link of the same bond) stay refused after
      recovery; the cross-installation/registration-period matching applies to the records that
      carry the bond tag (records written by current versions) — legacy untagged records
      contribute their floor only across installations, and a stale other-chain `.old` is refused
      until moved aside by hand. Tests: 4 `vote_duty` unit tests + 2 `z0-voter` process tests,
      pre-fix evidence recorded.
    - R4 native log privacy: new ninth patch `patches/android-log-privacy.patch` (190 lines,
      `crates/z0-node/src/bin/z0d.rs` only): with `Z0_NO_PAIRING_CODE_LOG` non-empty (the
      Android app sets it to `1`; the pure rule `hide_code_value` treats any non-empty value
      as hiding), z0d's `--voter` start line never prints the pairing code (`z0v1:…` with its
      80-hex secret), not even when the voter key was just created — only
      `voter fingerprint <fp> (pairing code hidden from logs; show it in the dashboard in full wallet mode: Staking & Voting -> Voting -> Show pairing code)`;
      without the variable the output is unchanged. The legitimate fresh-auth-gated dashboard
      pairing flow and the pairing file are unchanged. Three `z0d` unit tests exercise the pure
      note builder, the env value rule and the real environment-variable path
      (`pairing_note_keeps_the_code_out_of_the_log_when_it_is_hidden`, `pairing_hide_value_rule`,
      `pairing_note_is_hidden_when_the_environment_variable_is_set`); the pre-existing pairing
      test now calls the pure builder so it does not depend on the caller's environment.
    - Nine-patch stack: `scripts/build_android.sh`, `.github/workflows/ci.yml`,
      `tests/host/run_native_tests.sh`, NOTICE, docs/BUILD_GUIDE.md, docs/MIGRATION_V3.md and the
      "9-patch" wording in README/CONTRIBUTING/tests/ui README apply `android-log-privacy` after
      `android-journal-safety`. `tests/host/run_native_tests.sh` now also compiles and runs the
      `z0-node` `z0d` bin tests on the patched copy (so the R4 env hook is exercised in CI).
    - Tests after the follow-up (including the adversarial-review fixes): Java helpers
      280 → **352** (`RelockPolicy`, `VaultPolicy`, `LogScrub`, R3 carry-over and backup cases),
      Android hardening contract 129 → **337**, native host tests (Windows) `z0-wallet --lib`
      190 → **194** (206 including the unix-only ones), `vote_duty` 6 → **8**, `os_lock` 12,
      `stake_journal` 8, `z0d` bin tests 4 → **7**; UI self-test 386 → **389** (+3 vault-format
      steps; existing steps updated), API smoke 276, dashboard Rust 88 (93 unix), updater 4.
      The adversarial review of the follow-up (4 lenses + verifiers) confirmed 32 findings; all
      fixed in the same commit (persisted R1 prompt markers, R2 old-format/key-recovery/transient
      error handling, R3 `.old` backup round-trip/export-pending refusal/recovery.json fields,
      R4 log scrub + env tests, stronger contract assertions, doc corrections).
  - WP2 cluster C2 — watchdog reliability and background service stability (F043, F014, F030,
    F059, F082, F031, F085, F084, F032, F027, F057, F058, F080, F081, F104, F105, F108, F083,
    F034; F090 partially):
    - Keeper heartbeat (D3): `NodeService` writes `run/keeper.heartbeat` ("<epoch_secs> <pid>\n",
      atomic, every 2 s tick; also every 2 s while a migration waits/stops services and while
      the loop is parked on an unsupported CPU architecture) and keeps `run/keeper.pid` as
      diagnostics only; both are removed by the one `deleteKeeperFiles()` on ACTION_STOP, ctl
      stop-all and onDestroy. Every heartbeat write takes `loopLock` and checks `stopped` inside
      it and `deleteKeeperFiles()` takes the same lock, so no heartbeat can be re-created after
      the keeper files were deleted. Dashboard
      `keeper_state()`: fresh (≤ 10 s) → `keeper_alive:true`, stale/unparseable → `false`, no
      heartbeat and no fallback → `null`; `keeper_heartbeat_age_secs` added; the desktop
      `keeper.pid` + `/proc` fallback applies only when no heartbeat file exists and never on
      Android. UI `keeperStateHtml` renders true/false/null as running / NOT running / unknown
      (not reported) in grey; the Reliability keeper-down counter counts only explicit `false`;
      the history line keeps unknown as null. `MainActivity` Background card and
      `DashboardActivity` use the shared pure-Java `KeeperHeartbeat` (10 s freshness).
    - Watchdog policy (`WatchdogPolicy`, pure Java): one SIGTERM per z0d process (pid + /proc
      starttime) for stall, RPC-unreachable, ctl stop/restart and low storage (a waiting z0d is
      logged every 5 min from `tick()`, whichever stop initiated it, never signalled twice);
      the 15-min stall restart is peer-gated: outbound ≥ 1, or outbound unknown with at least
      one peer in total (otherwise throttled log + clock reset); 5 automatic restarts per
      10 min with no clear shortcut (initial, manual and low-storage RESUME starts consume no
      budget and are not counted); monotonic `restarts_z0d` since service start; the start log
      says `started z0d (KIND)`.
    - Start/stop state machine (`loopLock` + `stopped` + `loop` reference + `startGen`
      generation + `runLoopEntry` finally-restart; the unsupported-CPU-architecture branch is
      terminal: it parks the loop thread keeping the heartbeat fresh and the unsupported-arch
      state written every 30 s instead of hot-looping, and a later ACTION_START starts a fresh
      loop; `EXTRA_ALARM` on the alarm start so a racing alarm or START_STICKY never clears
      `run/user-stopped`; ACTION_STOP keeps the C1 `z0-stop-all` worker scheme, and the worker
      plus the ctl stop-all teardown re-check `stopped && gen == startGen` so an ACTION_START
      that races them is never undone; `tick()` re-checks `stopped` before every spawn).
      Opening the app restarts a user-stopped or dead service (`maybeStartServiceOnOpen` in
      MainActivity and DashboardActivity, onResume/onNewIntent); the DashboardActivity reload
      1.5 s later happens only when the page was down/errored or the migration panel showed.
    - Migration wait: the slow path writes the pending manager.state and refreshes the keeper
      heartbeat before stopping the services, every 2 s during the stop wait (up to 45 s) and
      between staged files; while the v3 migration is pending/blocked the loop still answers
      run/ctl, writes the heartbeat, notification ("Updating app files…" / "Update blocked -
      open the app for details") and manager.state (migration_retry_in_secs, restarts_z0d,
      user_stopped; migration_reason only when blocked, migration_note only when deferred; a
      later deferral clears an earlier block). After success the wait-loop counter is not
      carried into the tick numbering and manager.state flips at once; status gates the
      migration_* fields on a fresh manager.state with z0d not running (`migration_view`).
      MainActivity shows an Updating/Update blocked node card (the storage card follows it)
      and treats an empty/unreadable heartbeat without a null age; DashboardActivity shows a
      native migration panel (reason, Retry, poll 1.5 s, also on the token-wait screen), keeps
      the panel/reload across lock/unlock, re-checks on resume/unlock, only hides the panels
      and resets the retry budget after a successful load, and "Reload control panel" reloads
      the current page (hash route kept); status adds `migration_pending` / `migration_blocked`
      / `migration_reason` / `migration_note` and ui.js a migration banner.
    - Atomic state (F084): `writeManagerState` for every manager.state writer (failed writes
      logged throttled), orphaned `run/*.v3tmp` temp files (the unique per-call names) older
      than 60 s removed on service create (`cleanupRunTmps`), `run/storage.history` rewritten
      atomically only when its content changed, `storage.alloc.history` atomic.
    - Miner guard (`MinerGuard`, pure Java): state machine with `manager.state.miner_state`
      `{want, running, paused, reason, detail, paused_since, rate_limited, restarts}`; waits for
      the first battery/thermal sample (never stops an adopted miner); guard pause/resume where
      the 10 s resume cooldown is counted from the moment the condition clears (once per
      pause); crash budget 5 restarts / 10 min (one crash stamp per attempt: a crash followed
      by a failed spawn counts once), healthy 10-min run clears it, manual Start/Restart clears
      budget + cooldown; every intentional z0-miner SIGTERM (guard, want removed, manual
      stop/restart, restore/migration quiesce, duplicate cleanup, stop-all, onDestroy) is
      recorded as an expected stop: a pid told to stop that is still alive is "stopping" (never
      a healthy resume, never a second miner) and its exit is not a crash; rate limit detail
      "next automatic start in W s; press Start to retry now"; `onDestroy` stops z0-miner;
      status `miner` adds `want`/`paused`/`paused_reason`/`paused_detail`/`paused_since`/
      `rate_limited`; Mining page paused banner / Miner Process / Thermal Protection (app
      reason) states; residual after an abrupt process death documented (force-stop hard stop).
    - Uptimes and CPU: `manager.state` pairs `*_uptime_s` with the sampled `*_pid` and
      `*_uptime_at`; the dashboard uses the sample only when the pid matches the live process
      and it is ≤ 45 s old; `voter.stopping`; z0d CPU cleared when z0d is absent;
      `system.cpu_source` ("device" / "z0d" / null), CPU labels "z0d CPU (one core = 100 %)";
      chart axes (syCpu, ovHealth) scale from the plotted history values so values above
      100 % are never clipped (also when the live source is null), history `cpu_source`; labels
      say "Watchdog restarts (z0d, since service start)"; stop-all wording "bring it back to
      the screen".
    - Adversarial review of C2 (37 confirmed findings) fixed in the same cluster: the hot
      unsupported-architecture restart loop (G1), ACTION_START racing the stop teardown (G2),
      MinerGuard expected-stop/crash-stamp accounting (G3), the unreachable 5-min still-stopping
      wait log (G4), stale `run/*.v3tmp` cleanup (G5), migration heartbeat/state lifecycle and
      status gating (G6), MainActivity null-age/storage/miner-state text (G7), DashboardActivity
      reload/panel/poll/reload-route handling (G8), deterministic same-count API smoke CPU
      checks and history-scaled CPU axes (G9), comment-stripped hardening contract checks plus
      the missing draft-F assertions (G10), the documented miner cooldown timing, STALL
      peer-gating wording and doc nits (G11).
    - C2 verification fix round 2 (16 findings): ctl stop-all snapshots `startGen`/`stopped`
      before its side effects (run/user-stopped marker, alarm cancel, `killAll`), applies them
      only while still stopped and removes the marker / re-arms the alarm on the main looper
      when a newer ACTION_START won; `loopTerminal` is cleared unconditionally under `loopLock`
      in ACTION_START (an exiting parked unsupported-arch loop restarts a fresh one); the
      ACTION_STOP worker's final check and `stopForeground(true)`/`stopSelf(startId)` run on
      the main looper (an ACTION_START can no longer be caught between the check and the
      stop); `tickMiner()` returns when stopped and `startMiner()` re-checks `stopped` before
      spawning `z0-miner` (every spawn site is now guarded); MinerGuard keeps a bounded
      expected-stop pid set (multi-pid stop loops keep every pid's record) that survives
      `onManualStart` while the pid may still be exiting (the manual-stop wildcard is dropped
      at a manual start; entries drop when the pid is seen gone or another pid runs healthy);
      a migration retry clears the stale `migration_blocked`/reason/note before the slow path
      (the pending state never shows an old "Update blocked" while files are being replaced)
      while the block/defer log dedup lives in separate last-logged fields (the same block is
      logged once, not every 60 s); a non-terminal `writeState` is skipped once stopped (never
      overwrites the terminal stopped state); `run/keeper.heartbeat` and the pending
      `manager.state` are refreshed through staging, a single large asset copy, renames and
      the verification hashes (`refreshMigrationProgress`, throttled 2 s, honours stopped);
      MainActivity shows the migration card from state freshness even while `run/stopped`
      exists; DashboardActivity keeps the page's `#/` route on failed reload retries
      (`reloadKeepingRoute`/`lastLoopbackUrl`), removes the start-screen "Open node screen"
      button while the migration panel is shown, and its Retry works on the token-wait screen
      (refreshes the migration state and opens the dashboard once the token exists);
      `docs/ARCHITECTURE.md` says 12 failed retries (13 failed loads); `tests/ui/README.md`
      states the 6e CPU assertion correctly (138.4 labelled `z0d` on hosts without `/proc`).
    - Tests: pure-Java `C2HelpersTest` **204** (KeeperHeartbeat, WatchdogPolicy, MinerGuard);
      dashboard Rust 95 → **102** on Windows (107 on unix expected; +6 `c2_*` security tests
      and +1 insights keeper-null/cpu_source test); updater 4; Android hardening contract 475 →
      **777**; API smoke 289 → **313** (same count on every host); UI self-test 433 → **457**
      (+24 C2 steps, fixture server `&keeper=` / `&cpu=device|none` / `&minerpaused=` /
      `&keeperhist=` / `&histcpu=` / `&migration=`, all 9 status fixtures updated); selftest run
      `ok:true, total:457, passed:457, failed:0`.
      Android runtime behaviour is compile-checked (aapt2/javac, rc=0) and source-contracted
      only; device acceptance is WP5.
  - WP2 cluster C1 — synchronisation truth and accurate network/wallet sync reporting (F009,
    F016, F045, F056, F018, F044, F017, F046, F107):
    - One D1 synchronisation state (`paused` / `offline` / `replaying` / `starting` /
      `no_peers` / `stalled` / `unknown` / `catching_up` / `synced`): `sync_state()` in
      `dashboard/src/main.rs`, pure-Java `SyncPolicy.evaluate` (NodeService + native screen) and
      `syncEvaluate` in `dashboard/src/ui.js`, with one 31-row truth table shared by the Rust and
      Java tests and now also exercised on the JS mirror by the UI selftest. Rule 1 is the
      low-storage hold: `low_storage_stop -> paused` BEFORE `!running -> offline` (the hold stops
      z0d, so offline is only returned without the flag). "Synchronized" now needs a running node
      answering RPC at height > 0, not replaying or paused, at least one outbound peer, fresh
      stall data (`stalled:false`, top-level tip age <= 600 s; the old 120 s web rule is gone on
      both pages, and the legacy `/classic` page now uses the 600 s tip_age rule and shows the
      D1 state) and no 900 s height-progress stall; a stalled tip older than 600 s while catching
      up is "Catching up"; missing stall data (or a non-finite tip age) is "Sync state unknown"
      (never "0s" or "Synchronized").
    - `/api/status`: node gains `sync_state`, `caught_up`, `progress_stalled`, `tip_age_secs`
      (top-level `getstallreport`), `stall_reasons`, `tip_lanes_late`, `height_unchanged_secs`
      (server `HeightProgress` tracker plus fresh manager.state evidence; 90 s freshness gate);
      top level gains `core_replay_kind` and only trusts `replay_active`/`replay_percent` from a
      fresh manager.state; `storage.sync_phase`, `saver_caught_up()` and the wallet summary
      (`wallet.sync.node_sync_state`, `node_catching_up == (state != "synced")`) derive from the
      same state; `insights::history_point` adds `sync_state`, `progress_stalled`, `outbound`,
      `tip_edge` without renaming old keys.
    - Dashboard v7: one `syncLabel`/`syncTone`/`nodeSyncState` helper set drives the Overview
      Node Sync tile, the voting-only hero ("Local chain height", status = the state), the Node
      panel chip and rows (Last block age, Freshest tip lane age, Tip older than expected, Height
      progress, Stall report detail), the Storage phase, the wallet banner ("Wallet scan OK —
      Chain: Catching up …") and the Reliability card ("No-progress stall samples"). The wallet
      banner tail is state-specific (only catching_up/starting say new blocks are still
      arriving; no_peers, offline, paused, stalled, unknown and replaying each explain the
      situation and that the wallet scan may lag behind the tip). Height progress is
      state-neutral ("last change X ago (no-progress stall at 15m)", "no new block height for
      X"), never "moving".
    - `NodeService`: strict bounded pure-Java `NodeRpcJson` reader for `getinfo`/`getstallreport`
      (top-level version/height/peers.count/outbound and tip_age/stalled, reasons/lanes; substring
      `intField`/`strField` and the substring `"error":"` test removed); samples cleared on any
      failed RPC or z0d exit; `rpc_sample_at`; manager.state gains `sync_state`,
      `progress_stalled`, `height_unchanged_secs`, `tip_age_secs`, `stalled`, `peers_out`,
      `low_storage_stop`, `replay_kind`, `stopped` (explicit nulls, atomic write); ACTION_STOP
      and ctl stop-all write a terminal stopped state and delete `run/keeper.pid` /
      `run/keeper.heartbeat` (onDestroy too); `tick()` checks `stopped` inside `SUPERVISE_LOCK`.
      ACTION_STOP sets the stop flag, writes `run/user-stopped` and cancels the alarm
      synchronously, then runs `killAll` / `writeFinalStoppedState` / `deleteKeeperFiles` under
      `SUPERVISE_LOCK` on a `z0-stop-all` worker thread (never the main thread; `stopForeground`
      / `stopSelf` in `finally`). `writeMigrationState` and the unsupported-architecture state
      write are skipped once stopped; every `manager.state` writer is serialized under
      `SUPERVISE_LOCK`; `writeTextAtomic` uses a per-call unique `.v3tmp` name.
    - Replay reporting (F107): `run/replay-pending.json` is written when the migration replaces
      the bundled core on an existing installation and consumed when the replay completes;
      "First replay after the core update" only with `replay_kind == "first_after_update"`,
      otherwise "Replaying saved blocks"; the banner uses `core_running_version || core_version`
      and says the node reopens the stored chain from the last checkpoint (or the whole store
      when no checkpoint is usable), proofs already verified not re-checked (no hard-coded
      "3.0.0 core" or "validating stored blocks" wording). The native sync card uses the
      "First replay after the core update N%" headline for a first-after-update replay; a first
      replay that finishes before the first 10 s RPC sample is recorded in `service.log`
      ("first replay finished before the first RPC sample — run/replay-pending.json consumed").
      Docs (MIGRATION_V3, INSTALLATION, TROUBLESHOOTING, USER_GUIDE, PRUNING) no longer say the
      replay validates the stored chain once or happens after a normal restart.
    - `MainActivity`: renders the D1 state (`SyncPolicy.evaluate` fallback), ignores
      manager.state older than 45 s, the stopped state or the stop markers (PIDs zeroed), shows
      "Paused — low storage" with the low-storage explanation on the node card while the hold is
      active (never "z0d is not running"), reads `run/keeper.heartbeat` for the Background card
      instead of a `/proc` probe (only the native screen reads it in this cluster; the heartbeat
      writer and the dashboard reader are WP2 C2, the dashboard keeps its keeper.pid probe until
      then), and shows the replay kind and state liveness in Advanced.
    - Tests: dashboard Rust 88 → **95** on Windows (100 on unix; new `sync_tests`, wallet
      `node_sync_state_drives_node_catching_up` and insights sync-state tests);
      `SyncPolicyTest` **102** + `NodeRpcJsonTest` **97** (Java helpers 352 + 57 + 71 + 102 + 97);
      Android hardening contract 337 → **475**; API smoke 276 → **289**; UI self-test 389 →
      **433** (fixture server `&sync=` / `&replaykind=` / `&histprogress=1`, D1 status fixture,
      25 C1 steps + 19 adversarial-review steps: JS truth table, nodeSyncState fallback,
      per-variant payload consistency, wallet banner tails, Height progress, Reliability
      no-progress stall samples); updater 4. The adversarial-review fixes also made the
      hardening contract's `method_body`/`body_has` and the `stop-all` line-order check ignore
      Java comment text. Android runtime behaviour is compile-checked (aapt2/javac) and
      source-contracted only; device acceptance is WP5.
  - WP2 cluster C3 — Storage Saver reliability, database integrity and recovery (F025, F026,
    F076, F077, F078, F135, F134, F131, F133, F024, F146, F055, F050, F060; F132 text):
    - F025: the dashboard detects a store-open replay from `logs/z0d.log` (`z0d: loading blocks `
      after the last startup/height/P2P/RPC line, or the `checkpoint not used (...); replaying
      the block store` line that starts a full replay before the first percent, while a z0d pid
      exists) in addition to the fresh (≤ 90 s) `run/manager.state` `replay_active`; a startup
      banner counts as the running policy only when the log was written at/after the current z0d
      process started (2 s tolerance) — start time from `/proc`, or the app's pid-matched uptime
      sample in `run/manager.state` on Android, and when neither is readable only a banner
      written at/after the first time the dashboard observed the pid (a banner left by the
      previous process is never current). `running_known` requires a current banner and no
      replay, gates every `running_is_*` claim and is required by the ON restart branch;
      `prune_running_source` reports `replaying`; for a running but unconfirmed node
      `saver_view` returns **Activation pending** with the `pending-unconfirmed` detail (never
      Active/Disabled, no restart requested) and the UI shows the running policy as “not
      confirmed yet” instead of echoing the saved profile. `NodeService` refreshes the replay
      state from the current process's own log output (byte offset recorded at spawn) before it
      handles `run/ctl`, defers a restart while z0d replays or has not yet confirmed its store
      is open (its own `height H (replayed R blocks)` / `RPC on http` line or a getinfo answer;
      the first ~1% of a replay prints no loading line) and applies it through `gracefulStopZ0d`
      once the node is confirmed open and not replaying; it is cleared when z0d is gone.
    - F026: `last_prune_error` follows the latest proof-pruning log line: a later success
      (`dropped the proofs of N stored blocks (M MiB reclaimed)`, `gave back N MiB`) clears an
      earlier error; the `released no space` error and `proof pruning` errors set it. The
      startup statements fill line (`statements index: N blocks added`) is not a prune success
      and never clears a standing error. `last_prune_event` / `prune_events_in_log` unchanged.
    - F076: `NodeService.storageEstimate()` keeps the fractional physical rate and days and emits
      them only in the `estimate` state (null otherwise); the dashboard filters on the state
      (tiny positive rates and 0.0 days kept); `ui.js` and `MainActivity` render
      **Below 1 MB/day** and **Less than a day** (and `Not growing` for a flat forecast).
    - F077: the hole-punch probe is tri-state (`classify_punch` mirrors z0d: EOPNOTSUPP/ENOSYS/
      EINVAL => definite unsupported; other errno/probe failure => unknown): unknown is never
      cached, the last known value stays visible, retry after 30 s; `storage.punch_supported` is
      bool|null plus `punch_supported_unknown`; `saver_view` errors only on a definite false; the
      UI rows show **hole punch unknown (checking)**.
    - F078/F135: `android-statements-cache.patch` restructured (new companion
      `patches/android-statements-cache.md`): `put` only appends; a `statements-compact` thread
      compacts every 10 s off the node lock (rewrite built and its bulk synced without the file
      mutex, then the entries appended meanwhile merged and synced under it, atomic rename, lock
      order `file` -> `at` -> `read`; a block submit waits only for that small delta and the
      rename, never for the whole-index rewrite; a stale `blocks.z0.statements.tmp` is removed
      when the index is opened); a startup compaction failure resets the limit to `None` and z0d
      logs `statements cache compaction failed (...); continuing with the unbounded index` (the
      compaction is retried at the next node start, not in the background). The dashboard parses
      that line (`cache_failed`), accepts it in `prune_policy_matches`/`running_is_profile` (no
      restart loop) and notes the unbounded cache in the Active detail (“… it retries at the
      next node start.”), replacing the bounded-cache sentence of the one-day profile; the UI
      keeps a JSON-null running cache as null, so an Active one-day node with the fallback
      still shows “running node matches the saved profile” and explains itself as the one-day
      profile (never “Storage Saver is off”).
    - F134: `android-v3-storage.patch` refuses `--epoch-roots` unless the effective policy is
      archive mode and `epochs::produce_final` names the first pruned payment height; no
      default-policy change.
    - F131 (docs/UI honesty only): PRUNING.md “Slashing evidence and watchtowers”, the dashboard
      “How pruning affects recovery” details, RECOVERY.md and ARCHITECTURE.md state that
      equivocation evidence for pruned blocks cannot be built from this node's store (use an
      archive node or a peer; routine staking unaffected).
    - F133: `android-v3-storage-tests.patch` adds `crates/z0-node/tests/pruning_staking.rs`
      (bond, attest + claim, prune below the attestation block, late attestation for the pruned
      epoch, `getanchors`/`getnotepath`/`getspendwitness`/`getoriginpath`, resume from checkpoint
      and full replay of the pruned store, bounded statements cache; the ~66k-block bond-exit
      test is `#[ignore]`d; z0d's `--epoch-roots` refusal is tested, and its accepted branch now
      asserts the mempool banner, a live process and a clean disconnect check) and
      `crates/z0-node/tests/epoch_roots.rs` `produce_final_names_a_pruned_block_and_keeps_going`
      (F134: a pruned block in a final epoch is named and the next epoch's root is still made).
    - F024: install origin from persisted files (`AssetSync.freshV3Origin`: `run/install.json`
      `origin:"fresh"`/`origin:"upgrade"` (authoritative), a bare `fresh:true` only with a
      recorded 3.x version, or `run/migration-v3.json` `complete:true`+`fresh:true`);
      `BackupPolicy.installJsonForStart` writes `origin` on first start and on an in-place
      update keeps `fresh` only for a proven fresh v3 origin (a fresh 2.2.0/rc11 install —
      `fresh:true` with version “2.2.0 (29)”/“2.2.0 (28)” — is an upgrade and keeps the 2.2.0
      legacy stock rule for a keyless `z0d.json`; a versionless entry is not proven fresh);
      `AssetSync.restoredBackupOrigin` makes `BackupManager.importFrom` decide the restored
      origin only from `run/install.json` / `run/migration-v3.json` files the backup itself
      carried (rc11 backups carry neither → upgrade), then `applyLegacyConfigRules(b, v3Origin)`;
      the migration marker records the origin; `run/replay-pending.json` is still written when a
      core update replaces the core on any pre-existing installation (`!freshInstall`, not the
      persisted origin); `BackupZip` includes `run/migration-v3.json`; F055 onboarding seeds
      an existing fresh 2.2.0 install too (`onboardingSeed` is version-aware).
    - F146: `NodeService.stopForMigration()` stops the supervisors first (updater, old
      `z0-dashboard` — whose wallet CLI finalizer could respawn `z0-wallet-rpc` — miner, z0d,
      z0-voter), then SIGTERMs leftover `z0-wallet-rpc`/`z0-wallet`/`pa2-prover`/`sa2-prover`
      processes once per attempt, re-scans for newly appeared wallet/prover pids inside the
      bounded 15 s wait and the service shutdown wait, resets its per-attempt state on every
      attempt, then blocks the migration with a visible reason + recovery action valid in both
      UIs (“tap Stop all services in the Gabara Z0 Node app (web dashboard: System -> Services
      -> Stop all services), or restart the device, then open the app again”; `migration_action`
      `stop-all-or-reboot`); MainActivity shows “Update migration waiting: …”, the dashboard a
      migration-marker banner (no duplicated recovery tail).
    - F055: `AssetSync.onboardingSeed` + `NodeService.ensureOnboardingSeed` seed
      `run/onboarding.json` `{done:true,profile:"existing",seeded:true}` for existing installs.
    - F050/F060: `MAIN_COMPILED_CHECKPOINT = 53_000` (tied to the bundled
      `checkpoints/main.bin` by a unit test), pure `eligible_height_for` helper; docs updated.
    - F076/F077/F131/F132 details: the Device Detection → Storage Sizing “Measured daily growth”
      row formats 1-5 MB/day with the byte formatter (never “0.00 GB/day”); the selftest scopes
      its Database & Filesystem hole-punch assertions to that card's own row; PRUNING.md and
      RECOVERY.md give the exact evidence windows (`submitvoteevidence` 7 epochs after the
      offence period's epoch: 20,520-23,040 blocks on main; `submitevidence` has no epoch limit);
      PRUNING.md keeps 46,500 only as history of v3.0.0.
    - CI: the `wallet-lock-tests` job runs `run_native_tests.sh --node-tests` (timeout 60 min),
      which also runs `--lib statements::`, `--test statements_cache`, `--test prune`,
      `--test pruning_staking` (its ~66k-block bond-exit test stays `#[ignore]`d) and the
      `epoch_roots` produce_final pruned-block test; `--help` prints the whole header.
    - Tests: dashboard Rust 102 → **117** on Windows (122 unix expected; not run on the Windows
      host; 15 new tests); updater 4; Java `JavaHelpersTest` 352 → **367**, `StoragePolicyTest`
      57 → **63**, `AssetSyncTest` 71 → **106** (others unchanged 102 + 97 + 204); Android
      hardening contract 777 → **958**; API smoke 313 → **328**; UI self-test 457 → **473**
      (+16 C3 steps); native: `z0-node` statements unit tests (6), `statements_cache` (2),
      `pruning_staking` (2 default + 1 `#[ignore]`d ~66k-block bond-exit test) and the
      `epoch_roots` produce_final pruned-block test ran on Windows; the nine-patch stack
      applies in CI order and in build order; `run_native_tests.sh` 9-patch stack OK (the
      `--node-tests` path itself was not run end to end on the Windows host). No device was
      touched.
  - WP2 cluster C4 — app updater version selection (audit F097, F098):
    - F097/F098: `z0-updater --app` now selects the highest semantic version among all published
      (non-draft) releases (previously the first entry in GitHub creation order), breaks
      equal-version ties by the later `published_at`, and classifies a release as a pre-release
      when GitHub marks it `prerelease` OR its tag carries a pre-release suffix (for example
      `v4.0.0-rc1`; one flag drives stable-only selection, `prerelease_only` and
      `release.prerelease`, so an unflagged rc tag is never offered to a stable install and a
      stable tag mistakenly flagged on GitHub is withheld). Stable installs prefer stable
      releases (a pre-release is never offered to a stable install; when only pre-releases are
      published and the newest is newer it is reported with `prerelease_only: true` and an
      explanatory `message`; an installed pre-release considers stable and pre-release
      candidates). Accepts the project's `android-vX.Y.Z` tag pattern (optional `android-` in
      any case, then optional `v`/`V`); a release tag needs at least a `major.minor` core and a
      year-like first component (>= 1000) is rejected, so date/CalVer tags (`2026-12-31`,
      `2026.12.31`, `android-2026-12-31`) are ignored instead of outranking semver, and
      unparsable tags are listed in `ignored_tags`. A comparison it could not make — an
      unreadable installed version (`run/app-version`), or no published release tag readable as
      a version — is reported as `update_available: null` with `version_error` (unreadable tags
      alongside valid ones are listed in `ignored_tags` and the valid release is reported;
      additive fields `ignored_tags`, `candidates`, `prerelease_only`, `message`; existing
      report keys and types unchanged), and `z0-updater --app` prints
      `update_available=true|false|null` plus `version_error` on stderr. The Updates card shows
      **Cannot compare versions** (warn header chip, warning banner naming the tag and the
      installed version, status chip, never "Up to date"/"Configured", no download button), a
      failed check shows a **Check failed** header chip, a pre-release-only newer version shows
      **Pre-release only — not offered to stable installs**, and the **Check for Updates** toast
      no longer claims "You already have the latest version" when no comparison happened.
    - The published v2.2.0 compatibility test now builds and compiles frozen v2.2.0 source
      snapshots under `tests/host/v220/` (byte-identical to git tag `v2.2.0`, pinned by SHA-256;
      crate target directory under the git-ignored `logs/`) instead of pinning the working-tree
      updater/AppUpdate sources. The UI fixture server gains `&update=available|uptodate|
      cannot_compare|installed_unreadable|prerelease_only|failed` (a `/__state` query parameter;
      default unchanged).
    - Tests: updater Rust 4 → 12 (8 new unit tests, existing one unchanged; the C4 review fixes
      add `prerelease_flag_or_tag_suffix_both_classify_a_candidate_as_prerelease` and
      `date_like_tags_are_not_release_versions`); dashboard Rust 117, Java helper suites
      unchanged (AppUpdate/AppUpdateManager untouched, no Android change); hardening 958; API
      smoke 328; UI self-test 473 → 478 (+5 steps: uptodate, cannot_compare,
      installed_unreadable, prerelease_only, failed; report wp2/C4-fix-selftest-report.json;
      the checked-in report is the 478-step C4 report, installed by the lead in the C4 commit);
      update simulation 45 → 88 (+43 checks in section 4b, including the tag-suffix/flag
      pre-release classification and date-like tags); v2.2.0 compat 44; update-health 20;
      Android aapt2/javac rc=0. Docs: README, CONTRIBUTING, USER_GUIDE, TROUBLESHOOTING,
      ARCHITECTURE, INSTALLATION, SECURITY, BUILD_GUIDE and tests/ui/README.md.
  - WP3 — application functionality (audit F001, F004, F005, F010–F013, F015, F021, F022,
    F033, F035, F036, F051–F054, F074, F086–F089; branch `fix/wp1-safety`, not released):
    - Mining (F004, D2 one-shot): `run/miner.want` is the owner's enabled request; **Stop
      miner** is enabled whenever `want` or the process exists and deletes it; `ctl stop-all`,
      the ACTION_STOP worker and `onDestroy` clear `run/miner.want` too, so a stopped miner
      never restarts by itself (charger, reboot, app update, Stop all services, reopen). While
      `want` exists and a guard is active the page shows **Mining is enabled — paused
      (<reason>)** (waiting-to-start before the first telemetry sample); `/api/status`
      `miner.want` comes from the live file and stale guard pause fields from `manager.state`
      are cleared without `want`.
    - Mining config (F005, F033, F035, F087, F088): `NodeService.startMiner` writes the argv it
      spawned with to `run/miner.active.json` (address, pool site, rig, configured workers,
      effective workers, profile cap, pid, at); `/api/status` adds `miner.active`,
      `miner.pending_restart` and top-level `miner_config_pending_restart`; editing the
      address / pool / rig / threads while running marks them **pending — press Restart to
      apply** (the save toast says so; no silent restart) while the active values stay shown,
      and the temperature limit / charging-only stay live. `NodeService.minerConfig()` has no
      10 s cache: `startMiner` re-reads `run/miner.json` as of the spawn (a Start/Restart right
      after saving never uses the old address, and the live guard fields are current).
      `POST /api/miner/config` validates
      the reward address against the documented z0 mainnet format (Bech32m `z01…`, 2873
      characters, checksum; test-network / truncated / mistyped / mixed-case addresses are
      refused and nothing is saved; an all-upper address from the Receive QR is accepted and
      stored in canonical lower case, which z0-miner's case-sensitive `z01` prefix check
      requires), accepts only `https://` pool sites (`http://` is refused: clear-text
      pool config and address registration) and clamps `temp_limit_c` to 30–45 °C (the
      service's hard ceiling). Effective CPU workers (Performance profile cap) are reported
      (`effective_workers`, `perf_cap`, `perf_profile`) and shown ("capped to 1 by performance
      profile low (configured 8)") — the cap is recorded and reported only when it actually
      reduced the configured workers (never "capped" for low + 1 or balanced + 2);
      `miner.configured` no longer depends on the legacy
      `run/miner.args`.
    - Mining display (F035, F036, F086, F089): the Thermal Protection card is rendered from the
      service's own guard state (Not mining / Paused (<reason>) / OK / waiting) with the
      effective limit and "—" for missing telemetry (never 0 °C; `manager.state` writes null
      for a reading that does not exist yet instead of -1, and the dashboard ignores negative
      readings); hashrate is reported only
      while the miner runs and its last status line is fresh (≤ 60 s, line timestamp else file
      mtime), `history_point` records no hashrate for stopped samples, the Hashrate History
      chart plots only running samples and uses the adaptive H/s·KH/s·MH/s axis, and stopped
      counters are labelled **last run**. The CPU-priority and 2-s guard claims are replaced
      by the truth (mining shares the CPU; guard evaluated every 2 s but telemetry sampled
      every 30 s). The classic page names `run/miner.json`, formats hashrate adaptively, shows
      the enabled/paused state, shares and pending-restart note and hides its Log out link in
      the app.
    - Staking/bonds (F021, F022, F074): bond states are classified from the CLI's leading label
      (exitable → "Exitable — ready to withdraw", exited → "Exited", unstake requested →
      "Unbond request submitted" with no Unbond button, ejected → "Ejected" with Unbond still
      available, slashed → "Slashed", exiting/unlocking → "Unbonding"); totals, the overview
      donut and the bonds page use separate Exitable/Exited/Ejected/Slashed buckets; fixed-term
      bonds parse again (the term regex expected a second "term"). A valid empty bond list is
      stored (`parseBonds().empty`) so **No bonds yet** is reachable and the CLI is not re-run.
      New tenth native patch `patches/upstream-wallet-claim-binding-pairing.patch` loads the
      paired voter's keys at staking-daemon start, refreshes them at the top of `step_until`
      and lazily in `claim_binding` (first attestation uses the paired voter's weekly key;
      unit test `the_first_step_binds_the_claim_to_the_paired_voters_weekly_key`, whose
      `pairing-stale` case drives a real `step_until` after a key rotation and fails if the
      `step_until` refresh hunk is removed).
    - Navigation/UI (F001, F010–F013, F015, F051, F053, F054): `window.z0Back()` is the Android
      Back bridge called by `DashboardActivity.onBackPressed` (menu → dialog → wizard step back,
      never exits with the wizard open → previous tab/sub-page → Overview; false at the top
      level); in the app the Log out and classic-dashboard links are hidden, in-app `/logout`
      is intercepted as a reload and the device cookie is re-applied on resume when missing.
      The Wallet More menu is no longer clipped by the hero (overflow visible; menu opens
      downward, hit-testable); wizard step 4 Show token / lock switch update the wizard itself
      and the switch toggles both ways; wizard step 1 states the fresh-install one-day
      2,880-block Storage Saver default and the seven-day 20,160 opt-in; wallet-mode /
      performance / wizard wallet choices are semantic radio buttons, icon buttons have
      aria-labels, touch targets are ≥ 40 px (switches have an enlarged hit area; status-chip
      buttons and checkbox labels included), the active
      bottom-nav item carries aria-current; WCAG AA contrast tokens (`--dim`, light `.ok` and
      the deep emerald/red/amber/blue variants for every status colour used on text in the
      light theme); System → Device also states the one-day 2,880-block fresh-install default;
      the missing `i-circle` icon is added; stale version strings (replay banner, "v2.2.0
      APK") and the USER_GUIDE / FEATURE_INVENTORY onboarding, navigation and inventory rows
      are corrected. F052 was already fixed in WP2 C2 and is pinned by contract checks.
    - Tests: dashboard Rust 117 → **125** on Windows (130 unix expected; not run on the Windows
      host), updater 12; Java `WP3HelpersTest` (MinerActive) 30 new checks (others unchanged:
      367 / 63 / 106 / 102 / 97 / 204); Android hardening contract 958 → **1130**; API smoke
      328 → **370**; UI self-test 478 → **527** (+48 WP3 steps and 1 WP3 review-fix step;
      fixture parameters
      `&minerpending=1`, `&minerwaiting=1`, `&minerlastrun=1`, `&minerlow=1`,
      `&minerhist=mixed`, `&bonds=empty`, `&notel=1`; report
      wp2/WP3-fix-selftest-report.json); update simulation 88; v2.2.0 compat 44; update-health 20;
      native 10-patch stack OK with `run_native_tests.sh` (z0-wallet lib 195 on Windows, 207
      with the unix-only tests; os_lock 12, stake_journal 8, vote_duty 8, z0d bin 7);
      Android aapt2/javac rc=0. Docs: README, CONTRIBUTING, USER_GUIDE, TROUBLESHOOTING,
      ARCHITECTURE, FEATURE_INVENTORY, BUILD_GUIDE, MIGRATION_V3, SECURITY, tests/ui/README.

  - WP4 — update tooling, documentation and release hygiene (audit F028, F029, F040–F042, F047–F049,
    F061, F068, F079, F099–F103, F111–F113, F115–F118, F140–F142, F144, F145, F147, F148; branch
    `fix/wp1-safety`, not released):
    - `scripts/update_android.sh`: **F029** the verified flow needs a debuggable test-signed
      build — a non-debuggable release APK or a non-debuggable installed app (`adb shell run-as`
      refused) is refused up front with a clear message; **F040** `--build` removes the stale
      output first, builds with the current `Z0_RELEASE` (`dist/apk/z0node-release.apk` when
      `Z0_RELEASE=1`, else `dist/apk/z0node.apk`), verifies the candidate's mtime against the
      build start and deploys that candidate (`--apk` override; `--deploy` defaults to the same
      release/debug choice) — review fix: `--build` with `Z0_RELEASE=1` is refused before
      building instead of building a release APK the deploy step always refuses;
      **F042** wallet-busy guard before the install steps and again right
      before `pm install -r` (refuses exit 5 while a wallet job is busy — `/api/wallet/busy` —
      or a `z0-wallet`/`pa2-prover`/`sa2-prover` process runs; unreadable busy state fails
      closed unless `--force`, which never overrides a detected busy job); **F028** replay-aware
      health wait (parses `z0d: loading blocks N%` / `height H (replayed R blocks)` / `RPC on
      http`; extends the deadline while the percentage advances or the log is fresh, bounded by
      `Z0_REPLAY_MAX_SECS`; RPC/voter not required during a replay; the service-log check now
      reads from the LAST `service created` line); **F041** an install over an intentionally
      stopped node (`run/stopped`), a low-storage hold (`run/low_storage.flag`) or a user-stopped
      install (`run/user-stopped`) is verified without RPC (installed versionName/versionCode,
      bundled `bin/z0d` hash, v3 migration marker when the service restarts, dashboard) and
      `--graceful` is skipped so a stopped node is never started; **F099** check mode reports
      `check failed for <repo>` and exits 2 when any release feed cannot be fetched/parsed,
      never "Everything up to date". Tests: new `tests/host/test_update_android.sh` (**217
      checks** after the WP4 review fixes; sourced functions against a synthetic device, a fake
      clock for the replay deadline and full-script check mode with a fake curl) and
      `test_update_health.sh` (20) unchanged and green.
    - Update UX (F140 F141 F142 F144 F145 F147 F148 F100): a failed or finished download clears
      `appUpdateDl.busy` so **Download & verify update** is enabled again without a reload
      (F140); create/create-watch/restore jobs already reserve the busy slot (WP1 F065) and are
      pinned through `AppUpdate.statusHasBusyJob`/`updateInstallBlockReason` (F141); a running
      or starting staking daemon does not block the install but the card and the confirmation
      dialog state that installing stops automatic attestations and they must be restarted
      after unlocking (F142); `UpdateInstallReceiver` writes `run/app-update-install.json`
      (`ok`, `status`, `status_name`, `message`, `text`, `at`) and the Updates card shows a red
      **Update not installed** banner for cancelled/failed results, cleared on success or a new
      check/install (F144); `z0-updater` writes reports through a per-process, per-write temp
      name (`.tmp-<pid>-<seq>`) and the dashboard treats a report whose `source` differs from
      the current source as stale (F145); the native installer writes the `run/update.pending`
      marker before the PackageInstaller session, re-checks the busy state before the commit,
      and the dashboard refuses new wallet jobs / daemon start / signing RPC transfers while it
      exists (cleared by the receiver's final result or `NodeService.onCreate`, F147); the
      native guard uses the new tiny `GET /api/wallet/busy` probe (in-memory state, 4 s read
      timeout, one retry, `/api/status` fallback on 404, explicit "Could not verify" wording,
      F148); the verified APK (~48 MB) is deleted after a successful install commit, on a final
      cancel/failure result, when the update source changes and on service start when the
      installed versionCode reached it, and `appUpdatePending()`/`discardAppUpdate()` bridge
      methods re-validate the stored verified update after a reload so **Install update** is
      available without re-downloading (F100; `app-update-install.json`, update.pending,
      `appUpdatePending`, `discardAppUpdate` documented). Tests: updater 12 → **13** (concurrent
      `write_report` test); dashboard Rust 125 → **128** on Windows (**133** unix expected; not
      run on the Windows host); Java `WP4HelpersTest` (AppUpdate busy/outcome/verified helpers)
      **41** checks (35 + 6 F147-review `update_pending_id` parser checks) and
      `WP4InstallGuardTest` (AppUpdateManager.install() on host Android stubs against a loopback
      busy mock) **45** new checks (others unchanged: 367 / 63 / 106 / 102 / 97 / 204 / 30); API
      smoke 370 → **392** (+18 in section 11e + 4 WP4 review-fix `update_pending_id` checks);
      UI self-test 527 → **547** (+15 WP4 steps + 5 WP4 review-fix steps; fixture
      `&install=failed|cancelled|pending|ok`, `&daemon=0|1`; report
      `wp2/WP4-fix-selftest-report.json`, first WP4 run 542 steps in
      `wp2/WP4-selftest-report.json`; the checked-in `selftest-report.json` stays the 527-step
      WP3 report); update simulation 88 → **97** (+9: concurrent updater runs and a source
      change during an in-flight check; the mock server accepts an optional delay argument).
    - WP4 adversarial review fixes (22 confirmed findings, 1 refuted; 2027-01-01):
      `scripts/update_android.sh` — the optional staking daemon (`z0-wallet … staking-daemon`,
      read from `/proc/<pid>/cmdline` through run-as like the app) no longer blocks deploys
      while wallet CLI jobs and pa2/sa2-prover still do; a `--graceful`-stopped node is started
      again when the install-time wallet guard refuses; replay progress is printed to stderr
      while waiting; the busy probe checks the `adb forward` exit status, treats curl 52/56
      through a working forward as "dashboard not listening" (idle), curl 7 / a failed forward
      / an empty or unreadable token as unknown (fail closed) and falls back to
      `GET /api/status` `wallet.busy_job` on HTTP 404 from a pre-WP4 dashboard; `--build` with
      `Z0_RELEASE=1` is refused before building; `--help` prints the whole header; the F028
      replay tests use valid `<100%` progress and a fake clock (removing the deadline-extension
      lines fails 11 checks). In-app install guard (F147 self-deadlock): the install-pending
      marker carries a random nonce echoed by `/api/wallet/busy` as `update_pending_id`
      (`WalletMon::busy_json`); the guard refuses up front when a marker already exists, creates
      its own marker with an atomic exclusive create, ignores `update_pending` only when the
      echoed nonce is its own (busy/busy_job and any foreign/missing nonce still refuse) and
      releases only its own marker; `WP4InstallGuardTest` drives the real `install()`. UI
      (F100 regression): the verified download is discarded only on authoritative evidence (a
      successful report whose APK URL/version differs, or a source change/clear); a failed
      check, a missing report or saving the unchanged source keep it and Install update stays
      available (`appUpdateVerifiedBlock`); the upstream-release banner and update policy now
      say the PC verified flow deploys debuggable test-signed builds only (official releases:
      in-app update or `adb install -r`). CI: the `ui-selftest` job runs on `windows-latest`
      with Git Bash steps (not yet executed on a runner). Privacy scan: the long-form address
      rule flags only non-exempt literals and carries a content-pinned allowlist for the WP3
      synthetic test vectors (clean tree: 0 hits). Docs: `minSdkVersion` badging lines in
      ARCHITECTURE/BUILD_GUIDE, patch-order wording, ROADMAP core versions (3.0.1 only in app
      3.0.3), API.md transport/bridge sync-vs-async accuracy, docs/SECURITY.md PC-side
      deployment bullet, USER_GUIDE "New subaddress", INSTALLATION/TROUBLESHOOTING/
      USER_GUIDE/SECURITY update-script wording.
    - Wallet-job temp secrets (F068): view key, backup + recovery key, voter answer and pairing
      files live in `run/secrets/` (0700 dir, 0600 files) and carry the owning dashboard pid
      (`-p<pid>`); live job progress files are `run/job-p<pid>-<id>.out|.err`; `WalletMon::new`
      sweeps files whose owning pid is gone and any tagged/legacy file older than 24 h, never
      touching a live process's files. Test: `stale_wallet_temp_secrets_are_swept_and_live_files_kept`.
    - Documentation reconciliation (F047–F049, F061, F079, F101–F103, F111–F113, F115–F118):
      ARCHITECTURE (ten-patch stack, upstream pins z0 v3.0.1 / z0-Wallet v3.0.1 / z0-Miner
      v1.0.0 / z0-Voter docs-only, v3 state files `run/migration-v3.json`, `run/core-version`,
      `run/z0d.json.before-v3`, `data/network-superseded-v2`, `run/secrets/`, the v3 retention
      profiles and `POST /api/storage/profile`, the stock-profile OFF behaviour, the 3.0.3 (33)
      / v3.0.1 sample status, targetSdk 28 with the D3 rationale, the full 28-method bridge list
      and the note on the three uncalled compatibility helpers, link to `docs/API.md`);
      **new `docs/API.md`** (complete 42-arm HTTP route table + `POST /login` / `GET /logout`,
      auth/CSRF/limits, the 28 `@JavascriptInterface` bridge methods including the five
      previously undocumented legacy routes); INSTALLATION (one-day 2,880 fresh-install
      profile, `GabaraZ0Node-v3.0.3-release.apk`, update-flow behaviour); USER_GUIDE (v2.2.0
      history labelled, desktop-script and in-app update notes); ROADMAP/SECURITY/CHANGELOG
      (current release v3.0.3, v3.0.x line, v2.2.0 README item moved to its release);
      FEATURE_INVENTORY (Node screen entry, retention-profiles card, New subaddress, v3.0.x
      notes, 547 steps); TROUBLESHOOTING (no "current in v2.2.0", new exit-code/update rows);
      BUILD_GUIDE (targetSdk 28, pristine v3.0.1, current counts); COMPATIBILITY_MATRIX
      (targetSdk 28); tests/ui/README (547 steps, 527-step checked-in report, 392 API checks,
      97 update-sim checks, fixture `POST /api/storage/profile` and `&replay=N`, Java +41
      WP4HelpersTest and +45 WP4InstallGuardTest);
      README/CONTRIBUTING counts and CI status. UI F079: the Settings → Storage profile row is
      rendered from the configured profile (`saverProfileRowHtml`), and the stale "v2.2.0 APK"
      / "z0 3.0.0 core" strings were already corrected in WP3 (F054).
    - CI (F113): `.github/workflows/ci.yml` adds JDK 17, `test_update_health.sh`,
      `test_update_android.sh`, `api_smoke.sh`, `update_sim_test.sh`,
      `test_v220_updater_compat.sh`, the extended shell syntax check and a `ui-selftest` job
      (rustc fixture server + pwsh + preinstalled Chrome); `android-build.yml` runs
      `scripts/secret_scan.sh` over the built binaries/APK and keeps its honest "not yet
      executed" status; headers state that only the v3.0.3 `host-tests` run is recorded
      (run 52732698100) and that the new steps/jobs have NOT run on a GitHub runner yet.
    - Tests: Android hardening contract 1130 → **1360** (WP4 contract section + review-fix
      checks); dashboard `cargo build --locked` ok; `cargo test` 128 (Windows) / 133 unix
      expected; updater 13; Java 367 / 63 / 106 / 102 / 97 / 204 / 30 / **41** / **45**; API
      smoke **392**; UI self-test **547/547**; update simulation **97**; update-health 20;
      v2.2.0 compat 44; `test_update_android.sh` **217**; `bash -n scripts/*.sh tests/host/*.sh
      tests/ui/*.sh` ok; Android aapt2/javac rc=0; `tests/ui/selftest-report.json` unchanged.

## [3.0.3] — 2026-12

Core update (versionName `3.0.3`, versionCode 33): the embedded Z0 core moves from v3.0.0 to
**Z0 v3.0.1**, upstream commit `db20455d3322b3f36a1eb6140b8a008297058d2a` (release archive
`z0-3.0.1-gdb20455-x86_64-linux-gnu.tar.gz`, SHA-256 `1110c197…f549`); `z0d version` /
`getinfo` report `3.0.1 (gdb20455)`. No app behaviour, storage or update-flow change.

- **Upstream z0 v3.0.1 — faster sync, no consensus change** (3.0.0 and 3.0.1 follow the same
  chain): a node that is behind downloads different blocks from several peers at once and
  connects them in order; the block the chain waits for is asked of a second peer after 15 s
  and a peer that sends nothing for 120 s is left out; the payment proofs of downloaded blocks
  are checked on several threads before the blocks are connected; the ids of main-chain blocks
  **1 to 53,000** ship as checkpoints (46,500 in v3.0.0); updated header check for the parent
  chain relay; wallet changes in the z0-wallet crate (`receive`, `scan`, `send`,
  `free_register`, light headers) and the desktop wallet GUI (not built for Android).
- **Android build:** all nine ARM64 binaries rebuilt from the pristine `native/z0` v3.0.1
  snapshot; the six reviewed patches apply unchanged (checked by the build and by CI);
  `Z0D_GIT_DESCRIBE=gdb20455`; `Z0_BUILD_VERSION=3.0.3`; `AssetSync.CORE_VERSION "3.0.1"`,
  `CORE_BUILD "db20455"`; `config/installed-releases.json` pins `z0-Network/z0` v3.0.1 and
  `z0-Network/z0-Wallet` v3.0.1 (`z0-Miner` v1.0.0 unchanged); `native/z0-Wallet` reference
  snapshot updated to v3.0.1. `native/z0-Miner` (v1.0.0), `z0-dashboard`, `z0-updater` sources
  unchanged.
- **Network bundle unchanged:** the 114 files under `app/assets/network/` are byte-identical to
  the `network/` folder of the official v3.0.1 release archive (the same bundle as v3.0.0);
  no migration of data files is needed — the v3 migration for versionCode 33 stages the nine
  binaries, `installed-releases.json` and `core-version.txt` (hash-verified) and restarts the
  node; wallet, voter key/journal, chain data and settings are untouched.
- **Docs/tests:** `docs/RELEASE_NOTES-v3.0.3.md`, README/NOTICE/ROADMAP/BUILD_GUIDE updated,
  UI fixture and sidebar version step now `3.0.3 (33)` / `3.0.1 (gdb20455)`.

## [3.0.2] — 2026-12

Patch release (versionName `3.0.2`, versionCode 32; embedded core unchanged: Z0 v3.0.0,
`3.0.0 (g0647314)`).

- **In-app update fix on Android 12+:** `UpdateInstallReceiver` now starts the installer's
  confirmation screen when the PackageInstaller session answers `STATUS_PENDING_USER_ACTION`
  (the Intent in `Intent.EXTRA_INTENT`, with `FLAG_ACTIVITY_NEW_TASK`). Previously the receiver
  only logged the status, so after *"Android is asking you to confirm the update…"* the system
  dialog never appeared and the update stayed pending (first seen on the test tablet, Android 16,
  updating 3.0.0 → 3.0.1). The receiver that handles an install belongs to the installed app, so
  devices on 3.0.0/3.0.1 install this one release from the APK file or `adb install -r` once;
  from 3.0.2 onward in-app update works. No other change to the update checks.
- **Docs/tests:** `docs/RELEASE_NOTES-v3.0.2.md`, README current release; no source/test changes
  beyond the receiver (Java helpers 86, StoragePolicy 57, AssetSync 71, UI self-test 314/314,
  API smoke 189, update simulation 45, update health 18, dashboard 48, updater 4, v2.2.0
  updater compatibility 44 unchanged); privacy scan on the committed tree, binaries and release
  APK.

## [3.0.1] — 2026-12

Patch release (versionName `3.0.1`, versionCode 31; embedded core unchanged: Z0 v3.0.0,
`3.0.0 (g0647314)`). Fixes the restore-on-fresh-install flow and cleans up the app's navigation.

- **Restore app backup on a fresh install works again:** z0d is started with `--voter` and
  creates a new voter identity by itself (`z0-voter init`: `voter.key`, an empty `voter.json`,
  a header-only vote journal) within seconds of the first start, before the dashboard can offer
  **Settings → Backup & recovery → Restore app backup**. `BackupZip.isFreshInstall` counted
  those files as existing voter data and disabled the restore (the first-run wizard's
  "Restoring an existing installation?" card and the Settings card showed "only on a fresh
  installation (existing wallet or voter data found)"). A never-used auto-created identity
  (nothing issued or counted in `voter.json`, no vote record in the journal) now still counts
  as a fresh installation; an identity that has issued/counted session keys or voted never
  does, and any wallet file still makes the installation non-fresh.
- **Restore finishes the job:** after restoring, the installation is always marked non-fresh
  (`run/install.json`), a backup without a Storage Saver decision gets the neutral
  `run/saver.auto.json` (restored old backups can never auto-arm Storage Saver), a restored
  `data/z0d.json` goes through the same upgrade rules as an in-place upgrade (2.2.0 stock with
  no prune keys keeps its 40,320-block checkpoint-only retention instead of falling to the
  one-day default), and the service is asked for a graceful node restart (the `run/ctl` file) so
  the restored RPC token, p2p identity, voter identity and configuration take effect. The app
  waits for the restarted dashboard before reloading the page with the restored token
  (`BackupZip.restoreWithNames`, `BackupManager`, `DashboardActivity`).
- **Navigation cleanup:** the Android-native top toolbar above the dashboard (the
  **‹ Node screen** and **Reload** buttons) is removed. The native Node screen is now the last
  sidebar entry, **Node screen**, directly below **System** and in the same style as the other
  sidebar items (`Z0Native.openNodeScreen`); on phones, where the sidebar is hidden, it is
  also at **System → Services → Open node screen**. **Reload** moved into the native Node
  screen as **Reload control panel** (it brings the dashboard to the front and reloads the
  page). Unsupported-CPU devices get an **Open node screen** button on the start screen.
- **Tests:** host Java helpers 86 checks (+15: pristine auto-created voter identity, used
  identity never fresh, restore over it, `restoreWithNames`); UI self-test 314/314 (+7: wizard
  restore card with a fresh identity, Node screen sidebar entry position/style/bridge call,
  System → Services button, hidden in a PC browser); API smoke 189, update simulation 45,
  update health 18, dashboard 48, updater 4 and the v2.2.0 updater compatibility 44 unchanged.

## [3.0.0] — 2026-12

Z0 core v3.0.0 update (versionName `3.0.0`, versionCode 30). See `docs/RELEASE_NOTES-v3.0.0.md`
and `docs/MIGRATION_V3.md`.

- **Core:** embedded Z0 upgraded from v2.0.0 to official **Z0 v3.0.0**, corrected build
  `06473144918d9bb972201fb76bb689c952ef7697` (the first `970f6fa` build could hang at "loading
  blocks" on a node keeping only recent proofs). `z0d`, `z0-wallet`, `z0-wallet-rpc`,
  `z0-voter`, `pa2-prover` and `sa2-prover` rebuilt from that source; `z0d` reports
  `3.0.0 (g0647314)` (`Z0D_GIT_DESCRIBE=g0647314`). Miner stays on `z0-Miner` v1.0.0; desktop
  wallet reference snapshot updated to `z0-Wallet` v3.0.0; voter docs snapshot unchanged.
- **Network bundle:** official v3.0.0 `network/` (114 files): adds suite 5
  `payment-suites/pa2-main-d2w` and `pa2-test-d2w` (24 new files); the 90 existing files
  (genesis.json, suites, epoch roots) are byte-identical to 2.2.0.
- **Upstream v3.0.0 rules now embedded (by height):** suite 5 at block 60,480 (suite 4 until
  80,640), free short-address registration, seven-epoch claim window, weekly voting keys,
  participation-weighted claims at 63,360, emission reset at 72,000.
- **Safe asset migration (new `AssetSync` + `NodeService.ensureMigratedV3`):** stage every
  binary/network file as `*.v3tmp`, verify SHA-256 against bundled manifests
  (`bin/SHA256SUMS`, `network-manifest.txt`, `network-legacy.txt`), atomic rename, post-verify,
  then mark `run/migration-v3.json` complete; resumable; defers below 256 MB free; waits for a
  wallet operation; stops node/voter/dashboard/miner gracefully first; blocks on unknown
  modifications without changing anything; cleans stale `.new`/`.v3tmp`; refreshes
  `data/installed-releases.json` and writes `run/core-version`. Never touches `blocks.z0`, the
  voter directory/journal, wallets, backups or settings.
- **Legacy config migration (`data/z0d.json`):** the v3 parser's `deny_unknown_fields` is
  extended to accept Gabara's `prune_without_finality` and `statements_cache_mb` explicitly;
  existing Storage Saver (20160 + 256 MiB) and archive configs keep their meaning; custom
  depths get `prune_without_finality: false`; stock / opt-out installs get the 2.2.0 stock
  retention (`prune_depth 40320`, checkpoint-only); unrelated keys kept; backup
  `run/z0d.json.before-v3`.
- **First-replay handling:** the watchdog reads `z0d: loading blocks N%` from the z0d log,
  suppresses RPC-unreachable and stall restarts while a replay makes progress, and reports
  real progress (`replay_active`, `replay_percent`, `replayed_blocks`, `core_version`,
  `core_running_version`) in `run/manager.state`; the native screen and dashboard show
  "Replaying saved blocks N%".
- **Storage patches rebased on v3.0.0:** `android-v3-storage.patch` (Android `fallocate` hole
  punching on whole file-system blocks, probe gate, actual released-byte counting,
  `--prune-checkpoint-only` and legacy keys), `android-statements-cache.patch`,
  `android-v3-storage-tests.patch`; `android-prune-punch.patch`/`android-prune-hardening.patch`
  retired (journal recovery and digest-form replay are upstream in v3.0.0). Lock fallbacks,
  owner-binder and dry-run patches rebased (`stake_preview` test adapted to v3's Wallet API).
- **Dashboard:** v3-aware prune-policy parsing and banners, compiled checkpoint 46,500, default
  depth 2,880, `prune_checkpoint_only` status fields, core version / running core version /
  replay fields; Storage Saver OFF writes the stock retention profile instead of removing the
  keys; fresh-install auto arms the one-day profile (2,880 + 256 MiB cache), installs that
  already activated keep 20,160; new **Storage retention profiles** card and
  `POST /api/storage/profile` (`one-day`, `seven-day`, `stock`) with explicit confirmations;
  read-only node proxy additionally allows `getparticipation`, `getfreeregistration`,
  `getstakepool`; app and embedded core versions shown separately.
- **Tests:** host Java tests extended (`AssetSync`/`ReplayLog`, 71 checks); dashboard tests
  rewritten for v3 profiles (48 pass); UI self-test fixtures and 6 new checks (307/307);
  API smoke and update simulation updated; pruning-gate regression test in
  `android-v3-storage-tests.patch`.

## [2.2.0] — 2026-12

First official public release (versionName `2.2.0`, versionCode 29, tag `v2.2.0`, repository
`gabara88/gabara-z0-android`; signed with the project's production release key, certificate
`12b961d3…0f02`, package `com.gabara.z0node` unchanged). Replaces the v2.2.0-rc11 release
candidate; every rc11 feature below is included.

- **Public disclaimer** at the top of the README and the release notes: experimental software,
  independently developed and unaffiliated with the official Z0 development team, tested on the
  author's devices only, test with an empty wallet, keep secure backups, use at your own risk.
- **Official release configuration:** versionName `2.2.0`, versionCode `29`, tag `v2.2.0`,
  standard latest GitHub release (no RC / pre-release designation); production signing key and
  package identity preserved; build defaults (`Z0_BUILD_VERSION` 2.2.0), issue template, About
  and App Build wording updated; docs and the `SECURITY.md` version table moved to 2.2.0.
- **In-app updates for future releases** (progression `2.2.1`, `2.2.2`, `2.3.0`): automatic
  check every 12 h plus manual **Check for Updates**; the Gabara App Updates card now shows the
  available version, release notes, **download size** and update package; APK integrity
  (SHA-256), package name, signing identity and a strictly newer versionCode are verified before
  installation (`AppUpdate.isNewerVersionCode` / `sameCertSet`); an in-app confirmation dialog
  and Android's installer confirmation are required; wallet, voter key/journal, chain data,
  settings and Storage Saver settings are preserved; downgrades and incompatible builds are
  refused; installation is blocked while a wallet operation is active (UI guard
  `updateInstallBlockReason` plus a native loopback `/api/status` `wallet.busy_job` check in
  `AppUpdateManager`); default source `gabara88/gabara-z0-android` unchanged.
- **Update test coverage:** updater unit tests for simulated standard releases v2.2.0 / v2.2.1 /
  v2.2.2 / v2.3.0 (offered forward, never as a downgrade, size/notes/assets); 15 new host Java
  checks — versionCode, signer-set and busy-job update gates plus install/Storage Saver backup
  state (71 checks total); self-test updated for
  2.2.0 (29) and a simulated v2.2.1 release with download size, no pre-release chip and a
  wallet-busy install-guard step (301 steps); new `tests/ui/update_sim_test.sh` (45 checks:
  isolated host installation + real updater + loopback mock release API, data files unchanged).
- **Docs and preservation:** README (disclaimer at top, Updates section, release link and
  asset name), ROADMAP, USER_GUIDE, INSTALLATION, PRUNING, ARCHITECTURE, TROUBLESHOOTING,
  FEATURE_INVENTORY, BUILD_GUIDE, SECURITY.md, docs/SECURITY.md and tests/ui/README updated;
  README animated wallet-eye GIF and donation address unchanged. App screenshots and dashboard
  captures are **not** published in this repository: the fixture capture tooling stays in
  `tests/ui/` and writes to a local, git-ignored `screenshots/` folder.
- Tests: dashboard Rust 45, updater 4, API smoke 174, UI self-test 301, host Java helpers 71 +
  StoragePolicy 57, update-health 18, update simulation 45; privacy scan 140 checks, 0 hits.

- **README main page screens (v2.2.0):** the README main page shows a small curated set of app
  screens — Storage Saver (active), the Staking Daemon card, System → Resources, System →
  Services, Staking & Voting → Voting, Settings → Appearance, System → Device (tablet portrait)
  and Node & Storage → Storage (phone). All are fixture captures with fictitious demo data and
  none shows wallet balances or addresses; the full capture set stays local and git-ignored.

## [2.2.0-rc11] — 2026-12

- **GitHub release preparation.** Recommended free internal storage raised to **60 GB or more**
  for an unpruned node — requirements grow as the blockchain grows — in the README, docs, the
  dashboard Device page and the first-run wizard; the runtime storage-guard thresholds
  (30 / 20 / 10 / 5 GiB warnings, graceful stop below 5 GiB, resume at 8 GiB) are unchanged. The
  in-app update checker (**Settings → Updates**, automatic check every 12 h) now defaults to the
  project's GitHub repository `gabara88/gabara-z0-android` when no update source has been saved:
  a saved repository overrides it, and **Clear** disables checks until a source is entered again
  ("Update source not configured."). Official z0 upstream releases stay separate.
- **Automatic Gabara Storage Saver for fresh installations.** A fresh install records once that
  no data directory existed (`run/install.json`), arms automatic mode (`run/saver.auto.json`),
  shows **Waiting for initial sync**, and applies `{"prune_depth":20160,
  "prune_without_finality":true,"statements_cache_mb":256}` to `data/z0d.json` only after the
  node has been genuinely caught up (running, RPC ok, height > 0, outbound peer, fresh tip ≤ 600 s,
  not stalled) for a sustained 600 s with the height advancing (gaps over 180 s reset it). One
  controlled graceful restart is requested via `run/ctl` only when safe — deferred while a wallet
  operation is busy, a voting duty is recent, the node is user-stopped or storage-paused; at most
  two attempts (300 s confirmation window, 120 s minimum interval) then an error instead of a
  loop. Existing installations and custom `z0d.json` storage settings are never changed
  automatically. A user disable is permanent.
- **Permanent ON/OFF switch** in Settings → Storage, Node & Storage → Storage and Node & Storage
  → Pruning, with five coloured statuses (🟢 Active, 🔵 Waiting for initial sync, 🟡 Activation
  pending, ⚪ Disabled, 🔴 Error), the irreversible-removal warning and explicit enable/disable
  confirmations (`POST /api/storage/saver`).
- **Honest storage figures.** The hardcoded 6,500 MB/day fallback was removed. During the initial
  sync measured growth and lifespan show “Calculating after synchronisation” (“Waiting for node”
  when offline); afterwards measured physical (allocated) growth and lifespan are used. The
  Storage Saver card shows Available storage, Physical blockchain size, Actual space reclaimed,
  Measured daily growth, Estimated remaining lifespan, Storage Saver status, Statements cache,
  Prune passes reported, Logical growth and Optimised growth (labelled projection, not measured);
  figures are never added together.
- **Launcher icon, theme and name.** Adaptive launcher icon (black background, turquoise ring,
  white G; monochrome layer for themed icons), dark `AppTheme`, launcher name **Gabara Z0**
  (application label Gabara Z0 Node). `build_apk.sh` compiles `app/res/` with `aapt2`.
- **Redesigned native startup screen** (`MainActivity`): dark cards for node status,
  synchronisation (same caught-up rule), storage (with “Calculating after synchronisation”),
  battery temperature and background operation; actions Open control panel / Start node service /
  Stop all services; collapsed **Advanced** section (device, ABIs, PIDs, RPC, loopback URL,
  hidden-token note, `adb forward`, log paths).
- **Mobile Settings navigation list** (≤ 1023 px): full-width aligned rows with consistent icons;
  tablet landscape and desktop keep the wrapped pill row.
- **First-install wizard flicker fix:** status polling no longer rebuilds the wizard, dialogs
  restore it, the current step and completion are remembered locally (`z0wiz` cookie, never
  secrets), duplicate wizard starts are refused.
- **Privacy tooling:** `scripts/secret_scan.sh` extended with TAR/TAR.GZ/GZ/XZ/BZ2 and nested
  archives, image metadata, UTF-16 text, personal-term lists and whole-project (`--all-files`)
  scanning; helpers `scan_image_meta.pl`, `utf16_extract.pl`, `find_archives.pl`.
- Tests: dashboard Rust 45, UI self-test 300, API smoke 174, host Java helpers 56 + StoragePolicy
  57, update-health 18, updater 4; screenshots and layout checks from fictitious fixtures.
- **Documentation, CI and licensing cleanup (final RC11 publication pass):** corrected the
  RAM/storage requirements across the docs (4 GB minimum, 6 GB recommended; free-storage
  guidance raised to 60 GB or more in the GitHub release preparation entry above; ≈ 6–6.5 GB/day
  unpruned), recorded the measured tablet results separately from
  model projections in `docs/PRUNING.md`, replaced the README Storage Saver example with the
  rc11 screenshot (ON/OFF switch, Active), refreshed stale architecture/feature/build/
  troubleshooting statements and test counts, added the updater's Rust crate licences to
  `NOTICE`, fixed the GitHub build/CI workflows and made the privacy scanner public-ready.

## [2.2.0-rc10.3] — 2026-12

- Privacy hardening of the build: `scripts/android_env.sh` remaps builder paths out of all nine
  native binaries (no personal path strings remain), binaries are stripped of symbols, debug
  sections and compiler comments, build scripts refuse to package a binary with personal paths,
  `scripts/secret_scan.sh` scans binaries, APK contents, nested archives and tracked files, and
  `Z0_RELEASE=1` produces a non-debuggable release-signed APK with passwords passed via
  environment variables. No app or UI behaviour change. Test fixtures use fictitious data only.

## [2.2.0-rc10.2] — 2026-12

- **Gabara Storage Saver** name and calm running-node status card (Active / Activation pending /
  Disabled / Error with network finality reported separately), measured-vs-projected storage
  figures, expandable “How pruning affects recovery”.
- Animated **wallet status eye** in the hero ring (open only while spending is confirmed
  unlocked; closed with the white G when locked, disconnected or attestation-only).

## [2.2.0-rc10.1] — 2026-12

- Persistent wallet-operation progress card: live elapsed timer, device-measured ETA, stage
  chips, multi-bond counters, genuine progress bars, persistence across navigation/refresh,
  paused-daemon label, duplicate-submission guard and automatic refresh after completion.

## [2.2.0-rc10] — 2026-12

- **Wallet payment fix:** the hot-wallet RPC attaches the d2 owner binder so incoming payments
  alongside staking claim notes are received (`patches/upstream-wallet-rpc-owner-binder.patch`).
- **Dry-run safety:** `stake --denomination --dry-run` is a true preview; send dry-runs do not wait
  on the prover slot; fixed-term unstake dry-run is a preview
  (`patches/upstream-wallet-dry-run-safety.patch`).
- Send/Stake dialogs require a matching Preview before Confirm and state why Confirm is disabled;
  live job progress, prover-readiness card, wallet sync-health banner.
- Storage accounting: measured physical growth/lifespan, prune-eligibility card, production
  pruning opt-in through `data/z0d.json` with explicit user control.

## [2.2.0-rc9] — 2026-12

- **Bounded statements cache** (`patches/android-statements-cache.patch`, `--statements-cache-mb` /
  `statements_cache_mb`; off by default): caps the statements index, drops the oldest entries
  first, rebuilds misses from `blocks.z0`.
- Storage optimisation card: pruning status, cache usage/limit, reclaimed bytes and measured
  growth vs projections.

## [2.2.0-rc8] — 2026-12

- Storage accounting v2: allocated (`st_blocks`) sampling, forecast states, time-to-safe-stop
  countdown, physical growth chart.
- **Prune hardening patch** (`patches/android-prune-hardening.patch`): finish a pending prune
  journal at the start of every pass, retry transient hole-punch probe errors, restore pruned
  losing-branch bodies from stored digests on reorg replay, add the default-off
  `--prune-without-finality` option.
- Battery/thermal/power display fixes.

## [2.2.0-rc5 … rc7] — 2026-12

- rc5: in-app dashboard as the launcher with the native node screen beside it; Settings → Access
  & security (256-bit tokens for fresh installs, show/copy/regenerate, device-lock protection,
  Stop all services); 5-step first-run wizard; mining hashrate parser fix and in-place log
  handling; Gabara App Updates (GitHub Releases source, checksum/signature/version verification,
  PackageInstaller); encrypted full-app backup/restore; release-signing build path.
- rc6: Wallet → My address modal — Copy full address, Copy short address, full QR code view.
- rc7: Available balance strip in the Send Z0 and Stake Z0 dialogs.
- rc4: About the Developer (“Made by Gabara”, public donation address), header brand “Gabara z0
  Node”, hardware detection, System → Device page, manufacturer background
  guides, Settings → Performance profiles; sub-tabs wrap on narrow screens.

## [2.2.0-rc1 … rc3] — 2026-12

- Dashboard v7 redesign: dark-first premium theme with optional light theme, eight sections
  (Overview, Wallet, Staking & Voting, Rewards, Mining, Node & Storage, System, Settings),
  collapsible sidebar, mobile bottom navigation, charts from one-minute telemetry samples,
  searchable log viewer, address book, bonds cache.
- Restricted-signing automatic-attestation daemon (consent + fresh authentication; spending
  locked while it runs), session login with CSRF/Origin checks, fresh re-authentication window.
- rc2: watchdog/duplicate-process fixes and adoption of a running staking daemon across a
  dashboard restart; rc3: expandable details stay open across refreshes.

## [2.1.0-rc1] and [2.0.0-rc1] — 2026-12

- Initial integrated Android node, voter, dashboard and proof-pruning backend (v2.0.0-rc1).
- Dashboard v6, wallet modes (voting-only / full local / external watch-only), voter pairing,
  QR scanning (ZXing core), backup/recovery phrase/view-key export, rewards and mining pages
  (v2.1.0-rc1).
