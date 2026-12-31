# Upstream-compatible patch: the explicit `refresh` RPC saves the wallet file unconditionally

Patch: [`upstream-wallet-rpc-flush-save.patch`](upstream-wallet-rpc-flush-save.patch) (230
lines, sha256 `45bbcc35171b417aae318dcd950ee8c913d73895d34728e926dc8754a82a1fe9`, applies with
`git apply -p1` at the root of the z0 source tree; it touches only
`crates/z0-wallet/src/wallet_rpc.rs` and adds `crates/z0-wallet/tests/rpc_refresh_save.rs`, so
it applies independently of the other wallet and storage patches). No secrets, tablet paths or
app-specific changes are in it. Consensus, validation and network rules are untouched.

## Bug (dashboard side F130)

When the spending session locks (manual lock, auto-lock after `lock_minutes`, or before a CLI
job), the dashboard calls `stop_rpc`: it sends one explicit `refresh` RPC to `z0-wallet-rpc`,
then stops the process. Upstream `refresh` runs `Syncer::run`, which ends in
`State::save_synced`. `save_synced` is throttled to one write per `SYNC_SAVE_EVERY` (300 s)
because the background sync calls it every few seconds. A refresh that arrives inside that
window returns `Ok` without writing the wallet file, so the synced state (new payments, scan
position, claim notes) exists only in memory and is lost when the server is terminated a moment
later. The next unlock re-scans from the older on-disk height.

## Change

- `Syncer::run` keeps its behaviour (`run_mode(state, false)` → `save_synced`, the 300 s
  throttle for background syncs).
- New `Syncer::run_flush` → `run_mode(state, true)` → `sync_copy(state, true)` writes the file
  with `State::save` on both paths (the unchanged-wallet fast path and the locked-wallet path).
- New private `WalletService::refresh_flush()`; the RPC handler for `method: "refresh"` calls it
  instead of `refresh()`. Reads (`get_height`, `get_balance`, `get_transfers`) and every other
  method are unchanged, and the background sync loop still calls `run()`/`save_synced()`.
- New integration test `crates/z0-wallet/tests/rpc_refresh_save.rs` (in-process fake node, empty
  dev chain): `explicit_refresh_saves_within_the_sync_save_interval` (two explicit refreshes
  inside the throttle window: the second one is on disk) and
  `background_sync_keeps_the_save_throttle` (a background sync shortly after the first save
  updates the served wallet in memory but does not rewrite the file).

## Dashboard side (no native dependency of its own)

`stop_rpc` (`dashboard/src/wallet.rs`) now waits for the refresh response (8 s read timeout)
before terminating `z0-wallet-rpc`, instead of sleeping a fixed 400 ms. With this patch the
response is only sent after the wallet file has been written, so the lock path is
"sync + save, then stop". Errors stay best-effort: a missing or hung server is still terminated
after the timeout.

## Running the native test

On a Linux or macOS host (or any environment with a Rust 1.96.0 toolchain and the `native/z0`
corpus), on a copy of the tree with the patch stack applied (the CI step "Patches apply to
pristine upstream z0" shows the order):

```
cd native/z0
cargo test --locked -p z0-wallet --test rpc_refresh_save
```

The test is `#![cfg(unix)]`-free (it uses only std TCP-free in-process fakes) but the crate
itself targets Unix. It is not run by the Windows host test script; `cargo check -p z0-wallet
--tests --target aarch64-linux-android` compiles it together with the patch for Android.
