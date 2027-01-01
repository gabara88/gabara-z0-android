# Upstream-compatible patch: machine-readable stake plans and results (`stake --plan-json`, `--result-json`, `--max-fee-atoms`)

Patch: [`upstream-wallet-stake-json.patch`](upstream-wallet-stake-json.patch) (5414 lines, 292195
bytes, sha256 `122905c7b3f89fc432bda63c2cbc9fe32d664d5a04b06e909da45346b8f6c2c6`; applies with
`git apply -p1` at the root of the z0 source tree). It is the **11th** patch of the stack, applied
after `upstream-wallet-claim-binding-pairing` (CI order); `git apply --check` was verified on a
fresh ten-patch tree and on a pristine archive with all eleven patches applied in CI order
(`logs/gen-patch.log`). Wallet-only and docs-only: no `z0-node`, `z0-ledger`, `z0-stake`,
consensus, `Cargo.toml`/`Cargo.lock` or Android change; no secrets, tablet paths or app-specific
changes. Integrated in the v3.2.0 completion candidate (11th patch, applied last by `scripts/build_android.sh`, in the CI/host-test stack, and covered by the default `stake_preview`/`stake_dry_run`/`stake_run` native tests).

## Files

| File | + / - |
|---|---|
| `crates/z0-wallet/src/stake.rs` | +1626 / -72 |
| `crates/z0-wallet/src/bin/z0-wallet.rs` | +359 / -52 |
| `crates/z0-wallet/src/stake_prover.rs` | +123 / -28 |
| `crates/z0-wallet/src/stake_daemon.rs` | +9 / -6 |
| `crates/z0-wallet/src/consolidate.rs` | +63 / -3 |
| `crates/z0-wallet/src/send.rs` | +11 / -2 |
| `crates/z0-wallet/tests/stake_preview.rs` | +963 / -13 |
| `crates/z0-wallet/tests/stake_dry_run.rs` | +668 / -0 |
| `crates/z0-wallet/tests/stake_run.rs` (new) | +746 / -0 |
| `docs/wallet.md` | +99 / -0 |

(`git diff --stat` in `logs/patch-stat.txt`: 10 files changed, 4667 insertions(+), 176
deletions(-).)

## Purpose

`z0-wallet stake` (and its `--dry-run`) only printed human text: no fee, input, change or note
availability in `--amount`/`--resume` modes, no total fee, and no machine-readable result (no
preparing-payment id, no bond stake id, no reference height). An automation layer could only
parse English tokens and could not cap what a stake would pay. Patch 11 adds three flags to
`stake` (all existing flags and behaviour are unchanged when they are absent):

* `--plan-json <PATH>`: the **plan** as JSON (exact integer atoms), written atomically (0600 on
  unix) for `--dry-run` previews and real runs **before anything is signed, queued, proven or
  submitted**.
* `--result-json <PATH>`: the **result** as JSON, written atomically at completion (success or
  error) and after every accepted or unconfirmed submission (`phase:"in_progress"`,
  `complete:false` write-through, so a crash leaves the ids on disk).
* `--max-fee-atoms <ATOMS>`: refuse any plan whose total fee exceeds the cap, before proving or
  signing, and enforce the same cap before every proof during the run.

### Preview equals execution

Both the planner (`stake::plan_stake_queue`, `stake::plan_single_bond`) and the run
(`stake::run_stake_queue_report`) take their decisions from the same pure function,
`stake::next_queue_step(wallet, info, fee, send_fee, max_inputs) -> QueueStep`
(`Bond` / `Merge` / `Prepare` / `Wait` / `Empty`), and from the same input chooser,
`stake::plan_bond_note_inputs` (used by `prepare_bond_note` too). `QueueStep::Prepare` carries
the chosen input notes, `fee_floor_atoms`, `payment_fee_atoms = send_fee + floor(inputs -> 2)`
and `change_atoms`; the run builds the payment from exactly those notes
(`prepare_bond_note_from`), asserts `prepared.fee == payment_fee_atoms`, and pays the planned
fee. The planner simulates `next_queue_step` on a cloned wallet: each `Prepare` spends its
inputs and adds the to-self note plus change, each `Merge` runs the same
`plan_for_payment_with_floor` rounds as `consolidate_for_payment` (up to `max_rounds`), each
wait resolves pending "stake preparation" payments / immature exact notes and makes the
simulated notes spendable. `plan.notes_after_atoms` is the sorted list of unspent, unlocked
notes after the simulated run; `remaining_after_atoms` is its sum.

**Bug fixed with the same helpers:** with a nonzero `--send-fee`, `single_bond_input`,
`merge_needed` and the merge `cover` used `need + max(send_fee, floor)` instead of
`need + send_fee + floor(shape)`, so a note in `[need + max(...), need + send_fee + floor)`
passed the gate and then failed in the payment builder ("the chosen notes do not cover
amount + fee"). They now use `need + send_fee + floor(shape)` (checked arithmetic).

**Lost `submitbond` answer:** `create_bond_timed` now calls `rpc.request("submitbond", ...)`
instead of `rpc.call`: `CallFailure::Unreachable` errors as before, `CallFailure::Answer`
(non-`WrongEpoch`) errors as before, and `CallFailure::Lost` records the bond like an accepted
one (BondEntry, pending spend, keystore, claim watch) under the locally computed
`z0_node::staking::stake_id` of the submitted transaction, with `unconfirmed = true`; a notice
names the lost answer and the expected id. The registry (`getbonds` by commitment) confirms it
later, as the tests show.

**Confirmed pre-submission failure and the stale stake queue (v3.2.0 remediation):**
`StakeRunReport.submission_attempted` is set only once a `submitbond` was accepted or its
answer lost, or a preparing/merge payment was accepted or unconfirmed (never serialized).
`run_stake_real` snapshots the queue before a `--amount` run queues its bonds; on an error
with an empty report and `submission_attempted == false` it restores that queue and saves the
wallet (`stake::restore_stake_queue_after_clean_failure`), then writes `phase:"error_before_submit"`.
A clean failure therefore no longer leaves a stale queue entry that blocks the next automatic
prepare. Any accepted or lost submission keeps the queue untouched, reports `phase:"partial"`
and the caller must reconcile before another attempt; a plain `--resume` keeps its existing
queue after a clean failure; if the rollback save itself fails the phase is `partial` (never a
false clean/cleared claim). `submitbond` uses `rpc.request` so `CallFailure::Lost` is recorded
unconfirmed under the expected stake id as before; `Answer`/`Unreachable` remain confirmed
non-submissions for the rollback decision.

**Dev-native proof precedence (v3.2.0 remediation; security-review hardened):** `stake_prover.rs`
has a chain-scoped gate. `chain_allows_dev_native(chain)` reads the network name from the padded
chain id and is true only for a non-empty UTF-8, non-mainnet dev network name (never for main,
test or an unknown chain), and `dev_native_transport(info, dev_network)` requires both that
dev-chain check and the node's `dev-native` verifier capability. Only when both hold does the
wallet use the dev-native raw transport and suite 1 before consulting a configured SA2/OpenVM
prover; `require_prover` likewise accepts a dev-native node only on an allowed dev chain.
Main/test wallets (and any chain the wallet cannot positively identify as a dev network) never
take the raw transport even if a node claims `dev-native`, omits the verifier or reports it
disabled, and a configured SA2/OpenVM prover is still consulted for them. `stake_daemon.rs`
applies the same `chain_allows_dev_native` check. A devnet node therefore works with the
dashboard's bundled `--sa2-prover` flags without renaming or removing the prover; OpenVM nodes
still require and use the configured prover. Mainnet consensus, statement checks and proof
verification are unchanged. Unit tests cover dev-native on a dev chain, main/test chains
refusing dev-native even when the node claims it or reports staking disabled, a positive
configured-prover check on a main/test wallet whose node claims dev-native, an OpenVM node
refusing missing prover config, and `chain_allows_dev_native` for main/test/dev/unknown
chains; the stake call sites derive `dev_network` from `chain_allows_dev_native(&wallet.chain_id())`
so empty/NUL names cannot bypass the gate.

**Public staking-claim metadata cache (v3.2.0 remediation):** `bonds --staking-json PATH`
writes `{"version":1,"height":<getstakinginfo height>,"reward_maturity":<blocks>,
"claims":[{"bond":i,"epoch":e,"height":h,"amount_atoms":a}, ...]}` (unspent claim notes sorted,
atomic 0600, no key/opening/address/commitment) so the read-only watch scanner can derive the
immature staking-reward bucket the full view key cannot see. Without the flag `bonds` is
unchanged; the cache never affects planning or signing.

## CLI semantics

* Without any of the three flags, planning is skipped and the code behaves as before (the human
  stdout/stderr of every tested mode is **byte-identical** to the run without the flags; the
  CLI tests compare them).
* `--plan-json` alone computes and writes the plan; `--result-json` alone computes the plan in
  memory (not written) to fill the result's plan-derived fields.
* Dry run (`--amount`, `--resume`, `--denomination`): the plan (if asked) and a dry-run result
  (`ok = plan.executable`, `phase:"dry_run"`, `dry_run:true`, `submitted:false`,
  `fees_paid_atoms:0`) are written; exit 0, except:
  * `--max-fee-atoms` exceeded: exit non-zero (`z0-wallet: fee cap exceeded: ...`), no
    `dry run: nothing created` line printed;
  * `--denomination` with a missing exact note: exit non-zero with the same
    `explain_missing` error as without the flags (the plan says `executable:false`).
* Real run: the plan is written before the wallet queue is changed or anything is signed. If
  the plan is not executable (fee cap or a queue the wallet cannot complete, e.g. insufficient
  funds) and any of the new flags was given, the run is refused **before queueing/signing**
  (exit non-zero, result `phase:"error_before_submit"`, wallet state unchanged apart from the
  legacy read-only prelude's save; no keystore, no submit RPC). A real run whose prelude
  already shortened the queue (`--resume --reconcile-existing`) persists that shortened queue
  as before.
* Refusals before planning with the flags given (new `--amount` over a non-empty queue,
  ambiguous resume, no queue to resume, `--denomination` over a queue): a skeleton plan
  (`executable:false`, `error`, `queue_before`, mode, options; node fields zero / not consulted)
  and a result (`ok:false`, `phase:"error_before_submit"`) are written, the CLI exits non-zero
  with the original message and identical stdout/stderr.
* `--denomination` real run: plan written before `create_bond_timed`; on Ok the result is
  `ok:true, phase:"done"` with `bonds[0]`; on Err `ok:false, phase:"error_before_submit"`.
* Real `--amount`/`--resume` run: `run_stake_queue_report` reports each merge, preparing
  payment and bond; `on_submit` writes the result JSON through after each accepted/unconfirmed
  submission (`phase:"in_progress"`, `complete:false`, `ok:false`); the final write has
  `complete:true`, `ok:true, phase:"done"` on success, or `ok:false` with `phase:"partial"` if
  something was submitted/created before the error, else `phase:"error_before_submit"`. A
  confirmed pre-submission failure of a `--amount` run restores and saves the pre-invocation
  queue (`queue_left` = that queue, or `partial` if the rollback save failed); a run that may
  have submitted something (accepted or lost answer) keeps the queue and is `partial`. A plain
  `--resume` keeps its existing queue on a clean failure.
* `--max-fee-atoms M` (both dry-run and real run): `fee_cap_ok = total_fee_atoms <= M`. The
  refusal message is `fee cap exceeded: the plan's total fee is N atoms, above --max-fee-atoms M`
  (plan) or `fee cap exceeded: C atoms already committed + R atoms for the remaining queued
  bond(s) + F atoms for <what> = T atoms, above --max-fee-atoms M; nothing was proven or
  submitted for this step` (run time, `WalletError::Refused`/`Format`). The cap never raises a
  fee; `--fee` (bond creation fee, default zero) and `--send-fee` (sender fee per preparing or
  merge payment, on top of the chain floor) are fixed values. At run time `FeeBudget` checks,
  before each merge/payment is prepared or proven and before each bond creation:
  `committed (payments submitted + bonds created) + reserved bond fees of the queued bonds not
  created yet + next payment's fee <= cap`; on excess the run stops before proving or
  submitting (the prover closure is not called).
* Files: `store::write_private` (temp file + fsync + rename, mode 0600 on unix), pretty JSON
  with a trailing newline; write errors are reported as `cannot write <path>: ...` (non-zero
  exit, nothing queued/submitted). No passphrase, key, note opening, prover input or mnemonic is
  written (asserted by tests on both documents).

## Plan JSON (`--plan-json`, `version: 1`, `schema: "z0-wallet-stake-plan"`)

Every amount is a JSON integer of atoms. Fields, in document order:

```
version: u32 (1)                    schema: str ("z0-wallet-stake-plan")
mode: "amount"|"denomination"|"resume"    dry_run: bool
chain: str (getinfo.network; wallet network if the node was not consulted)
wallet_network: str                 open_bonds: bool      term_epochs: u64 (0 on open bonds)
max_bonds: usize                    node_height: u64      tip_height: u64
reference_height: u64|null          (the node tip a witness built now would use)
fee_floor: { base_atoms: u64, per_item_atoms: u64, reported: bool }
bond_fee_atoms: u64                 (total bond creation fees = sum of bonds[].fee_atoms)
fee_per_bond_atoms: u64             (--fee, per bond)
send_fee_atoms: u64                 (--send-fee, per preparing/merge payment)
max_fee_atoms: u64|null             fee_cap_ok: bool
queue_before: [u64]                 (wallet stake_queue at entry)
queue: [u64]                        (effective queue: remaining queued + new bonds; denomination mode: [denomination])
bonds: [PlannedBond]                merges: [PlannedMerge]  (all predicted merges, in order)
denomination_atoms: u64|null        (bonds[0].denomination_atoms when exactly one bond, else null)
need_atoms: u64                     (sum of bonds[].need_atoms = sum(denomination + fee))
prep: PrepPlan|null                 (bonds[0].prep when exactly one bond, else null)
prep_required: bool                 (some bond needs a new preparing payment)
exact_note_available: bool          (the first queued bond has a spendable exact note now)
prepared: bool                      (no new preparing payment is needed: every exact note is spendable now or in flight; true for an empty queue)
total_fee_atoms: u64                (bond fees + preparing payment fees + merge fees)
prep_fee_total_atoms: u64           merge_fee_total_atoms: u64
spendable_now_atoms: u64
remaining_after_atoms: u64|null     (sum of notes_after_atoms)
notes_after_atoms: [u64]            (ascending; unspent, unlocked notes after the simulated run)
executable: bool                    error: str|null
plan_digest: str                    (SHA3-256 hex of the approval-relevant fields below)

PlannedBond {
  position: usize, denomination_atoms: u64, fee_atoms: u64, need_atoms: u64,
  prep: PrepPlan, merges: [PlannedMerge],
  prep_fee_atoms: u64, merge_fee_atoms: u64, total_fee_atoms: u64,
  source: "exact_note"|"prepared"|"in_flight"|"missing",
  exact_note: { commitment: str|null, amount_atoms: u64, height: u64 }|null
}
PrepPlan {
  required: bool, in_flight: bool, to_self_atoms: u64, send_fee_atoms: u64,
  fee_floor_atoms: u64, payment_fee_atoms: u64, in_flight_fee_atoms: u64,
  inputs: [{ commitment: str|null, amount_atoms: u64, height: u64 }],
  inputs_atoms: [u64], input_count: usize, input_total_atoms: u64, change_atoms: u64
}
PlannedMerge {
  inputs: [{ commitment: str|null, amount_atoms: u64, height: u64 }], inputs_atoms: [u64],
  input_count: usize, input_total_atoms: u64, amount_atoms: u64, fee_atoms: u64, fee_floor_atoms: u64
}
```

Semantics: `prep.to_self_atoms = need_atoms` (the bond note the preparing payment creates);
`prep.payment_fee_atoms = send_fee_atoms + fee_floor_atoms` with
`fee_floor_atoms = base + per_item * (input_count + 2)` (0 when `required=false`);
`prep.change_atoms = input_total_atoms - to_self_atoms - payment_fee_atoms`; a merge's
`fee_atoms = send_fee_atoms + fee_floor_atoms` and `amount_atoms = input_total_atoms -
fee_atoms`; `total_fee_atoms = sum(bonds[].total_fee_atoms)`;
`bonds[].total_fee_atoms = fee_atoms + prep_fee_atoms + merge_fee_atoms`.
`prep.required=false, in_flight=false`: an existing spendable exact note (`inputs` = that note,
`change_atoms=0`, fee 0). `required=false, in_flight=true`: an immature exact note (its real
commitment and amount in `inputs`, `in_flight_fee_atoms=0`) or an unmined "stake preparation"
payment (`to_self_atoms` = its amount, `in_flight_fee_atoms` = its already-paid fee, `inputs=[]`);
not counted in `total_fee_atoms`. `commitment` is `null` for a note that only exists after a
predicted preparing payment or merge (never a placeholder). Denomination mode never prepares a
payment: `prep.required=false`, `source:"missing"` with the `explain_missing` text in `error`
when the exact note is absent. `plan_digest` hashes version, schema, mode, chain, open_bonds,
term_epochs, fee_per_bond_atoms, send_fee_atoms, queue_before, queue, bonds, merges,
denomination_atoms, need_atoms, prep_required, exact_note_available, prepared,
total_fee_atoms, bond_fee_atoms, prep_fee_total_atoms, merge_fee_total_atoms,
spendable_now_atoms, remaining_after_atoms, notes_after_atoms, executable and error; it
excludes `node_height`/`tip_height`/`reference_height`, `dry_run`, `max_fee_atoms` and
`fee_cap_ok` (so a preview and a real run on the same wallet state hash the same, with or
without a cap that allows the plan).

## Result JSON (`--result-json`, `version: 1`, `schema: "z0-wallet-stake-result"`)

```
version: u32 (1)                    schema: str ("z0-wallet-stake-result")
ok: bool                            error: str|null
phase: "dry_run"|"in_progress"|"done"|"error_before_submit"|"partial"
complete: bool                      (false on the write-through after a submission)
dry_run: bool                       mode: "amount"|"denomination"|"resume"
submitted: bool                     (a bond creation was accepted or went out unconfirmed: bonds[] non-empty)
any_submitted: bool                 (a bond, preparing payment or merge was submitted/created)
plan_digest: str|null
prep: {                             (the first preparing payment, or the planned one)
  payment_id: str|null, txid: str|null, payment_ids: [str],
  amount_atoms: u64, fee_atoms: u64, change_atoms: u64,
  reference_height: u64|null, valid_until_height: u64|null,
  confirmed_height: u64|null,       (always null from the CLI: it does not wait for confirmations)
  status: "submitted"|"unconfirmed"|"not_required"|"in_flight"|"planned"|"not_started",
  required: bool|null, planned_fee_atoms: u64|null, planned_change_atoms: u64|null,
  payments: [PaymentRecord]
}
prep_payments: [PaymentRecord]      merges: [PaymentRecord]
PaymentRecord { id: str (payment id, hex 128), kind: "stake_preparation"|"consolidation",
  amount_atoms: u64, fee_atoms: u64, change_atoms: u64, reference_height: u64,
  valid_until_height: u64, unconfirmed: bool, status: "accepted"|"unconfirmed" }
bonds: [{
  index: u32, id: str, creation_id: str|null, commitment: str,
  reference_height: u64, amount_atoms: u64, fee_atoms: u64,
  epoch: u64, creation_epoch: u64, activation_epoch: u64, unlock_epoch: u64,
  claim_amount_atoms: u64|null, node_fee_atoms: u64|null,
  unconfirmed: bool, status: "accepted"|"unconfirmed"
}]
total_fee_atoms: u64                (fees committed by the run; the plan's total when nothing was submitted)
fees_paid_atoms: u64                (actually committed: bonds + preparing payments + merges; 0 on dry run/refusal)
planned_total_fee_atoms: u64|null   remaining_after_atoms: u64|null
notes_after_atoms: [u64]
queue_left: [u64]                   (report queue after submissions; else the plan's queue_before when nothing was submitted)
```

`prep.payment_id`/`txid` = the first preparing payment's id from `submitpayment` (a payment is
identified by its payment id; `txid` is the same value); `bonds[].id` = the `submitbond`
answer's `id` (the stake-pool id = `z0_node::staking::stake_id`), or the locally computed
expected stake id when that answer was lost (`unconfirmed:true`); `creation_id` =
`BondEntry.creation.id` read back from the wallet after recording; `claim_amount_atoms` and
`node_fee_atoms` = the `submitbond` answer's `claim_amount` and `fee` (null when lost);
`reference_height` = the witness parent height recorded in `BondEntry.creation`; `epoch` = the
answer's `epoch` (else the creation epoch). Nothing else from the run's wallet is exposed.

## Tests (Docker `rust:1.96-bookworm`, isolated copies; see `logs/`)

Workspace: `~/v321-stake-json/work` = pristine `native/z0` archive (pre-remediation branch head) + the ten CI
patches + this patch; `~/v321-stake-json/baseline` = ten-patch tree; `~/v321-stake-json/fresh`
and `~/v321-stake-json/stack11` = apply checks. Scripts: `scripts/*.sh|*.py`.

```
# in the patched tree (cargo --locked):
cargo test -p z0-wallet --lib --test stake_preview --test stake_dry_run --test stake_run --test stake_timing -- --test-threads=1
cargo test -p z0-wallet --test os_lock --test stake_journal --test stake_signer --test stake_history --test vote_duty --test rpc_refresh_save --test vote_journal_recovery -- --test-threads=1
cargo clippy -p z0-wallet --all-targets --no-deps -- -D warnings
```

Results (final source state, `logs/final-tests.log`, `logs/integration-tests.log`):

* `z0-wallet --lib`: **224 passed**, 0 failed (147 s).
* `tests/stake_preview.rs`: **20 passed** (2 existing + 18 new: exact-note plan, same-wallet prep
  from 110 Z0 / 80+50 Z0, nonzero send-fee cover fix, bond fee, one merge (6 x 25 Z0), several
  merge rounds (30 x 5 Z0), multi-bond change reuse, two identical bonds prepared in one pass,
  insufficient funds, fee cap at/one atom below the total, digest stability/coverage, in-flight
  unmined prep, immature exact note, `next_queue_step` + `FeeBudget`, `plan_single_bond` +
  `refused_plan`, result JSON serialization (prep/bond ids, fees, notes, no secrets), dry-run /
  refusal / partial / unconfirmed results).
* `tests/stake_dry_run.rs`: **25 passed** (19 existing unchanged + 6 new CLI tests: exact-note
  plan + dry-run result + 0600 modes + byte-identical stdout; missing-note prep plan, `--fee` /
  `--send-fee` with cap; resume/denomination/refusals; real-run `--max-fee-atoms` and
  unexecutable-plan refusals before queueing/signing; malformed paths; `bonds --staking-json`
  public claim cache with only unspent claims, 0600 mode, no secrets). New lib tests cover the
  claims cache, the queue restore helper, and the chain-scoped dev-native prover gate (dev
  chain only, main/test refuse raw transport, disabled capability falls back to the configured
  prover, `chain_allows_dev_native` main/test/dev/unknown); `stake_run` also
  asserts `submission_attempted` is false for a clean pre-submit refusal and true for a lost
  `submitbond` answer.
* `tests/stake_run.rs` (new, embedded dev z0d with context-bound payment proofs and dev-native
  stake): **2 passed** — (a) 12 reward notes of 9.6 Z0 per wallet: plan predicts 3 merges
  (4 -> 1) + a 3-input preparing payment; execution does exactly that, captures the
  `submitpayment` ids, the `submitbond` id (== expected `stake_id` == `BondEntry.creation.id`),
  reference height, epoch, claim_amount, fee; `on_submit` fires after each merge, the prep and
  the bond; fees and the notes left equal the plan; the bond registers from its commitment;
  (b) runtime `--max-fee-atoms` one atom below refuses before the prover is called (0 prove
  calls, no submitpayment, nothing spent), at the exact total it runs to completion;
  (c) a lost `submitbond` answer (node admitted the bond, answer dropped) is recorded
  unconfirmed under the expected id equal to the node's id, result says `unconfirmed` with null
  claim/fee, and the registry registers it later; and a nonzero `send_fee` run (merges and prep
  pay `send_fee + floor`, executed == planned).
* `tests/stake_timing.rs`: **2 passed**.
* CI lock list (`os_lock` 13, `rpc_refresh_save` 2, `stake_history` 14, `stake_journal` 9,
  `stake_signer` 12, `vote_duty` 8, `vote_journal_recovery` 3): **61 passed**.
* `cargo clippy -p z0-wallet --all-targets --no-deps -- -D warnings`: the patch's code is clean;
  the only lints reported are pre-existing in the ten-patch stack and not in files this patch
  touches: `crates/z0-wallet/src/vote_recovery.rs:602` (`clippy::map_entry`, added by
  `android-journal-safety.patch`), `tests/vote_duty.rs:238`
  (`clippy::needless_borrows_for_generic_args`, modified by `android-lock-fallbacks.patch` /
  `android-journal-safety.patch`), and two `z0-node` lints under the test-hook features
  (`store.rs:404`, `statements.rs:83`, `android-v3-storage` / `android-statements-cache`
  patches). With those allowed, clippy returns 0 (`logs/clippy-wallet-allow.log`).
* `git apply --check` on a fresh ten-patch tree and the full 11-patch stack in CI order:
  OK; the patched files are byte-identical to the work tree (`logs/gen-patch.log`).

## Gaps and notes for the dashboard/UI agent

* **Preparing payment ids are available in the result**: `prep.payment_id`/`prep.txid` (first
  prep), `prep.payment_ids`, `prep_payments[]` with `id`, `amount_atoms`, `fee_atoms`,
  `change_atoms`, `reference_height`, `valid_until_height`, `unconfirmed`, `status`; merge ids
  in `merges[]`. They are the `submitpayment` ids (`gettxstatus {id}` works on them). There are
  no job ids (stake jobs in the dashboard are CLI processes; the CLI result JSON is the record).
* **Bond identity**: `bonds[].id` is the stake-pool id (the `submitbond` answer; expected
  `stake_id` when lost); it is not queryable by `gettxstatus` and is dropped from the wallet
  once the bond registers (`BondEntry.creation` cleared) — the result JSON is the durable
  record. `bonds[].commitment` (hex 128) and `index` are the durable public/wallet identities.
  `claim_amount_atoms` is whatever the node's `submitbond` answer names (the dev fixture
  returned 0 for open bonds), not a wallet value.
* **`confirmed_height` is always null** from the CLI; it does not wait for confirmations. The
  runner can fill it from `gettxstatus {id}` for `prep_payments[].id`.
* **Exit codes with `--dry-run`**: amount/resume dry run exits 0 even when `plan.executable` is
  false (e.g. insufficient funds) unless `--max-fee-atoms` is exceeded; the plan/result say
  `executable:false` with `error`. Denomination dry run exits non-zero when the exact note is
  missing (as before). Consumers must check `plan.executable` / `result.ok`, not only the exit
  code.
* **Level of `--plan-json` before signing**: on real runs the legacy read-only prelude (sync,
  receive, bond refresh, keystore prune/top-up) runs and saves the wallet before planning; the
  plan is computed afterwards on that state and written before queueing (for `--amount`) or
  before `create_bond_timed`. Refused runs (cap/unexecutable) therefore leave a re-saved but
  otherwise unchanged wallet file.
* **`--amount` over a non-empty queue / ambiguous resume**: refused with a skeleton plan
  (node fields zero, `chain` = wallet network, `fee_floor.reported=false`); a bad `--amount`
  value (`parse_amount` error) is refused before any plan/result is written.
* **Multi-bond plans**: `plan.prep` and `plan.denomination_atoms` are null unless there is
  exactly one bond; use `bonds[].prep` and `bonds[].denomination_atoms`. `result.prep` summarises
  the first preparing payment (or `bonds[0]`'s plan when none was submitted).
* **In-flight preparations**: an unmined "stake preparation" payment or an immature exact note
  is waited for; `prep.required=false, in_flight=true`, `in_flight_fee_atoms` is the earlier
  fee, and it is excluded from `total_fee_atoms`.
* **Not compiled here**: `z0-wallet-gui` (slint crates are not in the offline cargo cache and
  crates.io is unreachable from this environment). The patch keeps every signature the GUI uses
  (`run_stake_queue`, `prepare_bond_note`, `consolidate_for_payment_with`, `run_merges_with`,
  `prepare_send_inputs`); `CreatedBond` gained fields only (the GUI reads `made.len()`).
* **Repo integration (done in v3.2.0 completion):** `upstream-wallet-stake-json` is in the
  `PATCHES` array of `tests/host/run_native_tests.sh`, the patch loop of
  `.github/workflows/ci.yml`, and applied by `scripts/build_android.sh` after
  `upstream-wallet-claim-binding-pairing`; `patches/upstream-wallet-stake-json.{patch,md}`,
  `NOTICE`, `docs/BUILD_GUIDE.md`, `docs/ARCHITECTURE.md` and `CHANGELOG.md` list the
  eleven-patch stack, and `run_native_tests.sh` runs `stake_preview`, `stake_dry_run` and
  `stake_run` in its default list.
* Dashboard flow (stake.md section 3): run preview with
  `--dry-run --plan-json run/autostake.plan.json --result-json run/autostake.result.json`,
  validate the plan fields (`version`, `chain`, `mode`, `queue_before` empty for a fresh
  stake, `bonds.len()==1`, `denomination_atoms==100 Z0`, `fee_atoms==F`,
  `prep.to_self_atoms==100 Z0 + F`, `prep.input_total_atoms == to_self + payment_fee + change`,
  `total_fee_atoms == F + prep fees + merge fees`, `executable`), disclose `total_fee_atoms`
  and pass `--max-fee-atoms <approved total>` with `--plan-json`/`--result-json` on commit;
  the watcher reads `result.complete/phase/ok/submitted/prep_payments/bonds` as the
  authoritative record.
