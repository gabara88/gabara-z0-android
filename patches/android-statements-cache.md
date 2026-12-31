# Android statements-cache patch: bounded `blocks.z0.statements` with background compaction and a non-fatal startup

Patch: [`android-statements-cache.patch`](android-statements-cache.patch) (1069 lines, sha256
`09a50e83cb7b2b455ad0712afbd3c3b8fdc1899c34da3fd507a171d34f69324e`, applies with
`git apply -p1` at the root of the z0 source tree). It touches only the `z0-node` crate:

- `crates/z0-node/src/bin/z0d.rs` — module doc; `--statements-cache-mb N` /
  `--statements-cache-mb=N`; startup `set_statements_cache_limit` is non-fatal (F135) and logs
  `z0d: statements cache compaction failed (<e>); continuing with the unbounded index`;
  background thread `statements-compact` every 10 s (F078)
- `crates/z0-node/src/config.rs` — legacy `z0d.json` key `statements_cache_mb` (+ tests)
- `crates/z0-node/src/node.rs` — `Node::set_statements_cache_limit`, `Node::statements_cache_limit`
- `crates/z0-node/src/statements.rs` — the bounded cache: `path`, `limit: RwLock<Option<u64>>`,
  `compacting: Mutex<()>`; `open_bounded`; `set_limit`; `limit`; `size`; `entries`;
  `compact_now`; `compact` (snapshot, build and bulk sync outside the locks, delta merge + its
  sync under the file lock, atomic rename and swap); `open_bounded` removes a stale compaction
  temp file; `put` only appends; `digest_form` holds `at.read` across the read;
  unit tests updated and new (`a_failed_set_limit_keeps_the_stored_limit_and_reset_to_none_restores_the_unbounded_index`,
  `a_stale_compaction_temp_file_is_removed_when_the_index_is_opened`,
  `readers_see_valid_entries_while_writers_append_and_the_background_compacts`, plus the
  rewritten bounded/limit tests)
- `crates/z0-node/tests/statements_cache.rs` — answers identical before/after `compact_now()` and
  bounded fill; explicit `compact_now()` after read-through puts

No secrets, tablet paths or app-specific values are in it. The block store is never touched:
the statements index is a cache; the on-disk format is unchanged (the stock unbounded index
reads a compacted file and refills what the cap dropped). Consensus, ledger, network, RPC and
prover rules are untouched. The feature stays off by default (stock unbounded index).

## Ordering

The patch is generated against the tree after `android-lock-fallbacks`,
`upstream-wallet-rpc-owner-binder`, `upstream-wallet-dry-run-safety`,
`upstream-wallet-rpc-flush-save` and `android-v3-storage` (CI order), and is followed by
`android-v3-storage-tests`, `android-journal-safety`, `android-log-privacy` and then
`upstream-wallet-claim-binding-pairing`.
`scripts/build_android.sh` applies it in its `STACK_PATCHES` list after
`android-v3-storage.patch` and before `android-v3-storage-tests.patch`; the change list is
unchanged (ten-patch stack).

## F078 — compaction off the submit path

Before: `StatementsIndex::put` compacted the index inline when an append passed the cap. `put`
runs in `Node::submit` with the node mutex held, so a ~192 MiB rewrite (temp file, fsync,
rename) stalled block acceptance, RPC and peer work for its duration.

Now:

1. `put()` only appends the entry to the current file and inserts it into `at` under the file
   lock. It never compacts.
2. `z0d` starts a background thread `statements-compact` when a cache limit is active
   (`statements_cache_limit().is_some()`). Every 10 s it reads `index.limit()` and
   `index.size()`; when the file is over the cap it calls `index.compact_now()`:
   - `Ok(n > 0)` logs `z0d: statements cache compacted to {n} entries`;
   - `Err(e)` logs `z0d: statements cache compaction failed ({e}); will retry` and the next
     pass tries again (nothing changed in memory);
   - no node lock is held during the rewrite; `put` keeps appending to the old file meanwhile.
     The freshly built file is synced BEFORE the file lock is taken (step below), so `put` only
     waits for the small delta appended afterwards (and its sync) and the rename.
3. `compact(cap)` keeps the newest entries (largest store offsets first) within
   `cap - slack(cap)` bytes (`slack = clamp(cap/4, 4096, 256 MiB, cap/2)`):
   - snapshot the current file end and the entries written before it;
   - build the new file (`blocks.z0.statements.tmp`) from a cloned descriptor of the old file
     with no lock held; skip entries that fail their check or exceed the cap;
   - sync the built file (`sync_data`) BEFORE taking the file lock: the bulk of the new file
     (up to `cap - slack(cap)`, 192 MiB for the 256 MiB cap) is flushed off the lock;
   - under the file lock (so `put` waits only briefly) merge the delta: every entry appended
     since the snapshot (`snapshot_end <= pos < now_end`) is copied to the end of the new file
     in file order; a newer entry for the same block offset replaces the snapshot one; then the
     second `sync_data` flushes only those delta pages;
   - `rename` over the index, `sync_dir`, reopen the read/write handles at the new end, then
     swap `at`, `read` and the write handle while still holding the file lock.
     What holds the file lock now: the delta append + its sync and the rename/reopen/swap. The
     build and the bulk fsync hold no lock (and no node lock at all). A failure
     before the rename removes the temp file and changes nothing; a failure reopening after the
     rename returns `Err` without swapping, and the next `compact_now()` rebuilds from the old
     (unlinked) handles and renames again (self-healing).
4. `set_limit(limit)` stores the clamped limit first and compacts at once when the index is
   larger than the cap (startup, before RPC). On an error the limit stays stored; `z0d` resets
   it to `None` (F135). `compact_now()` without a limit returns `Ok(0)`.

## Lock order and concurrency invariants

Lock order (never inverted): `file` -> `at` -> `read`.

- `put`: `file` (append, advance the end) -> `at.write` (insert). No compaction.
- `digest_form`: `at.read` held across the read -> `read.read`; a compaction swap takes
  `at.write` then `read.write`, so it waits for in-flight readers and a reader never pairs an
  old position with the new file.
- `size`/`entries`/`limit`: one read/lock each; `compacting` serialises compactions so the
  startup `set_limit` and the background thread never build at the same time.
- The build phase and the sync of the built file hold no lock (cloned descriptor of the old
  file); the delta merge holds `file`; the swap holds `file` -> `at.write` -> `read.write`.

Invariants: (1) every entry in `at` has its bytes fully written in the file it describes and a
valid check; (2) `put` appends only at the end of the current file inode and inserts into `at`
under the file lock; (3) compaction builds a complete new file, then atomically renames and
swaps the handles and `at` while holding `file`; (4) readers hold `at.read` across the read;
(5) a failed compaction changes nothing in memory; (6) no node lock is held during the rewrite.

The cap is a soft bound between two background passes (up to 10 s of appends, ~36.6 KB per
block). Peak disk during a compaction is the old file plus the new one (up to about 2x the
cap).

## F135 — startup compaction failure is not fatal

`z0d` calls `node.set_statements_cache_limit(Some(mb * 1 MiB))` after `Node::open`:

- `Ok(())`: `z0d: statements cache bounded to {mb} MiB (oldest entries dropped first; misses
  are rebuilt from the block store)`;
- `Err(e)`: `node.set_statements_cache_limit(None)` (the limit was stored before the failed
  compaction), then
  `z0d: statements cache compaction failed ({e}); continuing with the unbounded index` and
  the node starts normally with the stock unbounded index. The background compaction thread is
  started only when a limit is active, so it does not run after the reset; the next start
  retries the compaction.

The dashboard (`dashboard/src/main.rs`, WP2 C3) parses the startup line as
`RunningPruneConfig.cache_failed` (`parse_running_prune_block`: only the
`continuing with the unbounded index` line; the background `will retry` line is ignored).
`prune_policy_matches` treats a confirmed failure as matching a configured cache (no restart
loop) and `running_is_profile` accepts it for the Storage Saver profiles; `saver_view` stays
Active and appends to the detail: " Statements cache is unbounded: compaction failed at startup
and the node continues with the stock index (it retries at the next node start)." (the one-day
profile detail drops its "Statements cache bounded to 256 MiB." sentence in that case, and the
UI explains the fallback as the one-day profile instead of "Storage Saver is off")

## Tests

- `cargo test -p z0-node --lib statements::` — 6 unit tests: entry lookup/torn tail; bounded
  cache keeps the newest; set_limit compacts and `None` restores unbounded; a failed
  `set_limit` keeps the stored limit and `None` restores the unbounded index; a stale
  compaction temp file is removed on open (bounded and unbounded); readers see
  valid entries while a writer appends and a compaction thread runs (normalised with one
  explicit `compact_now()` before the size assertion), and a failed
  `compact_now` (temp path is a directory) leaves the index readable and valid.
- `cargo test -p z0-node --test statements_cache` — answers identical before/after
  `compact_now()` and bounded fill; bounded fill newest-first; stock index refills.
- `cargo test -p z0-node --test prune` — unchanged (punching gate).
- z0d startup failure line: `saver_tests::parse_running_prune_block_reads_the_cache_failure_and_prune_policy_matches_ignores_only_that`
  in `dashboard/src/main.rs`.
