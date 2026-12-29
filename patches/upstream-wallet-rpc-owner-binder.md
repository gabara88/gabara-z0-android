# Upstream-compatible patch: attach the d2 owner binder in `z0-wallet-rpc`

Patch: [`upstream-wallet-rpc-owner-binder.patch`](upstream-wallet-rpc-owner-binder.patch) (365
lines, applies with `git apply -p1` at the root of the z0 source tree, independently of the four
Android storage patches). No secrets, paths of the tablet or app-specific changes are in it.

## Bug

On a note-version-3 wallet whose address carries the `pa2-d2...` owner binding (mainnet and test
wallets created/restored with z0-wallet 2.1.0), `z0-wallet-rpc` never recorded incoming payments
once the wallet held a staking claim note whose nullifier had not been learned yet. Its
background sync logged/returned:

```
bad data: this wallet's address has the d2 owner binding, which the payment prover computes:
give --pa2-prover, set Z0_PA2_PROVER or put pa2-prover beside z0-wallet
```

and `get_height` kept answering `sync_error` with `synced_unix: 0`. `get_balance` and
`get_transfers` showed only the notes already in the wallet file; the exchange withdrawal (and
any other incoming payment in the same receive pass) was missing even though the block was on
chain.

## Root cause

1. `z0-wallet-rpc` opened the wallet (`Wallet::open` + `wallet.unlock`) but never called
   `z0_wallet::node::attach_owner_binder(&mut wallet, rpc, pa2_prover)`. The `z0-wallet` CLI
   calls it in every command that syncs/receives (`receive`, `send`, `stake`, ...); the RPC binary
   did not.
2. `sync` adds staking claim notes to the wallet with `Note.key = Some("claim:<bond>:<epoch>")`
   and no nullifier (`scan.rs`, `AttestationStatement` path). The following `receive()` derives
   missing nullifiers; for a claim note it calls `stake::claim_owner` →
   `ClaimForm::of_wallet` (`stake.rs`), which needs the wallet's d2 owner binder and fails with
   the message above when none is set.
3. `WalletService`'s sync worker (`wallet_rpc.rs::sync_and_receive`) returns that error before
   saving the synced copy. Trial-decrypted payment notes from the same pass are discarded and the
   block stays in `scan.undecrypted`; every later background sync fails the same way because the
   claim note is still without a nullifier.

Passing `--pa2-prover` to `z0-wallet-rpc` did not help by itself: that option configures the
proving seats (`prover()`), not the wallet's owner binder. The error message was therefore
misleading for RPC users.

## Fix

`crates/z0-wallet/src/bin/z0-wallet-rpc.rs`:

* `run()` opens the wallet as `mut wallet` and, after the node client factory is built and before
  any sync or service construction, calls the new helper
  `attach_serving_owner_binder(&mut wallet, !watch, &node, cli.pa2_prover.as_deref())?`.
* The helper calls `z0_wallet::node::attach_owner_binder(wallet, rpc, pa2_prover)`, which sets
  `OwnerBinder::prover(pa2_prover, kind)` for a hot wallet whose address form is a `pa2-d2...`
  binding (the binding is computed from public keys by the same `pa2-prover` binary already
  configured with `--pa2-prover` / `Z0_PA2_PROVER`). Watch-only wallets derive no claim
  nullifiers and get no binder; wallets without a d2 binding are unaffected.
* No wallet file format, RPC method, request/response shape or proving path changes.

## Regression tests (included in the patch)

* `crates/z0-wallet/tests/exchange_rpc.rs`:
  * `a_staking_claim_without_a_binder_blocks_the_incoming_payment` — a d2-bound wallet holding a
    staking claim note without a nullifier: `refresh` fails with the d2 error, `get_height`
    reports `sync_error`, `sync_error`/`synced_unix: 0`, and the incoming payment in the same
    block is missing from `get_balance` / `get_transfers` (the reported bug).
  * `a_staking_claim_and_an_incoming_payment_are_received_with_the_binder` — with the binder
    attached: the claim nullifier is learned, the claim reward and the incoming payment are both
    credited and listed; then the wallet service is stopped and reopened from the saved file
    (lock/unlock/restart), a second block arrives, and the background sync receives the new
    payment automatically with `sync_error: null`.
* `crates/z0-wallet/src/bin/z0-wallet-rpc.rs` (unit test):
  `tests::serving_a_hot_wallet_attaches_the_d2_owner_binder` — the server's open path attaches the
  binder to a hot d2 wallet, gives none to a watch-only wallet, and leaves a wallet without a d2
  binding alone.

Verified locally on the Windows host (`cargo test -p z0-wallet --test exchange_rpc`: 4 passed;
`cargo test -p z0-wallet --bin z0-wallet-rpc`: 1 passed; the Android ARM64 build compiles the
same source).

## Why this is safe for upstream

* The binder is only set on a wallet that already has the d2 capability; for other wallets
  `attach_owner_binder` returns `Ok(false)` without side effects.
* `attach_owner_binder` only reads the prover executable path/kind to build a lazy closure; the
  prover is executed at the same public-key binding call the CLI already uses (`pa2-prover
  binding --kind ... --public-key ...`). No secret is passed to it.
* A missing prover still leaves the wallet without a binder (old behaviour); a configured prover
  on the regular sync path now behaves like `z0-wallet receive`.

## Suggested upstream commit message

```
z0-wallet-rpc: attach the d2 owner binder before serving a hot wallet

A v3 wallet on a pa2-d2... chain derives staking claim capabilities with
its d2 owner binding. sync() adds claim notes without nullifiers, and
receive() needs the binder (ClaimForm::of_wallet) to learn them; without
it the whole receive pass fails and its trial-decrypted incoming
payments are dropped, and get_height reports sync_error forever.

Call node::attach_owner_binder() after opening/unlocking the hot wallet
in z0-wallet-rpc, the same way the z0-wallet CLI does. Add regression
tests for incoming payments alongside staking claim/reward notes,
including a service restart, and a unit test for the server open path.
```

## Apply / revert

```bash
# at the root of an upstream z0 checkout
git apply --check patches/upstream-wallet-rpc-owner-binder.patch
git apply patches/upstream-wallet-rpc-owner-binder.patch
# revert
git apply --reverse patches/upstream-wallet-rpc-owner-binder.patch
```

In this Android repository, `scripts/build_android.sh` applies it to `native/z0` before the four
Android storage patches (the patch paths are relative to the z0 root, as upstream expects).
