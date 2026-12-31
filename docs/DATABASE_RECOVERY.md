# Database recovery and safe copying (technical reference)

> **v3.0.0 note:** the block-store format and digest records are unchanged from 2.2.0; the v3 core reopens the stored chain from the last usable checkpoint (or the whole store when no checkpoint is usable; proofs already verified are not re-checked) after a core update or an unclean stop (`z0d: loading blocks N%`, `checkpoint not used`), writes a fresh checkpoint at every graceful stop and keeps the prune journal `blocks.z0.prune` recovery described here. See [MIGRATION_V3.md](MIGRATION_V3.md).

The chain database lives in the app's private storage (`files/z0/data/`):
`blocks.z0` (block records), `checkpoint.z0` (a start-of-replay checkpoint),
`blocks.z0.statements` (statement index, rebuilt automatically when missing), `archive/`,
`witness/`, `blocks.z0.prune` (prune journal), plus `genesis.json`, `peers.txt`, `p2p-identity`,
`rpc-token` and network config (`payment-suites/`, `stake-suites/`, `epoch-roots/`).
Wallet files (`wallet/`), the voter key and journal (`voter/`) are separate — back them up as
described in [RECOVERY.md](RECOVERY.md) and never mix them into a database restore.

**Golden rules**

1. Stop the node (or the whole app service) before copying the database for a restore/backup
   that must be consistent. A cold copy is simple and always safe.
2. Never delete a healthy database because of a transient error; read the message first.
3. Never roll back the voter journal (`voter/votes`) or restore an older `voter/` next to a
   newer one — double-voting/slashing risk. Restore keys only from a backup taken at the same or
   a newer time. The in-app app-backup restore (Settings → Backup & recovery) enforces this: it
   never writes a restored journal or staking keystore live — they are preserved under
   `run/previous-device/restore-<stamp>/backup/` together with this device's own moved-aside
   journal under `.../local/`, `run/restore.pending.json` locks signing (no `--voter`, staking
   daemon refused) until the owner confirms the previous device is retired, and activation then
   starts fresh journals (the staking journal with a restore barrier at the current epoch; the
   vote journal bound to this device's `run/machine-id`) after copying the archived vote
   journals to `data/voter/votes.old` / `data/wallet/z0-wallet.votes.old`, which the new journals
   import (records and floor; bond-tagged records are matched across installations and
   registration periods, legacy records without a bond tag contribute only their floor across
   installations). Never copy journals between devices
   by hand either: a journal bound to another `Z0_MACHINE_ID` is refused ("made on another
   machine"). See [RECOVERY.md](RECOVERY.md) §5b.
4. Restoring an older database makes the node re-sync from that height. With proof pruning
   enabled, old proofs that were pruned are **gone forever** unless a backup taken before
   pruning still contains them.

## Reading the store status

- The node's startup log (`logs/z0d.log`) reports `height N (replayed M blocks)` and any store
  errors; `logs/service.log` reports watchdog restarts.
- `GET /api/status` shows height, RPC health, peer count and storage telemetry
  (`storage.chain_logical_bytes`, `chain_allocated_bytes`, `reclaimed_bytes`,
  `punch_supported`, `fs_type`).
- Records are appended sequentially; a torn tail (power loss during a write) is detected on open
  and truncated back to the last complete record. A complete prune journal is finished on open;
  a torn journal never reached the store.

## Copying the store safely (read-only, no device root required)

The default test-signed/sideload APK is debuggable, so on a development device an owner copy can be read
with `adb exec-out run-as com.gabara.z0node …`. The non-debuggable release-signed APK refuses
`run-as`; there, use the in-app Settings → Backup & recovery and the read-only storage figures
on the dashboard. For a consistent copy either stop the service
first, or record `blocks.z0`'s size first and copy exactly that many bytes. `checkpoint.z0` is
atomically replaced, so a copy of it is either the old or the new one. Copy only database files:
`blocks.z0`, `checkpoint.z0`, `blocks.z0.statements`, `archive/`, `witness/`, the network config
and `peers.txt`. **Never** copy `wallet/`, `voter/`, `rpc-token` or `p2p-identity` into a backup
that is stored outside an encrypted location.

A copy of `blocks.z0` can be verified on a PC with the upstream tools (record scan / block store
open) before it is relied upon.

## Restoring a copy

1. Stop the app service (native screen → **Stop all services**, or `adb shell am force-stop
   com.gabara.z0node`).
2. Replace `files/z0/data/blocks.z0` with the copy.
3. Delete `checkpoint.z0`, `archive/`, `witness/` and `blocks.z0.statements` so the node replays
   from genesis (or from the genesis + `blocks.z0` content) and rebuilds the derived files.
4. Start the app. `z0d` replays the store (`z0d: height … (replayed N blocks)`), writes a new
   checkpoint and fills the statements index in the background. A full replay on a tablet takes
   hours for a large chain; the node is not serving peers until it finishes.
5. Compare the tip height/id with a trusted node. Rejoining peers happens automatically.

If only the statements index is missing or corrupt, delete `blocks.z0.statements` alone: the
official node rebuilds it from `blocks.z0` on the next start (the bounded cache profiles rebuild
evicted ranges on read instead).

If the checkpoint is missing, the node replays from genesis; if `archive/` or `witness/` are
missing or stale they are rebuilt. Never hand-edit `blocks.z0`; never delete `blocks.z0.prune`
unless a maintainer asks for it (see [PRUNING.md](PRUNING.md)).

## Proof pruning and the prune journal

A pruning pass rewrites eligible whole-block records (older than the configured depth) to digest
records, writes its pending work to `blocks.z0.prune` (sealed with SHA3-512), applies it, then
empties the journal. On the next start a complete pending journal is finished under the reader
gate; a torn journal is dropped. A cursor at the end of the file lets the next pass continue from
there without rescanning. Because rewritten records lose their proof bodies, a database restored
from a copy taken **after** pruning cannot verify those old proofs — keep a pre-pruning copy if
you need them.

## Validated recovery scenarios

The storage stack was exercised on disposable mainnet store copies and dev-network fixtures:

- full replay without checkpoint, with `archive/`, `witness/` and the statements index rebuilt
  from `blocks.z0` — identical state to the original node;
- reorg replay across pruned blocks — the pruning code restores losing-branch bodies from
  stored digests and checks them against the block id (on v3.1.0 this lives in
  `patches/android-v3-storage.patch`; the v2.2.0 `android-prune-hardening` patch was retired
  with z0 v3.0.0, whose upstream pruning includes digest-form replay);
- pruning interrupted by SIGKILL with a pending journal — recovery finishes the journal on the
  next start and the following pass continues from the cursor without redo or skip;
- official unmodified node replaying and serving a pruned store identically, and rebuilding a
  deleted statements index;
- bounded statements cache at 256 MiB and 64 MiB — evicted ranges rebuilt on read, answers equal
  to the official node.

These tests ran on copies and fixtures, not as a substitute for keeping your own verified
backups.

The scenarios above are the v2.2.0-era validation record. The v3.1.0 (z0 v3.0.1) equivalents
are the `pruning_staking` integration suite (`crates/z0-node/tests/pruning_staking.rs`, added
by `patches/android-v3-storage-tests.patch`: pruning with the staking/witness RPCs, replay of
the pruned store, bounded statements cache on the reopened node, and the z0d `--epoch-roots`
refusal without archive mode) and the statements-cache tests from
`patches/android-statements-cache.patch` (`statements_cache` integration suite and the
`statements::` unit tests; see `patches/android-statements-cache.md`).
