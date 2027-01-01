# Android journal-safety patch: per-install host id, never-aged voter marker, atomic barrier journal, moved-aside journal carry-over, guided vote-journal recovery

Patch: [`android-journal-safety.patch`](android-journal-safety.patch) (3723 lines, sha256
`c70318c2b30a6aa35315c0df6a06fab2927b086cbbe2da6214ffcd813f1d515c`, applies with
`git apply -p1` at the root of the z0 source tree). It touches only the `z0-wallet` crate:

- `crates/z0-wallet/src/vote_duty.rs` — `machine_id()` reads `Z0_MACHINE_ID` first; shared
  journal parse (`parse_journal_opt`, `WrongChain`, crate-visible pieces), shared serializer
  `journal_bytes` and `new_installation_from_aside`, new-installation start carries over a
  moved-aside `<votes>.old` journal (records + floor, fail closed when unreadable/damaged/other
  chain) (+ unit tests)
- `crates/z0-wallet/src/voter.rs` — `VoterState`/`Voter` `ever_issued` marker (+ unit test)
- `crates/z0-wallet/src/stake_history.rs` — new `create_new_with_barrier`
- `crates/z0-wallet/src/stake_daemon.rs` — creation branch and barrier-on-reopen
- `crates/z0-wallet/src/vote_recovery.rs` (new) — read-only probe (`inspect`) and guided,
  history-preserving migration (`migrate`) for a vote journal made on another device (+ 14
  unit tests)
- `crates/z0-wallet/src/lib.rs` — `pub mod vote_recovery;`
- `crates/z0-wallet/src/bin/z0-wallet.rs` — `vote-journal-status` and `vote-journal-migrate`
  subcommands (the helper exit codes 0/1/2 and single JSON document on stdout)
- `crates/z0-wallet/tests/vote_duty.rs` — `z0-voter` process tests with `Z0_MACHINE_ID` and
  with a moved-aside journal (carry-over, damaged `.old` refused)
- `crates/z0-wallet/tests/stake_journal.rs` — barrier-on-reopen and single-write first journal
- `crates/z0-wallet/tests/vote_journal_recovery.rs` (new) — process tests of the real binary:
  probe JSON, no identifier leaks, refusal exit codes, journal lock held by a writer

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

## 5. Guided recovery for a journal made on another device (v3.2.0)

The host binding of section 1 turns a journal copied from another device (typically the desktop
wallet's `z0-wallet.votes` in an Android data directory) into a hard refusal: the staking
daemon or voter will not open it, and `open_on` would otherwise only recover by starting an
empty installation (losing the double/surround-vote history). `vote_recovery.rs` adds the
conservative path the app drives:

### 5.1 `z0-wallet vote-journal-status` (read-only probe)

`vote-journal-status [--wallet-journal P] [--voter-journal P] [--chain hex64]` prints one JSON
object per journal (product design Appendix A):

- Read-only: opens the journal and `<journal>.old` for reading only, caps reads at
  `ASIDE_MAX_BYTES` (8 MiB; larger is `too_large`, not read), probes `<journal>.lock` with a
  non-blocking `os_lock::try_lock` without creating it (`writer_locked`, a lock error counts as
  held), never opens the wallet, keystore, voter key or node, never creates or modifies a file.
- `status` with strict precedence: `missing` → `unreadable` → `too_large` → `damaged`
  (`reason`: `not_utf8`, `trailing_newline`, `header_json`, `record_json`, `bad_installation`,
  `bad_host`, `bad_record_fields`, `target_below_floor`, `double_vote`, `surround_vote`) →
  `wrong_format` → `wrong_chain` → `host_mismatch` / `unbound` / `host_unverifiable` / `ok`.
  `validate_structure` mirrors `VoteJournal::reserve_link` (double = same target and another
  message; surround = `s1 < s2 < t2 < t1` or mirror; identical duplicates tolerated; per
  `(key_id, period)` and per `bond` tag when present; `source < target`; `target > floor`; 128
  lowercase hex key id and message, 64 lowercase hex bond; host exactly 64 lowercase hex).
  `confirmed` is true only for a clean, structurally valid journal whose header names another
  host **and** whose chain was confirmed (`chain_matches == true`, so `--chain` must be given):
  damaged, inconsistent, floor-violating, wrong-chain, unbound or unverifiable journals are
  never offered recovery. A malformed `host` is `damaged` (`bad_host`), not a mismatch.
- `aside` is classified with the same parser (`absent|ok|damaged|wrong_format|wrong_chain|
  too_large|unreadable`) with `identical_to_live`, `host_state`, `records`, `floor`, `digest`.
- No raw host hash, installation id, chain id or file path is emitted, and the content digest
  is SHA3-256 (`digest`, hex), not a second hash family; the old writer's refusal message
  text (`another machine`) is never parsed or emitted.

### 5.2 `z0-wallet vote-journal-migrate` (history-preserving helper)

`vote-journal-migrate --kind wallet|voter --journal P --chain hex64 --expect-digest H
--state-dir DIR [--confirm-previous-stopped] [--prepare-only] [--voter-dir DIR]
[--epoch-blocks E --key-period-blocks K] [--wallet W --passphrase-env VAR] [node options]`.
Prints one JSON document on stdout; exit 0 only on success (`ok:true`), 1 on refusal (`ok:false`,
`status:"blocked"`, `error.code`/`message`, `details`), 2 on a usage error. `--expect-digest`
binds the run to the exact bytes the owner reviewed (the live journal, or `<journal>.old` in the
resume variant below); any change is `state_changed`, nothing written.

Order (every check happens under the recovery lock `DIR/recovery.lock` and, except in
`--prepare-only`, the journal's own `<journal>.lock`, non-blocking; busy → `writer_running` /
`writer_locked`; the kernel releases both on process death):

1. Source: a live journal that is a confirmed `host_mismatch` whose digest equals
   `--expect-digest`; else the resume variant where the live file is missing and `<journal>.old`
   is valid, of another host and matches `--expect-digest`. `damaged`, `wrong_format`,
   `wrong_chain`, `too_large`, `unbound`, `host_unverifiable`, `ok` and unconfirmed mismatches
   are refused with their code (`not_host_mismatch` for the benign ones; `inconsistent_history`
   for double/surround; `target_below_floor`). Untagged legacy records are refused
   (`untagged_history`): identity and continuity across installations cannot be proven for them.
2. Archive precondition: `<journal>.old` absent → it will be created; present with the same
   bytes → reused (resume); present with different bytes or unreadable → `pre_existing_archive`,
   both files untouched. The archive is never overwritten or deleted.
3. Identity: wallet path opens the wallet **read-only** with `Wallet::open` after checking the
   file is format version 2 (`wallet_upgrade_required` for a v1 file, which is never rewritten),
   requires the wallet chain to equal `--chain` (`chain_mismatch`), reads `stored_keystore_key`
   (never creates one) and `read_keystore` (`identity_unavailable` when absent or unreadable:
   run Recover bonds first); every record's `bond` must equal `bond_id` of a keystore bond and
   its `key_id` must equal `key_id(VoteSigner::from_seed(candidate))` for that bond with the old
   installation's `session_seed(period)` or `week_session_seed(week)` (week from
   `getvotekeys(period).week`, else `period * K / (7 * E)`), otherwise `identity_mismatch`.
   Voter path opens `voter.key` read-only, checks `voter.json`'s `chain_id` when present, and
   requires each record's `key_id` to equal `key_id(VoteSigner::from_seed(VoterKey::session_seed(
   chain, bond_ref, week)))` (`identity_mismatch` otherwise). The wallet passphrase comes from
   `--passphrase-env` (set by the dashboard for the child only) and is zeroized after the call.
4. Continuity: the node must answer `getinfo` with the same `chain_id` and height > 0
   (`node_unavailable`, `chain_mismatch`, `node_not_synced`); for every record period and the
   node's current period and the two before it, every `getvotekeys` entry that is a record's key
   or a key the old installation could derive for this wallet's bonds / this voter's bond refs
   must have every counted link (target above the floor) in the journal, else `stale_history`
   (a valid older copy cannot be shown current). Record keys the node does not list make their
   period count as unchecked (`continuity.unchecked_periods`). The voter path may run after the
   node and voter are stopped only when `--prepare-only` previously recorded a clean, identical-
   digest preflight in `state-voter.json` (`continuity.mode == "preflight"`); otherwise
   `node_unavailable`.
5. `--prepare-only` runs 1–4 and writes nothing of the journal or archive (the wallet path
   writes no state file at all; the voter path records the digest-bound `preflight` state so the
   write can run offline). No confirmation is required in this mode.
6. Execution (`--confirm-previous-stopped` required, else `confirmation_required`): state
   `validated` → archive written with `create_new` + mode 0600 + fsync of file and directory
   (exact source bytes) → state `aside_written` → new journal built by
   `new_installation_from_aside` through the shared `journal_bytes` (fresh random installation
   id, never the old one; `host` = this machine; same chain, floor and records in their
   original order), staged as `<journal>.recovery.<pid>.<rand>.tmp` (0600, exclusive create),
   re-parsed and compared, state `staged` → one `rename` over the live file + directory fsync →
   live file and archive re-read and verified (digest, host, installation, floor, records) →
   state `completed`, append-only `result-<kind>-<unix>.json` (`via:"guided"`), success JSON.
   Any I/O failure before the rename leaves the live journal untouched; a failure after the
   rename leaves the archive intact and the `staged` state lets the next run finish the
   verification without rewriting the live file or the archive.
7. Resume: a state `staged` whose `new_digest` equals the live file's digest (crash between the
   rename and the state write) is verified against the archive and finished (`aside:"resumed"`,
   `resumed:true`); a `completed` state whose `new_digest` equals the live digest and whose
   archive digest matches returns `already_migrated` (exit 0, no writes), as does a live journal
   that is `ok` with an archive carrying the same records and floor. Repeated taps are
   idempotent. A `staged` state that does not match the live bytes is never completed
   (`state_changed`).

Error codes: `not_host_mismatch`, `missing`, `damaged`, `wrong_format`, `wrong_chain`,
`inconsistent_history`, `untagged_history`, `target_below_floor`, `identity_unavailable`,
`identity_mismatch`, `stale_history`, `pre_existing_archive`, `writer_locked`, `writer_running`
(another recovery holds `recovery.lock`), `state_changed`, `confirmation_required`,
`wallet_upgrade_required`, `node_unavailable`, `chain_mismatch`, `node_not_synced`, `io`
(plus `already_migrated` as a success status). Free space (3× journal + 4 MiB) is enforced by
the dashboard before spawning the helper.

What the helper never does: edit a host in place, regenerate or copy `run/machine-id`, change
`Z0_MACHINE_ID` or the `open_on` comparison, bypass registration, start a fresh empty journal,
drop a record, lower a floor, migrate untagged/conflicting/stale/damaged history, overwrite or
delete `.old`, touch the wallet file, keystore, staking journal, registrations or `voter.json`,
sign anything or hold spending keys (`Wallet::open` leaves the spending bundle sealed), or start
the daemon/voter. The new installation derives new session keys; the old installation's current
period key stays the registered one until the next registration window (the daemon reports
`not registered by this installation` for it and votes nothing), while carried bond-tagged
records keep refusing double/surround votes across installations through `reserve_link`.

Deviations from the v3.2.0 design note, recorded here for review: the helper is folded into this
eighth patch (no eleventh patch, so the documented ten-patch stack, build scripts, CI loops and
pins are unchanged); the reviewed-bytes digest is SHA3-256 named `digest`/`--expect-digest`
(`old_digest`, `new_digest`, `aside_digest` in helper JSON) instead of SHA-256; the wallet is
opened with `Wallet::open` (read-only, spending bundle sealed) after a version-2 check rather
than `Wallet::open_with_keys` (which upgrades v1 files); `--prepare-only` writes the voter
preflight state under `--state-dir` and never any journal/archive/wallet/voter file; the staged
temp name carries a random suffix; the free-space check is left to the dashboard.

Tests (synthetic keys/bonds/hosts/chains only; no real wallet, keystore or journal):

- `vote_recovery.rs` unit tests (14): confirmed mismatch and no identifier leak in the report;
  damaged/inconsistent/floor/host-form cases never a mismatch; precedence (format, chain,
  unbound, ok); missing live + foreign aside and `too_large`; full wallet migration (fresh
  installation id, this host, same records and floor, `.old` byte-identical and 0600, new
  journal refuses the old host and double votes across installations, repeated run
  `already_migrated` without writes); writer lock refusal then success; stale history, node
  chain mismatch, node down, height 0, no node; pre-existing different archive; wrong wallet,
  bad/missing passphrase, v1 wallet untouched, missing confirmation, wrong digest, usage exit 2,
  untagged history, journal wrong chain; double/surround/below-floor refusals with live
  untouched; resume from `aside_written` and from `staged` after the rename (live not rewritten)
  and a mismatching `staged` state; live-missing resume variant from a foreign `.old`, and
  missing with no archive; weekly keys and registration rollover (per-period key in a weekly
  week) accepted, unrelated key id refused; voter migration online, offline after the recorded
  preflight, offline without preflight refused, wrong voter key refused.
- `tests/vote_journal_recovery.rs` process tests (3, real `z0-wallet` binary with
  `Z0_MACHINE_ID`): probe JSON for wallet/voter journals and no leaked host, installation id,
  chain id, path or refusal text; confirmation / digest / usage / same-device refusals with exit
  codes 1 and 2 and nothing written; writer-held lock reported by the probe and refused by the
  helper, then accepted after the lock is released.

## Running the native tests

On a Linux host (or any environment with Rust 1.96.0 and the `native/z0` corpus), on a copy of
the tree with all ten patches applied in the CI order:

```
cargo test --locked -p z0-wallet --lib vote_duty:: vote_recovery:: -- --test-threads=1
cargo test --locked -p z0-wallet --test vote_duty --test stake_journal --test vote_journal_recovery -- --test-threads=1
cargo test --locked -p z0-wallet --lib voter:: stake_daemon:: -- --test-threads=1
```

Existing tests `earlier_staking_files_open_without_a_new_journal`,
`a_journal_copied_to_another_machine_does_not_vote` (updated for the carry-over) and
`daemon_journal_start_rule` remain green (the
`stake_daemon::tests::a_public_node_cannot_move_the_epochs_past_the_chain` limit test and the
`a_new_journal_skips_its_barrier_epochs_with_a_third_party_node` barrier test too). On the
Windows host `cargo test --locked -p z0-wallet --lib vote_duty::` runs 10 tests (6 existing +
4 new), `--lib vote_recovery::` 14 tests, `--test vote_duty` 8 tests (6 existing + 2 new) and
`--test vote_journal_recovery` 3 tests; on Linux in Docker rust:1.96 the same targets plus the
rest of the ten-patch list pass (see the v3.2.0 engineering report for the captured counts).
`tests/host/run_native_tests.sh` must add `--test vote_journal_recovery` to its `cargo test`
line (done in the v3.2.0 commit that updates the runner) to run it in CI. `cargo check -p
z0-wallet --all-targets --target aarch64-linux-android` and `cargo test --no-run -p z0-wallet
--test vote_duty --test stake_journal --test vote_journal_recovery --target
aarch64-linux-android` compile with the full stack for Android.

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
