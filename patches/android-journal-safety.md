# Android journal-safety patch: per-install host id, never-aged voter marker, atomic barrier journal, moved-aside journal carry-over

Patch: [`android-journal-safety.patch`](android-journal-safety.patch) (1049 lines, sha256
`19497fcf6dca153547d75f40f2f33f08cd4364fde395c263a5fcea44c865b0e0`, applies with
`git apply -p1` at the root of the z0 source tree). It touches only the `z0-wallet` crate:

- `crates/z0-wallet/src/vote_duty.rs` — `machine_id()` reads `Z0_MACHINE_ID` first; shared
  journal parse, new-installation start carries over a moved-aside `<votes>.old` journal
  (records + floor, fail closed when unreadable/damaged/other chain) (+ unit tests)
- `crates/z0-wallet/src/voter.rs` — `VoterState`/`Voter` `ever_issued` marker (+ unit test)
- `crates/z0-wallet/src/stake_history.rs` — new `create_new_with_barrier`
- `crates/z0-wallet/src/stake_daemon.rs` — creation branch and barrier-on-reopen
- `crates/z0-wallet/tests/vote_duty.rs` — `z0-voter` process tests with `Z0_MACHINE_ID` and
  with a moved-aside journal (carry-over, damaged `.old` refused)
- `crates/z0-wallet/tests/stake_journal.rs` — barrier-on-reopen and single-write first journal

No secrets, tablet paths or app-specific values are in it. Consensus, ledger, network, RPC and
prover rules are untouched: only local journal metadata, local state serialization and local
file write ordering change.

## Ordering

The patch is generated against the tree after the seven existing patches
(`android-lock-fallbacks`, `upstream-wallet-rpc-owner-binder`,
`upstream-wallet-dry-run-safety`, `upstream-wallet-rpc-flush-save`, `android-v3-storage`,
`android-statements-cache`, `android-v3-storage-tests`), is applied after them, and is followed
by the ninth patch `android-log-privacy` (z0d pairing-code log hygiene) and then the tenth
`upstream-wallet-claim-binding-pairing` (WP3 F022):

- `scripts/build_android.sh` applies it right after the `STACK_PATCHES` / `STACK_APPLIED`
  block (outside the shortcut, which is keyed on android-v3-storage-tests.patch), so it also
  reaches trees that already carry the older stack; `apply_patch` is idempotent
  (reverse-check). `LAST_PATCH` stays android-v3-storage-tests.patch. `android-log-privacy` is
  applied right after it.
- `.github/workflows/ci.yml` appends `android-journal-safety` (then `android-log-privacy`) to
  the patch-stack loop in both `host-tests` (apply check) and `wallet-lock-tests` (apply +
  `cargo test -p z0-wallet --lib --test os_lock --test stake_journal --test stake_signer
  --test stake_history --test vote_duty`). `tests/host/run_native_tests.sh` lists both last.

It depends on the `android-lock-fallbacks` hunks in `vote_duty.rs` (`os_lock::try_lock` in
`VoteJournal::open_on`) and `stake_history.rs` (`lock(file)` through `os_lock::try_lock`); the
new `create_new_with_barrier` calls that same `lock(&file)` and `sync_parent(path)`, and the
`lock-fallbacks` hunks in those files are preserved. The wallet patches
(owner-binder/dry-run-safety/flush-save) do not touch the files this patch changes.

## 1. `Z0_MACHINE_ID` — Android host binding for the vote journal (F071/F008/F137)

`vote_duty::machine_id()` used `/etc/machine-id`, `/var/lib/dbus/machine-id` and
`COMPUTERNAME`, none of which exists on Android. `machine_id()` now first reads
`Z0_MACHINE_ID`; when it is set and non-empty after trimming it is used (trimmed) as the id.
Otherwise the upstream chain is unchanged. `HOST_DOMAIN`, the SHA3 hash, `Header.host`,
`open_on` and the installation-id logic are untouched:

- `NodeService` (app) creates `run/machine-id` once per installation (32 random bytes, 64
  hex, 0600, never in the backup allowlist) and passes it to z0d and z0-dashboard; z0-voter,
  z0-wallet, z0-wallet-rpc and the staking daemon inherit the environment variable.
- Journals created on Android carry `host = hash(Z0_MACHINE_ID)`; the same installation
  reopens its journal, another id is refused with "was made on another machine; a copy must
  not vote", and an old hostless journal is still bound on first open (same-device upgrade
  continuity — which is why the app's restore quarantines old journals instead of opening
  them). Only the hash reaches the journal; the raw id never leaves the device.
- With `Z0_MACHINE_ID` unset the behaviour is byte-for-byte the upstream behaviour.

## 2. `ever_issued` — never-aged voter identity marker (F007/G18, D5)

`VoterState` gains `#[serde(default, skip_serializing_if = "Option::is_none")] ever_issued:
Option<bool>` (field order `chain_id`, `issued`, `ever_issued`, `counted`) and `Voter` keeps
the same `Option<bool>`: `Some(true)` once a key was issued (never cleared, survives
ageing/pruning); `Some(false)` for a brand-new identity created by this binary (no `voter.json`
was present); `None` = a legacy (pre-field) `voter.json` — unknown. `Voter::open` records
whether `voter.json` existed and derives the marker: an explicit field is kept; a legacy file
with a non-empty `issued` or `counted` list is seeded as `Some(true)` (used); a legacy file
with empty lists stays `None`; a new identity gets `Some(false)`. `Voter::open` still saves: a
legacy file with empty lists is rewritten **without** the field (unknown stays unknown), a
legacy file with keys is rewritten with `ever_issued: true`, and a new identity with `false`.
`Voter::answer_for` sets `ever_issued = Some(true)` the first time it issues keys
(`if !new.is_empty()`), `Voter::save` writes it, and `Voter::step`'s pruning of
`issued`/`counted` never clears it. The app's restore freshness check
(`BackupZip.pristineVoter`) refuses a `voter.json` with `ever_issued: true` even when both
lists are empty, allows a floor when the marker is `false` (identity created by this build),
and treats an absent (or `null`) marker as legacy/unknown — a floor is then not allowed
(legacy v3.0.3).

Unit test in `voter.rs`: `ever_issued_marks_a_used_voter_and_survives_ageing` — (a) a brand-new
identity (`VoterKey::create`, no `voter.json`) opens as `Some(false)` and writes `false`;
(b) answering a key request sets `Some(true)` on disk and it survives clearing
`issued`/`counted`, saving and reopening; (c) a legacy `voter.json` without the field and empty
lists opens as `None` and is rewritten without any `ever_issued` key; (d) a legacy file with a
non-empty `issued` list opens as `Some(true)` on disk and stays true after ageing;
(e) a legacy file with only `counted` non-empty opens as `Some(true)`.

## 3. `StakeHistory::create_new_with_barrier` and barrier-on-reopen (F143/G27)

`stake_history.rs` adds `pub fn create_new_with_barrier(path, chain, epoch)`: the same
`supported()` + `create_new(true)` + mode 0600 + `lock(&file)` (the Android `os_lock` hook) as
`create_new`; it builds the same barrier key/binding as `add_barrier()` and writes
`HEADER || record(payload || next.digest)` in ONE `write_all` + `sync_all` + `sync_parent`,
returning the history with the barrier key, its vote identity, `barriers[chain] = epoch` and
`tip.entries == 1`. `create_new` itself is unchanged (existing tests use it).

`stake_daemon.rs` `start_with_rng`:

- the creation branch (`None`) computes the barrier (and the first-journal
  `first_journal_barrier` lowering) first and calls `create_new_with_barrier` instead of
  `create_new` followed by `add_barrier` — a crash can no longer leave a journal without its
  barrier;
- the third-party node limit is hoisted before the reopened/created split: for a third-party
  node with a checked height, `node_limit` + `admits` are evaluated once and a node ahead of
  the chain the wallet has checked is refused with `AHEAD_OF_WALLET` before any journal or
  barrier record is written — for a reopened journal as well as a new one;
- the reopened branch (`Some(h)`) adds a barrier before anything can sign when the journal has
  none (`h.barrier(&chain).is_none()`): at the node's current epoch, never below the epoch of
  the chain the wallet has checked (`max(limit.epoch_of(checked + 1))` like the creation
  path), and lowered by `first_journal_barrier` only when there is no daemon log; it notes
  `anti-double-sign journal opened without a restore barrier; barrier added at epoch <E>`.
  Existing journals with a barrier are untouched (the hoisted limit/admits refusal still
  applies).

Unit test in `stake_daemon.rs`: `a_public_node_cannot_barrier_a_reopened_journal_past_the_chain`
— a header-only journal reopened against a third-party node ahead of the checked chain is refused
with `AHEAD_OF_WALLET` and no barrier record is written.

Tests in `tests/stake_journal.rs`:

- `a_staking_journal_killed_before_its_barrier_is_barriered_on_reopen` — `create_new` (header
  only, dropped) then `start()` yields `StartReport.barrier == Some(20)`, the daemon-log
  barrier 20, `open_self_anchored(..).barrier(&CHAIN) == Some(20)` and a reserve at epoch 20 is
  `BelowBarrier` while epoch 21 stays open; a normal restart afterwards adds nothing.
- `create_new_with_barrier_writes_header_and_barrier_in_one_file` — file size
  `HEADER_LEN + RECORD_LEN`, `barrier == Some(epoch)`, `len() == 1`, `tip().entries == 1`,
  existing path refused like `create_new`, reopen and reservations behave as with `add_barrier`.

Process test in `tests/vote_duty.rs`: `z0_machine_id_binds_the_vote_journal_to_a_device_and_refuses_a_copy`
— spawns the real `z0-voter` binary (`init`, then `answer` with `Z0_MACHINE_ID=A`): the header
carries `host` = 64 lowercase hex (not the raw id), the same id reopens the journal, another id
(`B`) fails with "made on another machine" leaving the journal byte-identical, and a fresh
installation with `B` gets a different host hash.

## 4. Moved-aside journal carry-over — cross-device recovery (R3)

Before, `VoteJournal::open_on` refused a journal made on another machine and, once the old
file was moved aside (`mv votes votes.old`, `mv z0-wallet.votes z0-wallet.votes.old`), started
a new installation with fresh keys and **no records**: the double/surround-vote protection
against the old journal's votes — in particular a period-N+1 link surrounding an old
period-N link of the same bond — was lost across the device switch.

`vote_duty.rs` now:

- Parses journal bytes in one shared `parse_journal` (valid UTF-8, trailing newline, header
  format `z0-vote-journal` / version 1 / current chain, 32-byte installation id, one valid
  record per line) used by both the live journal and the moved-aside file, so the two rules
  cannot diverge. The live journal's error messages are unchanged.
- When the journal file does not exist, looks for the sibling `<path>.old` (file name +
  `.old`; covers `data/voter/votes` → `votes.old` and the staking daemon's `z0-wallet.votes`
  → `z0-wallet.votes.old`). No `.old` → a fresh random installation id, no records, no floor,
  as before.
- A `.old` file is read with an 8 MiB cap and imported **only read-only** (never deleted,
  renamed or rewritten): the new journal gets a NEW random installation id and `host` = this
  machine (`open_on`'s `host` argument / `machine_id()`), with the old journal's records and
  floor carried over in the single atomic write that creates the journal. A valid `.old` header
  with `host` absent or of another machine is imported the same way (it is re-homed to this
  machine).
- A `.old` file that exists but is unreadable, larger than 8 MiB, damaged (not UTF-8, no final
  newline, bad header or record), of another format/version/chain, or with a bad installation
  id is **refused** (fail closed, no `votes` file is created): `…votes.old is damaged (…);
  refusing to start a new installation from an unreadable journal`, `…votes.old is of wrong
  format, version or chain; refusing to start a new installation from an unreadable journal`,
  `…votes.old is too large (over 8388608 bytes); …`.

Because records written by current versions carry the bond tag (`bond`), the imported records
are matched by bond across installations and key periods: after the switch, a link of the new
installation's key that would double-vote or surround an old vote of the same bond is refused
(`DoubleVote` / `SurroundVote`), and a source slot below the imported floor is refused
(`BelowFinal`). Records written before bond tags existed can only be matched by key id +
period, i.e. only within the old installation's own key; see the limitation below.

Tests (all synthetic keys/bonds/hosts):

- `vote_duty.rs` unit tests:
  - `a_new_installation_inherits_the_moved_aside_journals_history` — the copied journal is
    refused on the other device ("another machine", bytes unchanged); after renaming to
    `votes.old`, `open_on(path, chain, Some(B))` creates a journal with a different
    installation id, the old records and floor, header `host` = B, and `votes.old`
    byte-identical; a hostless `.old` (`z0-wallet.votes.old`) is imported too; without
    `votes.old` the journal is fresh.
  - `a_damaged_moved_aside_journal_refuses_a_new_installation` — truncated record/header, not
    JSON, empty, no trailing newline, not text, wrong chain/version/format, bad installation
    id and a >8 MiB `.old` are each refused with the `.old` path and the fail-closed message,
    `votes.old` unchanged and no `votes` file created.
  - `a_recovered_installation_still_refuses_double_and_surround_votes_of_the_old_one` — device
    A's bond-tagged period-4 vote 9 → 10 is moved aside; device B's new journal (different
    installation id and session keys) imports it: a period-5 link 10 → 30 is accepted, 8 → 30
    (surrounds 9 → 10) is refused `SurroundVote`, 8 → 10 is refused `DoubleVote`, a source
    below the imported floor is refused `BelowFinal`. Without the carry-over the first two
    links are reserved and would be signed (pre-fix: `left: Ok(())`, `right:
    Err(SurroundVote)`).
  - `a_recovered_installation_votes_only_in_its_own_registration_periods` — `VoteDuty::step`
    against a scripted node: session keys differ across periods and across installations;
    recovered B is "not registered by this installation" in period 4 where only A's key is
    listed (nothing reserved or submitted); in period 5, where B's key is listed, B's 8 → 30
    and 8 → 10 are refused against the imported period-4 record and 10 → 30 is voted.
- `tests/vote_duty.rs` process tests (real `z0-voter` with `Z0_MACHINE_ID`):
  - `z0_voter_carries_the_moved_aside_journal_into_a_new_installation` — device A's journal is
    bound to A; a copy of the voter directory answers on B with "made on another machine" and
    stays byte-identical; after `mv votes votes.old` and appending one synthetic bond-tagged
    record line, B's answer succeeds, the new `votes` has a different installation id, host
    hash(B) and the carried-over record, `votes.old` is untouched; B reopens its journal
    unchanged and A's id is refused on it.
  - `z0_voter_refuses_a_damaged_moved_aside_journal` — a truncated or wrong-chain `votes.old`
    makes `answer` fail with the fail-closed message, leaves `votes.old` unchanged and creates
    no `votes` file.
  - `a_journal_copied_to_another_machine_does_not_vote` (existing, updated): after the rename
    to `w.votes.old` the new installation now carries the old record (was: empty records).

## Running the native tests

On a Linux host (or any environment with Rust 1.96.0 and the `native/z0` corpus), on a copy of
the tree with all ten patches applied in the CI order:

```
cargo test --locked -p z0-wallet --lib vote_duty:: -- --test-threads=1
cargo test --locked -p z0-wallet --test vote_duty --test stake_journal -- --test-threads=1
cargo test --locked -p z0-wallet --lib voter:: stake_daemon:: -- --test-threads=1
```

Existing tests `earlier_staking_files_open_without_a_new_journal`,
`a_journal_copied_to_another_machine_does_not_vote` (updated for the carry-over) and
`daemon_journal_start_rule` remain green (the
`stake_daemon::tests::a_public_node_cannot_move_the_epochs_past_the_chain` limit test and the
`a_new_journal_skips_its_barrier_epochs_with_a_third_party_node` barrier test too). On the
Windows host `cargo test --locked -p z0-wallet --lib vote_duty::` runs 10 tests (6 existing +
4 new) and `--test vote_duty` 8 tests (6 existing + 2 new); `tests/host/run_native_tests.sh`
runs the whole ten-patch stack. `cargo check -p z0-wallet --all-targets --target
aarch64-linux-android` and `cargo test --no-run -p z0-wallet --test vote_duty --test
stake_journal --target aarch64-linux-android` compile with the full stack for Android.

Limitations: records written by older versions without a `bond` tag are only matched by key
id + period, so across installations only the old installation's own key's records are
immediately protective until new bond-tagged records exist; and a stale `<votes>.old` from
another chain (e.g. after `set_aside_chain_files` moved only `votes`) fails closed until it is
moved aside by hand. Host tests ran on Windows; the `#[cfg(unix)]` flock(2) tests run on
Linux/CI only.

## Maintenance note

The app's restore freshness check (`BackupZip.pristineJournal`) matches the exact serde_json
serialization of the vote-journal `Header` (`format`, `version`, `chain`, `installation`,
optional `host`, optional `floor`). If a future upstream patch adds a header field, the regex in
`BackupZip.java` must be updated with the patch stack; until then a pristine voter simply looks
non-fresh (restore is disabled, fail closed — never unsafe).

Suggested upstream commit message: `wallet: Z0_MACHINE_ID host override for the vote journal,
ever_issued voter marker, atomic staking journal creation with restore barrier, barrier on
reopen and moved-aside journal carry-over at new-installation start`.
