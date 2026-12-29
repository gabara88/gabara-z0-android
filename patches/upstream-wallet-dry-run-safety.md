# Upstream-compatible patch: make wallet dry-run previews true no-submit paths

Patch: [`upstream-wallet-dry-run-safety.patch`](upstream-wallet-dry-run-safety.patch) (404 lines,
sha256 `2ef35e96…`; applies with `git apply -p1` at the root of the z0 source tree, independently
of the four Android storage patches and of `upstream-wallet-rpc-owner-binder.patch`).

## Bugs (found while fixing the dashboard Send/Stake preview and confirmation flow)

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

## Fix

* New `z0_wallet::stake::preview_bond(wallet, rpc, denomination, term, fee) -> BondPreview`: checks
  the node's staking enabled/menu/term, requires one spendable note of exactly
  `denomination + fee` (same `explain_missing` message as the real bond), and returns the plan
  (denomination, term/open, fee, need, note height, spendable total, epoch, activation epoch,
  epoch blocks). It only calls `getstakinginfo`; it never proves, queues, writes a keystore or
  submits.
* `Command::Stake` (`--denomination`): when `dry_run`, calls `preview_bond`, prints the plan and
  `dry run: nothing created, proven or submitted`, and returns before `prover.config()` /
  `create_bond_timed`.
* `Command::Send` / `send_many`: the prover slot is acquired only when not `dry_run`; dry runs
  still build and check the witness and print the plan, then stop before proving/submitting.
* `Command::Unstake`: the fixed-term `--bond` branch handles `dry_run` by printing the bond's
  unlock/exit epochs and returning before `exit_bond_timed`.

## Tests included in the patch

* `crates/z0-wallet/tests/stake_preview.rs` (cross-platform, in-process fake `NodeRpc`): preview
  finds the exact 100 Z0 note without changing the wallet, and only calls `getstakinginfo`; a
  missing exact note fails with the user explanation ("Send yourself exactly 100.00000000 Z0
  first") and never calls any submit method.
* `crates/z0-wallet/tests/stake_dry_run.rs` (`#![cfg(unix)]`, spawns `z0-wallet` against a fake
  HTTP node): `stake --denomination 100 --dry-run` with an exact note exits 0, prints the plan
  and `dry run: nothing created, proven or submitted`, performs **no submit RPC**, leaves the
  wallet with no bonds/queue/keystore; with a missing note it exits non-zero with the
  explanation and still performs no submit RPC.

Locally verified on the Windows host: `cargo test -p z0-wallet --test stake_preview` 2 passed;
`stake_dry_run.rs` compiles for unix CI (the loopback child-process test is skipped on this
Windows sandbox like upstream's other CLI tests). The Android ARM64 build compiles the patched
source; the dashboard UI test covers the preview/confirm-disabled/input-changed behaviour and
the single-denomination warning.

## Suggested upstream commit message

```
z0-wallet: make --dry-run previews never create or submit anything

stake --denomination --dry-run fell through to create_bond_timed and
could prove and submit a real bond; unstake --bond --dry-run did the
same for fixed-term bonds. send/send_many dry runs acquired the prover
slot and could block behind the staking daemon.

Add stake::preview_bond() (menu/term/exact-note check only), handle
dry_run before any proving in the stake-denomination and fixed-term
unstake paths, and skip the prover slot for dry-run sends. Add CLI and
preview regression tests.
```

## Apply / revert

```bash
git apply --check patches/upstream-wallet-dry-run-safety.patch
git apply patches/upstream-wallet-dry-run-safety.patch
# revert
git apply --reverse patches/upstream-wallet-dry-run-safety.patch
```
