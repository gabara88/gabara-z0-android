# Upstream-compatible patch: read-only wallet dry-run previews and the stake-queue guard

Patch: [`upstream-wallet-dry-run-safety.patch`](upstream-wallet-dry-run-safety.patch) (1824 lines,
sha256 `0845e0b719d6531e5180ea800df392a11848d2888f75c6a1c1988b2c45e67b91`; applies with
`git apply -p1` at the root of the z0 source tree). It touches only
`crates/z0-wallet/src/bin/z0-wallet.rs`, `crates/z0-wallet/src/stake.rs`,
`crates/z0-wallet/src/address_book.rs`, `crates/z0-wallet/tests/stake_dry_run.rs` and
`crates/z0-wallet/tests/stake_preview.rs`, so it applies independently of the four Android storage
patches, of `upstream-wallet-rpc-owner-binder.patch` and of `upstream-wallet-rpc-flush-save.patch`
(CI applies it third, after lock-fallbacks and owner-binder; `scripts/build_android.sh` applies it
second, after owner-binder).

## Bugs (found while fixing the dashboard preview and confirmation flow)

1. **`z0-wallet stake --denomination <D> --dry-run` created and broadcast a real bond**
   (`crates/z0-wallet/src/bin/z0-wallet.rs`, `Command::Stake`, the `--denomination` branch after
   `stake_amount`): the branch called `stake::create_bond_timed` unconditionally and ignored
   `dry_run`. On a wallet that already held a note of exactly `D + fee`, a preview click in the
   dashboard's "Single denomination" mode would prove and submit a real bond. `--amount --dry-run`
   was safe (it returned before the queue/prover), which made the inconsistency dangerous.
2. **Send dry runs waited on (and could block behind) the prover slot** (`Command::Send` and
   `send_many`): `let guard = slot.acquire(...)` ran before `prepare_send_with` even when
   `--dry-run` was set. A dry run proves nothing but could hang for minutes behind a staking
   daemon or another prover holding `prover.slot`.
3. **Fixed-term `unstake --bond N --dry-run` submitted the exit**: in the `!info.open_bonds`
   branch the `dry_run` flag was ignored and `exit_bond_timed` ran (mainnet uses open-ended
   bonds, so this affected fixed-term/dev chains).
4. **Dry-run previews wrote the wallet, the keystore and the address book.** `send` saved the
   wallet after sync/receive and again after building the witness; `send_many` saved it twice
   too; `consolidate_once` saved after sync/receive before it checked the dry-run (no prover
   config); `stake` ran a full write prelude even with `--dry-run` (`refresh_bonds` with the
   keystore prune, `find_bonds_elsewhere` recovery, `top_up_claim_keys`, `w.save`);
   `unstake` called `refresh_bonds` (which prunes the staking keystore) in the dry run as well;
   and send/send_many loaded the address book with `load_or_new`, which rewrites a legacy book
   converted to addresses. A preview must not change any file.
5. **`stake --dry-run` without `--amount` ran the stake queue for real.** The no-amount (resume)
   branch of `stake_amount` never looked at `dry_run`: it went straight to `prover.config()`
   and `run_stake_queue`, proving and submitting the queued bonds (and saving the wallet).
6. **A new `--amount` on top of an unfinished stake queue was accepted silently.**
   `stake --amount 200 --dry-run` with two 100 Z0 bonds queued printed a new-stake plan and
   "dry run: nothing created" without mentioning the leftover queue.
7. **A crash between submitting a queued bond and saving its removal created it twice.**
   `recover-bonds` (and `find_bonds_elsewhere` in `stake` / `staking-daemon`) added the bond
   from the registry but left its entry in `stake_queue`, so resuming the queue created the same
   bond again.
8. **No explicit resume flag and no visible queue.** The queue could only be resumed by a bare
   `z0-wallet stake` (nothing else could tell the dashboard/script "resume"), and neither
   `z0-wallet bonds` nor `stake` said that an unfinished queue existed.
9. **A single-denomination stake was accepted over a non-empty stake queue.** The refusal added
   for bug 6 sat only in `stake_amount`'s `--amount` branch; `stake --denomination D` (preview
   and real) went straight to `preview_bond` / `create_bond_timed`, so the CLI contradicted its
   own amount rule, the docs, the dashboard banner and the fixture.
10. **A legacy drifted queue created a duplicate bond on resume.** An earlier build recovered a
    bond of these keys from the registry (`recover-bonds` / `find_bonds_elsewhere`) and saved
    the bond without removing its queued entry (`stake_queue`). On the current build
    `recover_bonds_reconciling_queue` only reconciles bonds added by its own call, so the
    pre-existing bond was ignored and `stake --resume` created the queued bond a second time.
11. **`recover-bonds` could not drop a stale queued entry** matching a live bond already in the
    wallet (the repair path for bug 10).
12. **The Stake arm's preview was described as running `sync` + `receive` only on a dry run.**
    Both modes run them; only the write prelude (`refresh_bonds` vs `refresh_bonds_preview`,
    recovery, claim-key top-up, save) differs. (Documentation only, fixed in this patch's
    companion text.)

## Fix

* New `z0_wallet::stake::preview_bond(wallet, rpc, denomination, term, fee) -> BondPreview`: checks
  the node's staking enabled/menu/term, requires one spendable note of exactly
  `denomination + fee` (same `explain_missing` message as the real bond), and returns the plan
  (denomination, term/open, fee, need, note height, spendable total, epoch, activation epoch,
  epoch blocks). It only calls `getstakinginfo`; it never proves, queues, writes a keystore or
  submits.
* `Command::Stake` (`--denomination`): while `w.staking().stake_queue` is not empty the branch
  returns `the stake queue still holds N bond(s) from an unfinished stake (...); resume them
  first with --resume (stake --resume). A single-denomination stake cannot be combined with
  resume; finish the queue first` — in `--dry-run` and for real, before any single-bond plan and
  before `prover.config()` / `create_bond_timed` (bug 9; `--resume` itself conflicts with
  `--denomination` in clap). When the queue is empty and `dry_run` is set it calls
  `preview_bond`, prints the plan and `dry run: nothing created, proven or submitted`, and
  returns before `prover.config()` / `create_bond_timed`.
* `Command::Send` / `send_many`: the prover slot is acquired only when not `dry_run`; dry runs
  still build and check the witness and print the plan, then stop before proving/submitting.
* `Command::Unstake`: the fixed-term `--bond` branch handles `dry_run` by printing the bond's
  unlock/exit epochs and returning before `exit_bond_timed`.
* **Read-only previews:** `send`/`send_many` load the address book with the new
  `AddressBook::load_or_new_read_only` (same validation, never writes a converted book) and skip
  both `w.save` calls on `dry_run`; `consolidate_once` saves only when a prover config exists
  (never in a dry run); the `Stake` arm runs `sync` + `receive` in both modes — on `dry_run` it
  then refreshes bonds in memory with `stake::refresh_bonds_preview` (no keystore prune, no
  recovery, no claim-key top-up, no save) and on a real run keeps `refresh_bonds` /
  `find_bonds_elsewhere` / `top_up_claim_keys` / `w.save`; `Unstake` uses
  `refresh_bonds_preview` on `dry_run`. A dry-run preview never writes the wallet **once it is
  in the current format**: opening a wallet file from before v3 (legacy v1 format) still
  performs upstream's one-time v1→v2 file-format upgrade in `store.rs` (a brief `.v1.bak`
  next to the rewritten file) before the read-only preview runs, exactly like any other
  command; this patch does not change the wallet store.
* **Unfinished stake queue:**
  * `Command::Stake` gains `--resume` (`#[arg(long, conflicts_with = "denomination")]`) and the
    two queue-resolution flags `--reconcile-existing` (`requires = "resume"`,
    `conflicts_with = "resume_existing"`) and `--resume-existing` (`requires = "resume"`,
    `conflicts_with = "reconcile_existing"`); `Command::RecoverBonds` gains
    `--reconcile-existing`.
  * `stake_amount` reads the pending queue: a `--amount` while it is non-empty is refused unless
    `--resume` is given (preview and real), naming the queued bonds and the two ways forward
    (`--resume`, `--resume --amount A`); the wording is now "queued bonds whose submitted bond
    is recovered from the registry are removed when you resume". With `--resume`, the queued
    entries get the existing-bond check below; the pending queue is printed before a combined
    `--resume --amount` plan; the no-amount branch prints `resuming the stake queue: N bond(s)
    left` and the plan line `... in N bond(s): ...` and, with `--dry-run`, stops after
    `dry run: nothing created` (before any prover access); when recovery already consumed the
    whole queue it reports `nothing left in the stake queue: N queued bond(s) were already
    submitted and recovered from the registry` instead of an error.
  * **Legacy drifted queue (bugs 10/11):** new
    `stake::live_bonds_matching(wallet, queued) -> Vec<(index, denomination)>` (bonds already in
    the wallet whose denomination is queued and that are live: not exited, not slashed,
    registered or with a submitted creation; sorted by index) and
    `stake::reconcile_queue_with_existing(wallet, existing) -> usize` (drops at most one queued
    entry per existing bond, the same matching as `reconcile_stake_queue`).
    `check_or_reconcile_existing` (used by the resume branch and by `--resume --amount` when
    the queue is not empty):
    - without `--reconcile-existing`/`--resume-existing` the resume is refused in preview and
      for real with "the wallet already holds bond(s) of a queued denomination: #0 100.00000000
      Z0 (registered|pending submission). If the interrupted stake created it, drop the stale
      queued entry with `stake --resume --reconcile-existing` (or `recover-bonds
      --reconcile-existing`); to create the queued bond(s) anyway, pass `stake --resume
      --resume-existing`.";
    - `--reconcile-existing`: a dry run prints `dry run: would remove N queued stake item(s)
      that match bond(s) already in this wallet: #0 ...`, then `nothing left in the stake queue:
      N queued item(s) would be removed` (or `resuming the remaining stake queue: N bond(s)
      left` + the plan) and `dry run: nothing created` without changing anything; a real run
      prints `reconciled N queued stake item(s) with bond(s) already in this wallet: ...`,
      saves the shortened queue immediately, then prints
      `nothing left in the stake queue: N queued bond(s) were already created as bond #0 (...)`
      and returns, or prints `resuming the remaining stake queue: N bond(s) left` + the plan
      and runs the remaining queue;
    - `--resume-existing`: prints `note: the wallet already holds bond(s) #0 ...; creating the
      queued bond(s) anyway (--resume-existing)` and resumes the whole queue as before (dry run
      prints the plan and `dry run: nothing created`).
    `Command::RecoverBonds` computes `live_bonds_matching` before the recovery and, with
    `--reconcile-existing`, calls `reconcile_queue_with_existing` on those pre-existing bonds
    after `recover_bonds_reconciling_queue`, saving both with the command's one `w.save`, and
    prints `N queued stake item(s) matched bond(s) already in the wallet and were removed from
    the queue`.
  * `z0-wallet bonds` prints `pending stake queue: N bond(s) not created yet: ...`
    (`stake::stake_queue_notice`).
  * `stake::refresh_bonds` is split into `refresh_bonds_in(wallet, rpc, Option<&Path>)`;
    `refresh_bonds` keeps its signature and behaviour, `refresh_bonds_preview(wallet, rpc)`
    refreshes the in-memory bond state without the keystore prune.
  * New `stake::denominations_text` (`2 x 100.00000000 Z0 + 1 x 1000.00000000 Z0`, largest
    first), `stake_queue_notice`, `reconcile_stake_queue(wallet, recovered: &[u64])` (drops at
    most one queue entry per recovered bond of the same denomination) and
    `recover_bonds_reconciling_queue(wallet, keys, rpc, path) -> (added, dropped)` which only
    reconciles bonds added by that call. `find_bonds_elsewhere` and `RecoverBonds` use it and
    report the dropped entries; the wallet save persists the recovered bonds and the shortened
    queue together. Existing signatures (`refresh_bonds`, `recover_bonds`, `recover_bonds_from`,
    `AddressBook::load_or_new`, `queue_stake`, `run_stake_queue`) are unchanged, so the desktop
    wallet GUI still compiles. `AddressBook::with_stored_contact` is a `#[doc(hidden)]` helper
    used only by the legacy-book test to write a book whose stored capability is still hex.

## Tests included in the patch

* `crates/z0-wallet/tests/stake_preview.rs` (cross-platform, in-process fake `NodeRpc`): preview
  finds the exact 100 Z0 note without changing the wallet, and only calls `getstakinginfo`; a
  missing exact note fails with the user explanation ("Send yourself exactly 100.00000000 Z0
  first") and never calls any submit method.
* `crates/z0-wallet/tests/stake_dry_run.rs` (`#![cfg(unix)]`, spawns `z0-wallet` against a fake
  HTTP node whose `getbonds`/`getunbond`/`open_bonds` are configurable and which records every
  RPC method; wallet and keystore files are hashed before/after each preview):
  * `denomination_dry_run_never_creates_or_submits_a_bond`,
    `denomination_dry_run_explains_the_missing_exact_note_without_submitting` (existing);
  * `consolidate_dry_run_plans_without_writing_or_submitting` (4 × 5 Z0 notes,
    `consolidate --many 2 --max-merges 1 --dry-run`: exit 0, plan printed, wallet bytes
    unchanged, no keystore, no submit RPC);
  * `stake_and_send_dry_runs_leave_wallet_files_unchanged` (`stake --amount 100 --dry-run`,
    `stake --denomination 100 --dry-run`, `send --to self --amount 1 --dry-run`: wallet bytes
    unchanged, no keystore, no submit RPC; the send preview runs past the old save site);
  * `stake_resume_dry_run_never_runs_the_queue` (`stake --dry-run` with a queued 100 Z0 bond:
    "resuming the stake queue: 1 bond(s) left", "dry run: nothing created", exit 0, no submit,
    wallet and queue unchanged);
  * `stake_preview_reports_leftover_queue_and_refuses_new_amount` (`stake --amount 200 --dry-run`
    with queue [100, 100]: exit != 0, the refusal with "(2 x 100.00000000 Z0)" and "--resume",
    no new-stake plan, wallet/queue unchanged);
  * `stake_resume_preview_plans_the_queue_without_side_effects` (`stake --resume --dry-run` and
    `stake --resume --amount 100 --dry-run`: plans printed, nothing written or submitted);
  * `recover_bonds_reconciles_leftover_stake_queue` (`recover-bonds` against a registry bond #0
    of 100 Z0 with queue [100, 100, 1000]: bond recovered, next_index 1, queue [100, 1000] by
    the same save, "removed from the queue" reported; a second run drops nothing);
  * `denomination_stake_is_refused_while_the_stake_queue_is_not_empty` (`stake --denomination
    100 --dry-run` and real with queue [100]: exit != 0, the stake-queue refusal ("resume them
    first with --resume (stake --resume). A single-denomination stake cannot be combined with
    resume"), no single-bond plan, no bond created, nothing submitted; with the queue emptied the
    real command gets past the refusal and stops at the prover check);
  * `reconcile_existing_flags_need_resume_and_conflict` (clap rejects `--reconcile-existing`
    or `--resume-existing` without `--resume`, both together, and `--resume --denomination`;
    the node is never contacted);
  * `stake_resume_refuses_when_a_queued_bond_already_exists` (registered bond #0 of 100 Z0 +
    queue [100]: `--resume --dry-run`, `--resume --amount 100 --dry-run` and real `--resume`
    exit != 0 with `the wallet already holds bond(s) of a queued denomination: #0 100.00000000
    Z0 (registered)` naming `--reconcile-existing`/`--resume-existing`; no second bond, queue
    kept, no submit, preview hash unchanged);
  * `stake_resume_existing_creates_the_queued_bond_anyway` (`--resume --resume-existing
    --dry-run`: the note, the resume plan and `dry run: nothing created`, nothing written or
    submitted);
  * `stake_resume_reconcile_existing_drops_the_stale_entry` (dry run prints `dry run: would
    remove 1 queued stake item(s) ...`, `nothing left in the stake queue` and changes nothing;
    real run prints `reconciled 1 ...` + `nothing left in the stake queue: 1 queued bond(s) were
    already created as bond #0 (...)`, saves the emptied queue, creates no bond, no submit);
  * `stake_resume_reconcile_existing_keeps_the_unmatched_queue_entries` (queue [100, 1000] with
    existing bond #0 100 Z0: dry run reports the removal and the remaining 1000 Z0 plan; real
    run drops and saves the stale entry, then stops at the missing prover with the queue
    [1000] persisted and no bond created or submitted);
  * `recover_bonds_reconcile_existing_drops_stale_queue_entries` (legacy drift: bond #0 100 Z0
    + queue [100, 100, 1000]; without the flag the queue is untouched; with `--reconcile-existing`
    `1 queued stake item(s) matched bond(s) already in the wallet and were removed from the
    queue`, queue [100, 1000], one bond, no submit);
  * `bonds_reports_the_pending_stake_queue` (`bonds` prints `pending stake queue: 2 bond(s) not
    created yet: 1 x 1000.00000000 Z0 + 1 x 100.00000000 Z0` with queue [100, 1000] and the line
    is gone after the queue is emptied);
  * `unstake_dry_run_keeps_the_keystore` (bond #0 + rebuilt `.staking` keystore: `unstake --bond
    0 --dry-run` prints the exit plan, `dry run: nothing proven or submitted`, and both the
    wallet file and the `.staking` keystore are byte-identical; no submit RPC);
  * `send_many_dry_run_leaves_files_unchanged` (`send --to self:1 --to self:2 --dry-run`: wallet
    bytes unchanged, no keystore, no submit RPC, reaches the witness step past the old saves);
  * `legacy_address_book_is_not_rewritten_by_dry_run` (a book whose stored capability is still
    hex: `load_or_new_read_only` converts in memory without writing; `send` and `send_many` dry
    runs leave `.contacts.json` byte-identical; the real `load_or_new` still rewrites it).
* `crates/z0-wallet/src/stake.rs` unit tests (cross-platform):
  `refresh_bonds_preview_never_prunes_the_keystore` (preview keeps the keystore bytes and the
  stale entry while refreshing the bond in memory; `refresh_bonds(…, &path)` still prunes it as
  the control), `recovered_bonds_drop_only_matching_queued_entries`
  (`recover_bonds_reconciling_queue` drops one matching entry, persists with the recovery,
  drops nothing on a second run or for a denomination that is not queued; `reconcile_stake_queue`
  drops at most one entry per recovered bond and keeps the order of the rest) and
  `live_bonds_matching_and_reconcile_queue_with_existing` (live = not exited, not slashed,
  registered or with a submitted creation; sorted by index; exited, slashed and unsubmitted
  bonds never match; at most one queued entry per existing bond, order preserved).
* `crates/z0-wallet/src/address_book.rs` unit test (cross-platform):
  `read_only_load_never_rewrites_a_legacy_hex_book` (`load_or_new_read_only` converts in memory
  and leaves the file byte-identical; `load_or_new` rewrites it as the control).

Locally verified in this repository: `cargo check --locked -p z0-wallet --all-targets --target
aarch64-linux-android` on the full seven-patch stack finishes with 0 errors, and
`git apply --check` succeeds in both the CI order, the `build_android.sh` order and standalone on
pristine `native/z0`. On a Windows host, against a scratch copy of the patched source: the
`stake_dry_run.rs` CLI tests were run with the `#![cfg(unix)]` gate temporarily removed in the
scratch copy only → 19 passed (the committed file keeps the gate, like upstream's other CLI
tests); the library tests run 188 passed on the Windows host (200 with the 12 unix-only tests,
including the 3 new unit tests above). Not run here: the real prove/submit flows (no prover in
these tests) and a dev-chain/emulator acceptance run.

## Suggested upstream commit message

```
z0-wallet: make --dry-run previews read-only; add stake --resume and queue reconciliation

stake --denomination --dry-run fell through to create_bond_timed and
could prove and submit a real bond; unstake --bond --dry-run did the
same for fixed-term bonds. send/send_many dry runs acquired the prover
slot and could block behind the staking daemon. Dry-run send, send_many,
consolidate, stake and unstake still saved the wallet file or pruned the
staking keystore, and stake --dry-run without --amount ran the stake
queue for real.

Keep previews read-only on disk (no wallet save, keystore prune,
address-book conversion or queue write), add stake::preview_bond() and
refresh_bonds_preview(), add `stake --resume`, refuse a new --amount or
single --denomination while the unfinished stake queue is non-empty
unless --resume is given, print the pending queue in `bonds`/`stake`,
and drop one queued entry per bond recovered from the registry
(recover_bonds_reconciling_queue). A queued entry that matches a live
bond already in the wallet (a stale queue left by an older build) is
refused on resume in preview and for real unless the caller passes
--reconcile-existing (drop the stale entry, one per existing bond) or
--resume-existing (create the queued bond anyway); recover-bonds gains
--reconcile-existing. Add CLI and unit regression tests (file hashes,
no submit RPC).
```

## Apply / revert

```bash
git apply --check patches/upstream-wallet-dry-run-safety.patch
git apply patches/upstream-wallet-dry-run-safety.patch
# revert
git apply --reverse patches/upstream-wallet-dry-run-safety.patch
```
