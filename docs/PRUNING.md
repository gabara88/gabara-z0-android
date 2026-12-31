# Gabara Storage Saver — pruning, statements cache and storage reclamation (technical reference)

> **Gabara Storage Saver** is Gabara's product name for this Android app's storage profiles:
> official z0 proof pruning plus the 256 MiB bounded statements cache, driven by
> `data/z0d.json` and the Android patches in `patches/`. It is **Gabara's own feature layered on
> upstream proof pruning — not an official Z0 feature**; it does not change consensus, block
> ids/hashes, proof verification, protocol rules or the block-store format. Since v3.0.0 the
> upstream node itself prunes proofs past the assume-valid checkpoint with a one-day default
> depth, so the Storage Saver semantics below are expressed on top of z0 v3.0.0.
>
> **Irreversible:** removing older proofs cannot be undone. Disabling Storage Saver or rolling
> back the app cannot restore proofs already removed; they can be re-verified only from a
> backup containing them or from a peer that still has them.

## The three retention profiles (z0 v3.0.0)

z0 v3.0.0 always prunes proofs on a non-archive node (there is no "pruning off" state any more),
with `--prune-depth N` / `prune_depth` choosing how many blocks of proofs are kept. The blocks
kept whole define the reorganisation window a node can follow.

| Profile | `data/z0d.json` | Whole proofs kept | Checkpoint rule | Statements cache | Where it comes from |
|---|---|---|---|---|---|
| **One day** (upstream default depth) | `prune_depth: 2880`, `prune_without_finality: true`, `statements_cache_mb: 256` | 2,880 blocks (about one day) | proofs pruned past the assume-valid checkpoint (compiled checkpoint: block 46,500) | 256 MiB | fresh installations (automatic mode after the first caught-up sync); optional explicit choice for existing installations |
| **Seven days / Storage Saver ON** | `prune_depth: 20160`, `prune_without_finality: true`, `statements_cache_mb: 256` | 20,160 blocks (7 days) | past the checkpoint | 256 MiB | Storage Saver switch ON; preserved from 2.2.0 |
| **Stock (z0 2.2.0 retention)** | `prune_depth: 40320`, `prune_without_finality: false` | 40,320 blocks (two weeks) | proofs only below the assume-valid checkpoint | unbounded | Storage Saver switch OFF; preserved for 2.2.0 opt-outs and custom depths without `prune_without_finality` |
| **Archive** | `archive: true` | every block with its proofs | — | as configured | unchanged |
| **Custom** | `prune_depth: N` (≥ 2880) | N blocks | past the checkpoint in v3.0.0 (with `prune_without_finality: false`: checkpoint only) | as configured | user-edited `z0d.json` |

- `prune_without_finality` (legacy Gabara key, default absent): `true` = the v3 default
  (proofs past the checkpoint; needs `prune_depth`, refused with `archive`); `false` = the v2.2.0
  stock rule (proofs only below the checkpoint; default depth 40,320). The CLI flag
  `--prune-checkpoint-only` is the same as `false`.
- `statements_cache_mb`: bounds `blocks.z0.statements` to N MiB (0 or absent = stock unbounded
  index). `--statements-cache-mb N` is the CLI alias.
- **Upgrading from 2.2.0:** the migration keeps the Storage Saver profile and archive mode
  unchanged; a custom `prune_depth` without `prune_without_finality` gets
  `prune_without_finality: false` (the 2.2.0 checkpoint-only meaning); a config without prune
  keys (stock or the explicit Storage Saver opt-out) gets the explicit 2.2.0 stock retention
  (`prune_depth 40320`, `prune_without_finality: false`) — it is **never** silently switched to
  the more aggressive one-day default. Unrelated keys are kept; the old file is saved as
  `run/z0d.json.before-v3`.
- **Disabling Storage Saver writes the stock retention profile** instead of removing the keys,
  because on z0 v3.0.0 removing them would select the one-day default. The switch therefore never
  selects a more aggressive policy. Choosing the one-day profile is an explicit, confirmed
  choice (the **Storage retention profiles** card in Node & Storage → Storage / Pruning and
  Settings → Storage, or `POST /api/storage/profile` with `{"profile":"one-day"}`, `"seven-day"`
  or `"stock"`).

## Which records are eligible (upstream v3.0.0 rules)

A block loses its proofs (rewritten in digest form: id, body root, statements kept) once it is
`prune_depth` blocks below the tip and at or below the ledger's reorg base. With
`prune_without_finality: true` (the v3 default for every non-archive node) the depth alone
bounds pruning past the checkpoint — `bounds = min(tip − depth, reorg base)`; with
`prune_without_finality: false` the assume-valid checkpoint also caps it —
`bounds = min(tip − depth, checkpoint)`. `prune_depth` must be at least `MIN_DEPTH` = 2,880
(one day of 30 s blocks). Only whole-block records (`KIND_BLOCK`) deeper than the limit are
rewritten; digest records and the newest whole blocks stay untouched. The v3 block-store format
and the digest record (`KIND_STRIPPED`) are unchanged from 2.2.0, so records pruned by the
2.2.0 core remain valid after the upgrade.

Trade-off: peers cannot fetch the pruned gap as whole blocks from this node, and a
reorganisation deeper than the proofs kept is not followed (the node's undo data horizon is
`min(prune_depth, 20,160)` blocks).

### The prune journal and recovery (upstream v3.0.0)

A pruning pass writes its pending rewrites to the journal `blocks.z0.prune` (cursor, payloads,
checks, a SHA3-512 seal), syncs, applies them to the store, syncs, then empties the journal. On
open a complete journal is finished under the reader gate (`recover`); a torn journal never
reached the store and is dropped; a journal that does not match the store is dropped. A later
pass first completes pending work before reading or rewriting anything else. `z0d` runs a
`reclaim` pass at start (giving back the unused bytes of digest records in a store copied
without its holes) and then prune passes every 10 minutes.

## The Android storage patches

- **`patches/android-v3-storage.patch`** (new on v3.0.0; replaces the retired
  `android-prune-punch` / `android-prune-hardening` patches whose journal-recovery and
  digest-form replay work is now upstream):
  - **Hole punching on Android:** `store::punch_hole` uses `fallocate(FALLOC_FL_PUNCH_HOLE |
    FALLOC_FL_KEEP_SIZE)` on Bionic (API 21+) for whole file-system blocks inside the range
    (`fstatfs` block size; partial edge blocks are left alone, so no byte outside the range is
    ever zeroed). `punch_hole` returns the bytes the call released (`len` / the aligned range on
    success, 0 on failure).
  - **Probe gate:** `prune::run` probes the file system once per process on a 256 KiB temporary
    file next to the store (`store::probe_punching`); a definite "releases nothing" answer
    (or a supported file system where punching released no blocks) skips rewriting the store at
    all — losing proofs without saving space would be pointless. A transient probe error is not
    cached and the next pass asks again. The probe is not needed for archive mode.
  - **Actually-released bytes:** `Pruned::freed` counts the bytes the file system reported
    released after each rewrite (`store::overwrite` returns them), never the payload space that
    merely became unused. `z0d` logs `dropped the proofs of N stored blocks (M MiB reclaimed)`
    when bytes were released and `… but the file system released no space` when none were.
    `reclaim` measures `allocated` before and after.
  - **Legacy config keys and `--prune-checkpoint-only`** as described above.
- **`patches/android-v3-storage-tests.patch`:** regression test that with punching unsupported
  (`prune::with_punch(false)`) a settled pass rewrites nothing and leaves the store untouched,
  and that with punching working the same pass rewrites the records and reports released bytes.
  `store::tests::holes_are_taken_only_from_whole_blocks_inside_the_range` covers the Android
  alignment helper.
- **`patches/android-statements-cache.patch`:** `--statements-cache-mb N` / `statements_cache_mb`
  caps the statements index `blocks.z0.statements` (startup fill newest-first; past the cap the
  oldest entries are dropped by rewriting the file to its newest entries via temp file, sync,
  atomic rename; a miss is rebuilt from the block store on the read that needs it). Off by
  default (stock unbounded). In the Storage Saver and one-day profiles the cap is 256 MiB. The
  one-time startup compaction is separate from prune savings and never added to them.
- **`patches/android-lock-fallbacks.patch`:** kernel `flock(2)` locks on Android and Linux (Rust's
  `File::try_lock` is unsupported on `aarch64-linux-android`); used by the wallet journals, the
  prover slot and the voter's vote journal. Locks are released by the kernel on close, crash or
  SIGTERM; no owner files.

## Measured results and projections

Keep these groups apart: what was measured on the test tablet (v2.2.0 software, seven-day
Storage Saver profile), what was measured in isolated validation runs, and what is only a model
projection. They are **historical v2.2.0 measurements**; the v3.0.0 release does not add new
tablet measurements.

### Measured on the test tablet (v2.2.0-rc10 activation, 2026-12-29)

- **At activation: 2,764 MiB (≈ 2.70 GiB)** of physical storage was reclaimed in the app data
  directory (allocated 48,080 → 45,316 MiB; free space +2,762 MiB): a one-time statements-cache
  compaction (1,354,316,926 → 201,578,757 B) and a first prune pass (467 blocks, 1,677 MiB
  logged). The dashboard keeps punched space, prune-log bytes and the cache as separate figures
  and never adds them together.
- **The following hour:** 6 more prune passes (53 blocks, 150 MiB logged). `blocks.z0` grew
  +311 MiB in length while its allocated size grew only +158 MiB. One hour cannot be read as a
  daily rate; no multi-day series was measured.

### Isolated validation (v2.2.0-rc8, disposable store copies — not a live-wallet run)

Pruning reclaimed 487,628,800 B (465.0 MiB) from a mainnet store copy in one catch-up pass;
interrupted pruning with SIGKILLs recovered its journal and finished the next pass without redo
or skip; an unmodified official node replayed the pruned store from genesis identically; a
256 MiB cap compacted a 1.3 GB statements index to ≈ 201 MB with identical answers.

### Model projections (not measured)

Projections built on measured record sizes, labelled as projections in the dashboard: steady
state growth after pruning ≈ 209 MiB/day (digest records + statements); lifespan roughly
180–190 days from ≈ 50 GB free above the 5 GiB stop reserve on the seven-day profile, versus
about 6–8 days unpruned; the retained whole-proof window of 20,160 blocks is ≈ 44.4 GB that
pruning does not shrink. The one-day profile keeps far fewer whole proofs (≈ 2,880 × record
size) and prunes more, at the cost of a one-day reorganisation window. These are projections,
not guarantees.

## How to enable

### Fresh installation (automatic one-day profile)

1. After the wizard, Storage Saver shows **Waiting for initial sync**.
2. Once the node is genuinely caught up — the app's synchronisation state **Synchronized**
   (running, RPC answering, at least one outbound peer, a tip older than 600 s or stalled is not
   synced; height unchanged for 15 minutes is stalled) — and stays so for a sustained period
   with the height advancing, the
   app merges the **one-day profile** (`prune_depth 2880`, `prune_without_finality true`,
   `statements_cache_mb 256`) into `data/z0d.json` and asks the node for **one graceful restart**.
3. The restart is deferred while a wallet operation is busy, a voting duty is active, the node
   was stopped on purpose or storage is paused. At most two attempts are made before the app
   reports an error instead of looping.
4. When the running node reports the profile the state becomes **Active**. Network finality is a
   separate protocol state and is never required.

### Existing installation or manual control

- Storage settings survive the v3.0.0 migration unchanged (see the table above). Use the
  permanent Storage Saver switch (ON = seven-day profile; OFF = the 2.2.0 stock retention
  profile for a configuration Storage Saver itself manages — a custom, archive or hand-edited
  configuration is kept unchanged, see below) or the
  **Storage retention profiles** card (**Seven days** 20,160, **One day** 2,880, **Stock**
  40,320 checkpoint-only; each confirmed and applied with one graceful restart when safe).
  Turning Storage Saver off is permanent — automatic mode never turns it back on.
- Or edit `files/z0/data/z0d.json` by hand (`prune_depth`, `prune_without_finality`,
  `statements_cache_mb`, `archive`; any other key is rejected by `z0d`) and restart the node.
- A custom storage configuration is never overwritten. Storage Saver records `fingerprint`
  (the storage keys it wrote: archive/rule/`prune_depth`/`statements_cache_mb`) in
  `run/saver.auto.json` and compares it on every tick; if `data/z0d.json` differs (`archive:true`,
  a custom depth/cache, or any hand edit) it stands down: no rewrite, no restart, and the status
  shows **Disabled** with a custom/archive detail (`custom_policy: true`). Upgrading from a build
  without a fingerprint adopts one of Storage Saver's own profiles without rewriting and stands
  down for anything else — except the keyless z0 3.0.0 stock default, which fresh automatic mode
  or an explicit ON still writes to its chosen profile (a 2.2.0 legacy-stock configuration under
  automatic mode is kept as-is). A `data/z0d.json` that is not valid JSON is reported as
  **Error** and never rewritten.
- An explicit, confirmed switch **ON** / retention profile in the app replaces an owner-managed
  configuration once (a one-shot `claim` recorded in `run/saver.auto.json`) and records the new
  fingerprint; archive mode is only switched off by that explicit confirmed choice. **OFF** /
  **Stock** on a custom configuration leaves the file unchanged and reports **Disabled** (custom);
  OFF only converts configurations Storage Saver itself manages (its own profiles, and legacy
  stock while the recorded fingerprint matches), and it leaves a keyless stock default unwritten
  (one graceful restart drops a running node to the default if it still loads another policy).
- During a replay (z0d reopens the stored chain from the last usable checkpoint, or the whole
  store when none is usable; proofs already verified are not re-checked), pruning runs
  only after the node is open. The app shows **"First replay after the core update N%"** once
  after an update that bundles a new core (`run/replay-pending.json`) and **"Replaying saved
  blocks N%"** after an unclean stop, and pauses restarts. While the fresh
  `run/manager.state` reports `replay_active`, Storage Saver restart requests are deferred.

## Dashboard presentation

The Storage and Pruning tabs show one calm **Gabara Storage Saver** card. The *configured* policy
is read from `data/z0d.json` and the command line; the *running* policy from the latest `z0d`
startup banner in `logs/z0d.log` (v3 banners: `proofs of blocks N below the tip are dropped` for
past-checkpoint pruning; `… below the tip and under the checkpoint are dropped` for the legacy
checkpoint-only rule; `archive node: no proofs are dropped`; the statements cache line). **Active**
is shown only when the running node matches the saved profile; a mismatch is **Activation
pending**. Other states: **Waiting for initial sync**, **Disabled**, **Error** (invalid JSON,
prune failure, unsupported filesystem or two failed restarts), plus paused/stopped handling.

- Measured allocated bytes (`st_blocks`) are reported separately from logical file length and
  from model projections. Savings, prune-log bytes and the one-time cache compaction are never
  added together.
- During the initial sync **and during the first replay** measured growth and lifespan show
  **“Calculating after synchronisation”**. Too few samples show “Collecting samples”; an
  unstable trend “Growth varies”, a flat allocation “Not growing”, an unavailable reading
  “Unavailable”.
- The expandable **How pruning affects recovery** section restates irreversibility, the exact
  flags/keys, eligible height, filesystem/punch support, prune events/errors, the upstream
  distinction and the backup/peer requirement.

## Configuration (`data/z0d.json`)

```json
{"prune_depth": 20160, "prune_without_finality": true, "statements_cache_mb": 256}
```

- `prune_depth` — whole-block window in blocks (z0 v3.0.0 minimum 2,880; one-day profile 2,880;
  Storage Saver 20,160; 2.2.0 stock 40,320). `z0d --prune-depth N` overrides the file.
- `prune_without_finality` — legacy Gabara key, accepted explicitly by the patched v3 parser:
  `true` = proofs past the checkpoint (v3 default; needs `prune_depth`, refused with `archive`);
  `false` = proofs only below the checkpoint (the 2.2.0 stock rule; default depth 40,320).
- `statements_cache_mb` — bounded statements index in MiB (0 or absent = stock unbounded).
- `archive` — `true` keeps every block with its proofs; pruning is refused (`archive` with
  `prune_without_finality: true` is refused as in 2.2.0).
- `peers`, `seeds`, `proxy`, `dandelion`, `discovery`, `outbound`, `advertise`, `upnp` — upstream
  node options accepted in the same file; other keys are rejected by `z0d`
  (`deny_unknown_fields`).

## External storage (microSD / USB) — not supported in this build

The app keeps all chain data in its private internal storage. Moving the data directory to a
microSD card or USB drive is **not implemented**: external cards are usually exFAT (or FAT),
which cannot punch holes, so Storage Saver could not release space there — and external storage
is not executable, so the bundled binaries would stay on internal storage anyway. The
dashboard's External Storage card reads "Not implemented in this build".
`scripts/move_data_to_sdcard.sh` is an untested, unsupported experimental draft; it is not run
by the app or the build.

## One-way caveat — read before enabling

Removing older proofs is irreversible. Once a whole block has been rewritten to a digest record,
its full proof cannot be restored by turning Storage Saver off, removing `prune_depth`,
reinstalling an older APK or rolling back the app. Historical proofs can only be re-verified from
a backup that still contains them (taken before pruning) or from a peer that still serves them.
Back up the data directory (or at least keep a pre-activation copy) before the first activation,
especially if the node is used for anything that depends on old proofs. Backups of wallet, voter
key and vote journal are always required; never roll back a vote journal (slashing risk).
