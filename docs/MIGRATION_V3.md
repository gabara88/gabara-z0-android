# Upgrading Gabara Z0 Android to v3.0.0 (Z0 core v3.0.0)

> **Later release — app 3.1.0 (versionCode 34, release candidate on `fix/wp1-safety`, not yet published):** the embedded core is unchanged from 3.0.3 (official Z0 v3.0.1, commit `db20455`, no consensus change); the ten-patch client-side stack on Z0 v3.0.1 and the v3 data layout below are unchanged, plus `patches/miner-parent-watch.patch` on `native/z0-Miner` (F090: the miner stops itself when the app process dies; no consensus change). An in-place upgrade from 3.0.3 keeps wallet, voter key/journal, chain data, settings and Storage Saver state; no new core migration or first replay is triggered. The backup/restore gates and the journal `.old` carry-over are described in [RELEASE_NOTES-v3.1.0.md](RELEASE_NOTES-v3.1.0.md) and [RECOVERY.md](RECOVERY.md).
>
> **Later core update — app 3.0.3 (versionCode 33):** the embedded core is now Z0 v3.0.1 (upstream commit `db20455d3322b3f36a1eb6140b8a008297058d2a`, a sync-speed release with no consensus change); see [RELEASE_NOTES-v3.0.3.md](RELEASE_NOTES-v3.0.3.md). The safe migration below is unchanged and runs again for the new versionCode: it restages the nine binaries, `installed-releases.json` and `core-version.txt` (hash-verified) — the network bundle is byte-identical, so nothing else changes in `data/`.

This release updates the app to **3.0.0 (versionCode 30)** and replaces the embedded Z0 core:
the node (`z0d`), wallet (`z0-wallet`), wallet RPC (`z0-wallet-rpc`), finality voter
(`z0-voter`) and both provers (`pa2-prover`, `sa2-prover`) are rebuilt from official **Z0
v3.0.0**, corrected upstream commit **`06473144918d9bb972201fb76bb689c952ef7697`**.

## Upstream pins

| Component | Source | Version / pin |
|---|---|---|
| z0 node, wallet, wallet RPC, voter, provers | `z0-Network/z0` | tag **`v3.0.0`** = `0647314` (the release files were replaced on 30 Dec 2026: the first `970f6fa` build could stop at "loading blocks" on a node that keeps only recent proofs — use only the `0647314` build) |
| Network bundle (`app/assets/network/`) | official `z0-3.0.0-g0647314-x86_64-linux-gnu.tar.gz` (`network/`), archive SHA-256 `59fc6ab1…7640` | 114 files; `genesis.json` SHA-256 `95d11590…618c` (identical to 2.2.0's) |
| Desktop wallet reference (`native/z0-Wallet`) | `z0-Network/z0-Wallet` | tag `v3.0.0` (`51a7af59`) — reference snapshot only, not built for Android |
| Miner (`native/z0-Miner`) | `z0-Network/z0-Miner` | `v1.0.0` + client-side `patches/miner-parent-watch.patch` (pool client, the pool sets the parent reward split; launched by the app with `Z0_MINER_PARENT_WATCH=1`, the miner exits within ~1–2 s after the app process dies; without the variable unchanged; companion `patches/miner-parent-watch.md`) |
| Voter docs (`native/z0-Voter`) | `z0-Network/z0-Voter` | docs-only repository, snapshot unchanged |

Android changes stay in reviewed patches under `patches/` (the upstream snapshot is pristine):

- `miner-parent-watch.patch` (companion `patches/miner-parent-watch.md`; applied to `native/z0-Miner`, not `native/z0`; F090) — parent-process watch for the bundled `z0-miner`: with `Z0_MINER_PARENT_WATCH=1` the miner records its parent pid at startup and a 1 s `getppid()` thread exits the process with code 0 (logging `parent process exited; miner stopping`) within ~1–2 s after the app process that started it dies (crash / OOM); without the variable the miner is unchanged. Client-side only, no consensus change.
- `android-lock-fallbacks.patch` — kernel `flock(2)` locks on Android and Linux (replaces unsupported `File::try_lock`); rebased on v3.0.1, including the v3 vote-journal lock retry loop. No owner files; leftover `*.owner` files from 3.0.3 or older are ignored.
- `upstream-wallet-rpc-owner-binder.patch` — attach the d2 owner binder when `z0-wallet-rpc` serves a hot wallet.
- `upstream-wallet-dry-run-safety.patch` — true read-only previews for every wallet dry run (`stake --denomination/--amount/--resume`, send/send_many, consolidate, unstake: nothing written to the wallet file, staking keystore, claim keys, address book or stake queue, nothing submitted; v3's open-bond unstake dry run is upstream, the fixed-term unstake dry run is added by the patch; opening a pre-v3 legacy wallet file still runs upstream's one-time v1→v2 format upgrade before the preview), `stake --resume` with `--reconcile-existing`/`--resume-existing`, a refusal of a new `--amount` or single `--denomination` over an unfinished stake queue unless `--resume`, a refusal of an ambiguous resume whose queued entry matches a live bond already in the wallet unless a resolution flag is given, the pending queue line in `bonds`/`stake`, and reconciliation of leftover queued bonds with bonds recovered from the registry (and, with `recover-bonds --reconcile-existing`, with bonds already in the wallet).
- `upstream-wallet-rpc-flush-save.patch` — an explicit `refresh` RPC saves the wallet file unconditionally (background sync keeps the 300 s save throttle) and adds `crates/z0-wallet/tests/rpc_refresh_save.rs`.
- `upstream-wallet-claim-binding-pairing.patch` — WP3 F022, applied last: the staking daemon loads the paired voter's keys at start, refreshes them at the top of every step before attesting and loads a missing pairing inside `claim_binding`, so the first attestation after a (re)start already binds the claim to the paired voter's weekly key (a weekly key with more counted votes than the wallet's own per-period keys wins); adds the unit test `the_first_step_binds_the_claim_to_the_paired_voters_weekly_key`. No consensus change.
- `android-v3-storage.patch` — new on v3.0.0: Android `fallocate` hole punching on whole file-system blocks, the hole-punch probe gate (a store whose file system releases nothing is left whole), freed-byte counting from the bytes actually released, legacy `data/z0d.json` keys (`prune_without_finality`, `statements_cache_mb`) and `--prune-checkpoint-only`; `--epoch-roots` is refused unless the effective policy is archive mode (an epoch-root producer needs the proofs every non-archive policy prunes), and `epochs::produce_final` names the first pruned payment height in its skip reason.
- `android-statements-cache.patch` (companion `patches/android-statements-cache.md`) — bounded statements cache (`--statements-cache-mb N`, 256 MiB in the Storage Saver profiles): `put` only appends, a background `statements-compact` thread compacts every 10 s off the node lock (the new file is built and its bulk synced without the file mutex, then the entries appended meanwhile are merged and synced under it before the atomic rename), a stale compaction temp file is removed when the index is opened, and a startup compaction failure is not fatal (the limit is reset and z0d continues with the unbounded index, logging `statements cache compaction failed (...); continuing with the unbounded index`; the compaction is retried at the next node start).
- `android-v3-storage-tests.patch` — punching-gate regression test and `crates/z0-node/tests/pruning_staking.rs` (pruning with staking and the witness RPCs, replay of the pruned store, bounded statements cache on the reopened node, the bond exit at epoch 46 as an `#[ignore]`d test, z0d's `--epoch-roots` refusal without archive mode, and in `crates/z0-node/tests/epoch_roots.rs` `produce_final_names_a_pruned_block_and_keeps_going`, which checks that `epochs::produce_final` names the first pruned payment height and still produces the next final epoch's root).
- `android-journal-safety.patch` — applied after the stack above (followed by `android-log-privacy` and `upstream-wallet-claim-binding-pairing`): `Z0_MACHINE_ID` host binding for the vote journal (Android per-install `run/machine-id`; only the hash is written), the never-aged `ever_issued` marker in `voter.json` (`Option<bool>`: absent = legacy unknown, kept absent on save; `false` = identity created by this build; `true` = used, seeded from a legacy file's non-empty `issued`/`counted` lists), `StakeHistory::create_new_with_barrier` (staking journal HEADER + restore barrier in one fsynced write, plus a barrier added when reopening a barrier-less journal; both staking-journal paths honour the third-party node limit/admits refusal), and the moved-aside vote-journal carry-over: when a new installation starts (the old journal moved aside to `votes.old` / `z0-wallet.votes.old`), the new journal keeps the old journal's records and floor with a new installation id and host, so double/surround-vote protection survives a device switch across registration periods for the records that carry the bond tag (written by current versions; legacy untagged records contribute only their floor across installations); a damaged, oversized or wrong-chain `.old` is refused (fail closed) and never modified. Companion: `patches/android-journal-safety.md`. No consensus/network change.
- `android-log-privacy.patch` — ninth of ten patches (after `android-journal-safety`, followed by `upstream-wallet-claim-binding-pairing`; `z0-node` crate only, `crates/z0-node/src/bin/z0d.rs`): with `Z0_NO_PAIRING_CODE_LOG` set to a non-empty value (the app sets `Z0_NO_PAIRING_CODE_LOG=1`), z0d's `--voter` start line never contains the pairing code (the `z0v1:...` code and its 80-hex pairing secret) — only the voter fingerprint and a pointer to the full-wallet dashboard flow (Staking & Voting -> Voting -> Show pairing code) — so the secret does not reach `logs/z0d.log`; without the variable the output is unchanged. The pairing code remains available through the fresh-auth-gated dashboard flow (Voting tools → Show pairing code) and the pairing file `data/wallet/z0-wallet.voter`. Companion: `patches/android-log-privacy.md`. No consensus/network change.

The v2.0.0 patches `android-prune-punch.patch` and `android-prune-hardening.patch` are
retired: upstream v3.0.0 now carries digest-form pruning, journal recovery and digest-form
replay, and the Android specifics live in `android-v3-storage.patch`.

## What the upgrade does on the first start (safe migration)

The service runs the migration on its background thread **before** the node is started. It is
resumable and never replaces the data directory:

1. **Planning (read-only).** Every file under `data/` that the bundle manages (`genesis.json`,
   `payment-suites/`, `stake-suites/`, `epoch-roots/`) is hashed and compared with the bundled
   manifest (`network-manifest.txt`, 114 files) and with the 2.2.0 bundle's manifest
   (`network-legacy.txt`, 90 files).
   - missing bundle files are installed (24 new files in v3: `payment-suites/pa2-main-d2w/` and
     `payment-suites/pa2-test-d2w/`, suite 5 `PA2-MAIN-D2W`);
   - files that already match the bundle are kept (the 90 files of the 2.2.0 bundle are
     byte-identical in v3.0.0; `genesis.json` is unchanged);
   - unmodified 2.2.0 files that the bundle no longer contains are moved to
     `data/network-superseded-v2/` (never deleted);
   - **unknown modifications are detected and never overwritten**: a modified file that must be
     installed, or a `genesis.json` that is neither the bundled z0-main genesis nor the 2.2.0
     one, blocks the migration before anything is changed. The reason is logged and shown in
     `run/migration-v3.json`.
2. **Space check.** Less than 256 MB free defers the migration (nothing is changed; the service
   retries).
3. **Graceful stop.** A running node, voter, dashboard, updater or miner is stopped with
   SIGTERM (z0d's graceful stop; the voter exits with it). A leftover wallet or prover process
   (`z0-wallet-rpc`, `z0-wallet`, `pa2-prover`, `sa2-prover`) that survived the app update is
   stopped explicitly: one SIGTERM per pid (the wallet file and the staking journal are
   crash-safe) and a bounded wait of at most 15 s. If it is still running after 15 s the
   migration is **blocked** with a visible reason and a recovery action (see below) instead of
   deferring forever; the node is not started and nothing was changed.
4. **Stage and verify.** Every binary (`bin/SHA256SUMS`: the nine binaries,
   `installed-releases.json`, `core-version.txt`) and every file to install is written to a
   `*.v3tmp` file next to its target, fsynced and checked against its SHA-256. Only after
   **all** staged files pass are they renamed over the old files (atomic rename in the same
   directory).
5. **Config migration.** See below; the previous file is saved as `run/z0d.json.before-v3`.
6. **Post-verification.** Every app-managed file is hashed again against the bundled
   manifests. Only then is `run/migration-v3.json` written with `complete: true` (for this
   versionCode). An interrupted migration resumes from the same hash-based planning.

Never touched: `blocks.z0` (and no bootstrap snapshot is ever copied over it), the voter
directory and its vote journal, wallet files, backups, `rpc-token`, dashboard tokens, app
settings and storage records. Stale `*.new` files from the 2.2.0 extractor, our own
`*.v3tmp` leftovers under `bin/`/`data/` after the migration completes, and orphaned
`run/*.v3tmp` temp files older than 60 s on the next service create (`cleanupRunTmps`) are
removed.

**When the update is deferred or blocked.** The service stays responsive while the migration
waits: it still answers `run/ctl`, keeps writing `run/keeper.heartbeat` every 2 s and
`run/manager.state` (`migration_pending`, `migration_blocked`, `migration_reason` only when
blocked, `migration_note` only when deferred, `migration_action` = `stop-all-or-reboot` when
blocked or `wait` while deferred, `migration_retry_in_secs`, `restarts_z0d`, pids 0) and
updates the notification ("Updating app files…" / "Update blocked - open the app for details").
A **leftover wallet/prover process that did not stop within 15 s of SIGTERM** blocks the
migration with a visible reason that names the processes and the recovery action: the native
Node/sync card shows "Update migration waiting: <reason>", the dashboard shows the update
migration banner with the same note, whose recovery wording is valid in both UIs ("Recovery: tap Stop all services in the Gabara Z0 Node app (web dashboard: System -> Services -> Stop all services), or restart the device, then open the app again; nothing was changed."). The migration stops the old z0-dashboard before signalling wallet/prover processes (its CLI job finalizer can respawn `z0-wallet-rpc`), re-scans for new wallet/prover pids while it waits, and resets its per-attempt state on every retry.
and `run/migration-v3.json` carries the same note. The same pending state and heartbeat are written before the slow part starts
and refreshed through the slow path that follows — every 2 s while the services are given
time to stop (up to 45 s), between staged files, and (throttled to every 2 s) through the
rename phase, inside a single large file copy and during the post-update verification
hashes — so the app shows "Updating app files…" instead of a stopped watchdog. Every retry
attempt starts with a clean pending state (the previous blocked reason or deferral note is
dropped, so a stale "Update blocked" is never shown while files are being replaced; the
same block is still logged only once). A deferred
migration (low storage, a wallet operation running, processes still stopping) retries every
15 s and clears any earlier blocked flag/reason; a blocked migration retries every 60 s and
**nothing was changed** — the reason (for example an unknown modification of a required
network file) is shown in the app: the native Node screen shows **Updating app files…** or
**Update blocked** with the reason and the note that the node stays stopped until it is
resolved (also while the node is stopped with `run/stopped`), and the control panel shows a
native migration panel with the reason and **Retry**
(instead of a browser error page; also on the start screen while the dashboard token does
not exist yet, where Retry refreshes the update state at once and opens the dashboard as
soon as the token exists, and the start screen's own Open node screen button is hidden while
the panel is shown; after the update finishes the panel hides and the dashboard reloads by
itself — on unlock if the app was locked; retries and reloads keep the page's
`#/<tab>/<sub>` route). After a successful migration `manager.state` is rewritten
at once (no stale `migration_pending`), and the dashboard trusts the `migration_*` fields only
from a fresh `manager.state` with `z0d` not running. **Stop all services** still works during
a pending or blocked migration and leaves the terminal stopped state.

`data/installed-releases.json` is refreshed to the new pins (`z0-Network/z0: v3.0.0`,
`z0-Network/z0-Wallet: v3.0.0`, `z0-Network/z0-Miner: v1.0.0`) and `run/core-version` is written
(`3.0.0 (g0647314)`). The z0d binaries are built with `Z0D_GIT_DESCRIBE=g0647314`, so `z0d
version` and `getinfo.version` report `3.0.0 (g0647314)`.

### Legacy `data/z0d.json` pruning keys

z0 3.0.0's config parser refuses unknown fields. Gabara's two legacy keys are accepted
explicitly and keep their meaning:

| 2.2.0 setting | What v3.0.0 does |
|---|---|
| `"prune_depth": 20160, "prune_without_finality": true, "statements_cache_mb": 256` (Storage Saver) | unchanged: latest 20,160 blocks of full proofs (seven days) kept, statements cache 256 MiB. `prune_without_finality: true` is the v3 default behaviour. |
| custom `"prune_depth": N` without `prune_without_finality` | migration adds `"prune_without_finality": false`: proofs are pruned only below the assume-valid checkpoint, as in 2.2.0 (the depth is kept). |
| no prune keys (stock, or the explicit Storage Saver opt-out) | migration adds `"prune_depth": 40320, "prune_without_finality": false`: the 2.2.0 stock retention — two weeks of proofs, pruned only below the assume-valid checkpoint, unbounded statements cache. It is **not** silently switched to the more aggressive v3 one-day default. |
| `"archive": true` | unchanged (no pruning; known dropped proofs are still reported). |
| `"statements_cache_mb": 0` or absent | unbounded statements index (stock). |

All unrelated keys (`proxy`, `peers`, `dandelion`, `seeds`, `discovery`, `outbound`,
`advertise`, `upnp`, …) are kept. A `z0d.json` that is not a valid JSON object blocks the
migration; it is left untouched. Custom depths, archive mode and an explicit opt-out are never
changed automatically.

**The legacy rules apply only to a real 2.2.0 origin.** The migration decides with the install
origin recorded in persisted files — never with an in-memory flag: `run/install.json`
`"origin":"fresh"` (or `"origin":"upgrade"`, which is authoritative), a bare `"fresh":true`
only when its recorded `version` is 3.x (`"3.0.3 (33)"`), or a `run/migration-v3.json` marker
with `complete:true` and `fresh:true`. The first start writes `"origin":"fresh"` or
`"origin":"upgrade"`; an in-place update keeps `"origin":"fresh"` only for a proven fresh v3
origin (explicit `"origin":"fresh"`, or `fresh:true` with an old 3.x version) and writes
`"origin":"upgrade"` otherwise. A fresh 2.2.0 or rc11 installation recorded `fresh:true` with
version `"2.2.0 (29)"` / `"2.2.0 (28)"`: updating it to v3 is an upgrade of a 2.2.0
installation, so its keyless `data/z0d.json` gets the 2.2.0 stock retention (and a versionless
`fresh:true` is never proven fresh). A fresh 3.0.x installation that receives a later update
therefore keeps a keyless `data/z0d.json` untouched (no 2.2.0 stock keys are created and
automatic Storage Saver stays armed). A restored backup carries its origin the same way, decided
only from `run/install.json` / `run/migration-v3.json` entries the backup itself contained
(`run/migration-v3.json` is now part of a backup): a pre-release rc11 backup carries neither, so
its restored installation is an upgrade and never reads the target device's own live run files
(a fresh 2.2.0 backup's own `fresh:true` record is an upgrade too). **Installs already hit by
the older behaviour (reassessment):** a fresh 3.0.x installation updated to 3.0.1–3.0.3 before
`data/z0d.json` existed keeps its original `run/install.json` record (`"fresh":true` with
version `"3.0.x (NN)"`; 3.0.0–3.0.3 wrote it once and never rewrote it on an in-place update),
so on the 3.1.0 update the origin is still proven fresh, `installJsonForStart` rewrites it to
`"origin":"fresh"`, and `configAction` is `KEEP`: the migration does not rewrite the
`data/z0d.json` that 3.0.1–3.0.3 already created with the legacy stock keys (`prune_depth
40320`, `prune_without_finality false`). That config and the 3.0.x `run/saver.auto.json`
(`auto:false`, `user:"auto"`, `profile_depth:0`) stay until the owner chooses a profile in the
app; 3.1.0 does not auto-replace them because the same file contents and v1 saver state can
also come from an owner hand-edit on a fresh 3.0.x installation (no fingerprint or claim was
recorded in 3.0.x) and no complete or durable persisted evidence distinguishes the two (only
the transient `config_action:"LEGACY_STOCK"` of the hit update itself, which a later 3.0.x
update and the 3.1.0 migration overwrite). A `{"fresh":false}`
`run/install.json` with a 3.0.x version (a 2.2.0-rc10-or-earlier upgrade, or a first start
interrupted before `install.json` was written) is indistinguishable from a 2.2.0 origin and
keeps the conservative legacy rule. `run/saver.auto.json` v1 is not a v3-only file (2.2.0-rc11
and 2.2.0 write the same fields without `profile_depth`).

## The first replay after the upgrade

z0 3.0.0 opens its block store by replaying it (`z0d: loading blocks N%` in `logs/z0d.log`)
after a core update or after an unclean stop. It reopens the saved blocks from the last usable
checkpoint (or the whole store when no checkpoint is usable); proofs already verified are not
re-checked. A 2.2.0 checkpoint is bound to the build that wrote it, so the first start after
this upgrade prints `z0d: checkpoint not used (…); replaying the block store`. **This can take a
long time on a tablet** — it is the replay phase described below, not a hang.

- RPC is not listening until the replay finishes; the node screen and dashboard show
  **"First replay after the core update N%"** once after an update that bundles a new core
  (`run/replay-pending.json`, written when the update replaces the core and removed when the
  replay completes) and **"Replaying saved blocks N%"** for a replay after an unclean stop
  (the percentage is read from the z0d log; the dashboard banner reads **"First replay after
  the core update — N%…"** for the first-after-update replay). A first replay that finishes
  before the first 10 s RPC sample is not shown; `logs/service.log` records it.
- The watchdog **does not restart** a node that is replaying with progress: the RPC-unreachable
  and chain-stall restarts are suppressed while the replay logs progress. A `run/ctl` restart asked for during a replay — or while a freshly started z0d has not
  yet confirmed that its store is open (the first ~1% of a replay prints no loading line; the
  service refreshes the replay state from the current process's own log output before it
  handles `run/ctl`) — is deferred once and applied once the node is confirmed open and not
  replaying, and
  Storage Saver never requests a restart while the replay is running (detected from the fresh
  `run/manager.state` `replay_active` or from a `z0d: loading blocks ` line after the last
  startup/height line in `logs/z0d.log`) or while the running storage policy is unconfirmed.
- A graceful stop writes a fresh checkpoint; later starts open from it. Do not force-stop the
  app during the replay; if Android stops it, the replay simply starts again.
- **Back up before updating** (wallet recovery phrase / wallet file backup, voter key and vote
  journal, and anything you cannot re-download). Proofs pruned before the upgrade stay pruned.

## Upstream protocol changes active by height

The Android app does not change consensus, proof verification or network rules, and never
switches the clock. The Z0 v3.0.0 rules activate by block height on mainnet:

- **Block 60,480** (expected 2 January 2027): payment suite 5 `PA2-MAIN-D2W` (kind
  `pa2-d2w-pqzk`) is accepted and preferred (smaller proofs; suite 4 stays accepted until block
  80,640); free short-address registration (Argon2id proof of work, `register-free`, RPC
  `getfreeregistration` / `submitfreeregistration`); the claim window becomes seven epochs;
  weekly voting keys.
- **Block 63,360** (epoch 22): reward claims are weighted by the bond's finality votes
  (`getparticipation`; a weekly key registered in its own week votes from the next epoch).
- **Block 72,000**: emission reset (8.92 Z0 per block, falling by 1/75 every 87,600 blocks;
  cap 63,000,000 Z0; the miner parent reward share rises from 5% to 100% at block 3,153,601).
- **Block 80,640**: suite 4 retired.

New wallet commands/RPCs of v3.0.0 are available through the official wallet binaries the app
bundles (`z0-wallet header-start`, `register-free`, auto-attest default for wallets with active
stake, `getblocktemplate split:true`, `gettemplatetxs`, `getstakepool`). The dashboard's
read-only node proxy also allows `getparticipation`, `getfreeregistration` and `getstakepool`.

## Storage profiles in v3.0.0

| Profile | Proofs kept whole | Checkpoint rule | Statements cache | Default for |
|---|---|---|---|---|
| **One day** (`prune_depth 2880`, cache 256 MiB) | latest 2,880 blocks (~1 day); reorganisation deeper than that is not followed | proofs pruned past the assume-valid checkpoint | 256 MiB | fresh installations (auto-armed after the first caught-up sync), and an explicit optional choice for existing installations |
| **Seven days / Storage Saver ON** (`prune_depth 20160`, cache 256 MiB) | latest 20,160 blocks (7 days) | past the checkpoint | 256 MiB | preserved from 2.2.0; explicit Storage Saver switch ON |
| **Stock (z0 2.2.0 retention)** (`prune_depth 40320`, `prune_without_finality: false`) | latest 40,320 blocks (two weeks) | proofs only below the assume-valid checkpoint | unbounded | preserved for existing opt-outs; Storage Saver switch OFF |
| **Archive** (`archive: true`) | every block with its proofs | — | as configured | unchanged |
| **Custom** | configured depth | past the checkpoint in v3.0.0 | as configured | kept (`prune_without_finality: false` added for checkpoint-only) |

**Disabling Storage Saver in v3.0.0 writes the explicit stock retention profile instead of
removing the prune keys**: in z0 3.0.0 a node without prune keys runs the *one-day* default,
which prunes far more than the 2.2.0 stock rule. The switch therefore never selects a more
aggressive policy. The **Storage retention profiles** card (Node & Storage → Storage, Pruning,
Settings → Storage) offers the three profiles explicitly; choosing the one-day profile asks for
confirmation and explains the shorter reorganisation window. Storage Saver, custom and archive
settings of existing installations are preserved by the migration and never changed silently.

Hole punching on Android uses `fallocate(FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE)` on whole
file-system blocks (ext4/F2FS); a probe gates pruning so a file system that releases nothing is
not rewritten at all. `Pruned::freed` and the "MiB reclaimed" log count only the bytes the file
system actually released; the dashboard shows measured allocated bytes (`st_blocks`) separately
from logical size, and model projections are labelled as projections.

## Tablet upgrade steps (existing 2.2.0 installation)

1. **Back up first:** in the dashboard, back up the wallet (encrypted backup) and keep the
   recovery phrase offline; copy `files/z0/data/voter` (voter key + vote journal) with a backup
   if you vote; note your `data/z0d.json` storage settings.
2. **Check for updates:** open the app → dashboard → **Settings → Updates → Check for Updates**.
   The 2.2.0 app finds the public `v3.0.0` release (`GabaraZ0Node-v3.0.0-release.apk`) and shows
   the version, size and checksum. (Official z0 upstream releases are listed separately.)
3. **Download and verify:** tap download; the app checks the SHA-256 sidecar, package name,
   versionCode 30 > 29 and that the signing certificate is the same as the installed 2.2.0 app.
   Installation is refused while a wallet operation is in progress.
4. **Confirm install:** Android's installer asks you to confirm; the app restarts and Android
   keeps all app data in place.
5. **Wait for the migration and the first replay:** the native card shows *Replaying saved
   blocks N%* (headline *First replay after the core update N%* for the first replay after an
   update that bundles a new core) with the after-update subtext; the dashboard banner reads
   *First replay after the core update — N%…* for that replay and "Calculating after
   synchronisation" while it runs. z0d reopens the stored chain from the last usable checkpoint
   (or the whole store when no checkpoint is usable); proofs already verified are not re-checked.
   Do not force-stop it.
6. **Check sync:** when the replay finishes the node answers RPC, shows height/peers and
   continues syncing. Check **Node & Storage → Storage** (profile preserved or migrated as
   described above) and **About / Settings** (app 3.0.0 (30), embedded core 3.0.0 (g0647314),
   running core version 3.0.0 (g0647314)). Unlock the wallet again; the staking daemon and the
   voter continue with the preserved keys and journal.

A **test-signed** build installed on the tablet (for example a `dist/apk/z0node.apk` debug
build) cannot be updated by the production-signed release: Android refuses a different signing
identity. Keep test builds on disposable devices; a production 2.2.0 install updates in place.

## Known limitations and coverage

- No live consensus change is introduced by Gabara: the upstream heights above are enforced by
  the official v3.0.0 code.
- The first replay is unavoidable after this upgrade (a 2.2.0 checkpoint cannot be reused); its
  duration depends on the device and the whole-block window (up to 20,160 proof-heavy blocks on
  the tablet).
- Proving-key caches (`payment-suites/*/cache`, `stake-suites/*/cache`) from 2.2.0 stay in the
  data directory; the v3.0.0 bundle does not ship them and the provers generate any missing
  proving key on demand.
- Automated validation for this release ran on the host (Rust and Java unit/integration tests,
  patch-stack checks, dashboard/updater tests, UI self-test with fixtures, API smoke and update
  simulation). The in-place update from the production-signed 2.2.0 APK to 3.0.0 was not
  observed on a physical Android device in this release run; the substitute tests and their
  limits are listed in the release report.
