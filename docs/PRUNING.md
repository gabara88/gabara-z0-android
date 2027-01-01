# Gabara Storage Saver — pruning, statements cache and storage reclamation (technical reference)

> **v3.2.0 note (production-signed release candidate, awaiting publication approval):** the dashboard now reports a retention **phase** and a truthful forecast instead of a linear lifespan: *Saver enabled*, *Filling retention window*, *Eligible for pruning*, *Reclaiming space*, *Steady growth measured*, *Paused or blocked*, *Insufficient data* (network finality is separate; a 0 B prune report while filling is normal). It shows measured allocated growth with its window, logical growth, free space, estimated additional fill and free space at fill end, estimated eligibility height/time, the post-fill projection (measured only once a real post-fill window exists; otherwise clearly labelled as a projection) and the time to the configured stop reserve. The old linear figure appears only as a labelled constant-rate scenario. No retention rule, prune depth, validation rule or z0d behaviour changed; the brief's device numbers are used only as a synthetic regression fixture. The v3.2.0 additional scope adds the `GET /api/storage/forecast` contract view (`forecast::contract_eval`, UI `#saverForecastV2`) with exact two-decimal strings, measured physical growth kept separate from the projected model, and no unconditional days-left figure; see “v3.2.0 forecast verification contract view” below. Physical reclamation on Android remains unverified (only the existing Linux hole-punch tests exist).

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
| **One day** (upstream default depth) | `prune_depth: 2880`, `prune_without_finality: true`, `statements_cache_mb: 256` | 2,880 blocks (about one day) | proofs pruned past the assume-valid checkpoint (compiled checkpoint: block 53,000 in z0 core v3.0.1; 46,500 in v3.0.0) | 256 MiB | fresh installations (automatic mode after the first caught-up sync); optional explicit choice for existing installations |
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
  `run/z0d.json.before-v3`. These legacy rules apply only to a real 2.2.0 origin: the install
  origin is proven from persisted files — `run/install.json` `"origin":"fresh"` (or
  `"origin":"upgrade"`, which is authoritative), a bare `"fresh":true` only with a recorded 3.x
  app version, or `run/migration-v3.json` `complete:true` with `fresh:true`. A fresh 2.2.0 or
  rc11 installation recorded `"fresh":true` with version `"2.2.0 (29)"` / `"2.2.0 (28)"`: the v3
  update treats it as an upgrade of a 2.2.0 installation (and a versionless `fresh:true` is
  never proven fresh), so its keyless `data/z0d.json` still gets the 2.2.0 stock retention,
  while a fresh 3.0.x installation that receives an update keeps a keyless `data/z0d.json`
  untouched. A restored backup carries its origin the same way, decided only from
  `run/install.json` / `run/migration-v3.json` entries the backup itself contained (a
  pre-release rc11 backup carries neither, so its restored installation is an upgrade; a fresh
  2.2.0 backup's own `fresh:true` record is an upgrade too). **Installs already hit by the older
  behaviour (reassessment):** a fresh 3.0.x installation that received a 3.0.1–3.0.3 update
  before `data/z0d.json` existed keeps its original `run/install.json` record
  (`{"fresh":true,"at":…,"version":"3.0.x (NN)"}`: 3.0.0–3.0.3 wrote it once and never rewrote
  it on an in-place update; only a restore wrote `{"fresh":false}`), so its fresh v3 origin is
  still proven on the 3.1.0 update (`"origin":"fresh"`) and the migration leaves its
  `data/z0d.json` untouched (`KEEP`). What the older behaviour already wrote stays: 3.0.1–3.0.3
  created `data/z0d.json` with the legacy stock keys (`prune_depth 40320`,
  `prune_without_finality false`) and the 3.0.x dashboard recorded `run/saver.auto.json`
  (`auto:false`, `user:"auto"`, `profile_depth:0`), so Storage Saver shows Disabled
  (stock-legacy) until the owner chooses a profile explicitly (an explicit, confirmed choice on
  the Storage retention profiles card applies it).
  Storage Saver does not replace that configuration on its own: the same `data/z0d.json` keys
  and `run/saver.auto.json` state can also result from an owner hand-edit of `data/z0d.json` on
  a fresh 3.0.x installation (3.0.x recorded no fingerprint or claim) and no complete or durable
  persisted evidence tells the two apart, so an automatic rewrite could override a
  user-selected retention. A
  `{"fresh":false}` `run/install.json` that carries a 3.0.x version (a 2.2.0-rc10-or-earlier
  upgrade, or a first start interrupted before `install.json` was written) stays
  indistinguishable from a 2.2.0 origin and keeps the conservative legacy rule. The origin
  proof needs no other state file: `run/saver.auto.json` v1 is written by 2.2.0-rc11 and 2.2.0
  too (`profile_depth` is the only field 3.0.x added), and `run/migration-v3.json` is rewritten
  `fresh:false` / `config_action:"LEGACY_STOCK"` by the same 3.0.y update in both a hit fresh
  3.0.x install and a 2.2.0 upgrade — at the hit update itself only: a later 3.0.x update sees
  the `{40320,false}` keys and rewrites the marker with `config_action:"KEEP"`, and the 3.1.0
  migration overwrites it again, so that `LEGACY_STOCK` trace is transient (and a post-hit
  owner re-save is indistinguishable), not durable evidence.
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

## Slashing evidence and watchtowers

An attestation or a session-key registration is a **stake proof inside the block that included
it**. A block older than `prune_depth` (and under the rule's limit) is rewritten to digest form
and its stake proofs are dropped, so equivocation evidence (`submitevidence` /
`submitvoteevidence`, which must carry the original proofs) against an attestation in a pruned
block **can no longer be constructed from this node's own store**. The two evidence paths differ
in the bundled core:

- `submitvoteevidence` (kind 6: a session-key double or surround vote) is accepted only while
  `stake_epoch_of(height) <= period_epoch + EVIDENCE_EPOCHS` with `EVIDENCE_EPOCHS = 7`
  (`finality.rs`): the window runs from the offence period's start to the end of the 7th epoch
  after its epoch — 20,520 to 23,040 blocks on main (7 epochs of 2,880 blocks plus 360-2,880
  blocks depending on the offence period's offset; `key_period_blocks` 360 in the main genesis).
- `submitevidence` (kind 4: a double attestation) has **no epoch or height limit** in the
  ledger (`stake.rs`): it only needs the vote record to be known, the key not yet slashed and
  valid carried proofs, so it stays constructible as long as the original proofs exist somewhere.

The one-day depth of 2,880 blocks is about one epoch and the seven-day depth of 20,160 blocks
about seven epochs — so **both profiles can prune the proof before the `submitvoteevidence`
window closes** (and, for `submitevidence`, at any later time). A bond holder or watchtower must
run an archive node (`archive: true`) or fetch the proofs from an archive node or peers that
still hold the whole block. Evidence already in a block keeps its proofs
(`Evidence` / `VoteEvidence` are exempt from stripping). Routine attest, claim, exit, withdraw,
bond recovery and sync are unaffected.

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
  - **Epoch-root producers require archive mode:** `--epoch-roots` requires archive mode (it is
    refused at startup unless the effective policy is archive mode: `--archive` or
    `"archive": true` in `z0d.json`): an
    epoch root is made of the payment proofs every non-archive policy prunes. `epochs::produce_final`
    names the first pruned payment height in its skip reason (`block H is held without its
    proofs (pruned); an epoch root needs an archive node`). The default policy is unchanged.
- **`patches/android-v3-storage-tests.patch`:** regression test that with punching unsupported
  (`prune::with_punch(false)`) a settled pass rewrites nothing and leaves the store untouched,
  and that with punching working the same pass rewrites the records and reports released bytes.
  `store::tests::holes_are_taken_only_from_whole_blocks_inside_the_range` covers the Android
  alignment helper. `crates/z0-node/tests/pruning_staking.rs` exercises pruning together with
  staking and the wallet witness RPCs: bond, attest + claim, prune below the attestation block,
  a late attestation for the pruned epoch from a second bond, `getanchors` / `getnotepath` /
  `getspendwitness` / `getoriginpath` on the pruned store, resume from the checkpoint, full
  replay of the pruned store (the stripped stake records replay through the REPLAYING bypass),
  a bounded statements cache on the reopened node, the bond exit at epoch 46 (an `#[ignore]`d
  ~66k-block test, run with `--ignored`) and z0d's refusal of `--epoch-roots` without archive
  mode. `crates/z0-node/tests/epoch_roots.rs` gains `produce_final_names_a_pruned_block_and_keeps_going`,
  which prunes an epoch-0 block and checks that `epochs::produce_final` reports the pruned height
  and still produces the root of the next final epoch.
- **`patches/android-statements-cache.patch`** (companion: `patches/android-statements-cache.md`):
  `--statements-cache-mb N` / `statements_cache_mb` caps the statements index
  `blocks.z0.statements`. `put` only appends; a background `statements-compact` thread checks
  the size every 10 s and, past the cap, rewrites the file to its newest entries (oldest dropped
  first; temp file, atomic rename). The new file is built and its bulk synced without the file
  lock (and without the node lock); the file lock `put` waits on is held only for the delta
  merge of the entries appended since the snapshot, the sync of those delta pages and the
  rename/reopen/swap — a block submit waits for that small delta and the rename, never for the
  whole-index rewrite. A stale `blocks.z0.statements.tmp` left by a killed process is removed
  when the index is opened. A compaction failure at startup is not fatal: the limit is reset and
  z0d logs `statements cache compaction failed (...); continuing with the unbounded index` and
  runs the stock unbounded index (the dashboard reports it as a confirmed fallback, not a
  restart loop; the node retries the compaction at its next start, not in the background). A
  miss is rebuilt from the block store on the read that needs it; the startup fill is
  newest-first. Off by default (stock unbounded). In the Storage Saver and one-day profiles the
  cap is 256 MiB. The one-time startup compaction is separate from prune savings and never added
  to them.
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

### Isolated validation (v3.0.2 host z0d + final release-candidate source, 2027-01-02 remediation)

A fresh `cp -a --sparse=never` copy of the same mainnet store (height 49,157, 49,220 records) was
opened by a host x86_64 `z0d 3.0.2 (g634501b)` built with `--features pqzk` (sha256
`7e8018e9…51c3`; `main_proof_checking:true`) and `z0d.json` =
`{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}` (the seven-day
Storage Saver profile), loopback only. The old-build checkpoint was rejected (`checkpoint not
used …; replaying the block store`), the store replayed to height 49,157 in 12 min 10 s, and the
node printed `proofs of blocks 20160 below the tip are dropped` and `statements cache bounded to
256 MiB`. About 2.5 min after open the prune pass logged **`dropped the proofs of 134 stored
blocks (465 MiB reclaimed)`**. `blocks.z0` kept its logical size 45,320,017,638 B while
`st_blocks × 512` fell **45,320,069,120 → 44,832,440,320 B = 487,628,800 B (465.0 MiB) actually
released** on ext4. `blocks.z0.statements` was compacted from 1,330,196,457 B to 243,067,848 B
(under the 256 MiB cap); a fresh v3.0.2 checkpoint was written (417,138,862 B). An on-demand
`getblockinfo` for old heights took 479–488 s with the bounded statements cache (a cache miss is
rebuilt from the block store) and timed out in the capture probes; height/status RPCs stayed
fast. Not verified here: the tablet's F2FS, the app-driven restart flow on a physical device and
the `reclaim` path for stores copied without holes (covered by unit tests). Evidence:
`audit-303/v321/evidence/phase4-final-remediation/storage-saver/`.

### Model projections (not measured)

Projections built on measured record sizes, labelled as projections in the dashboard: steady
state growth after pruning ≈ 209 MiB/day (digest records + statements); lifespan roughly
180–190 days from ≈ 50 GB free above the 5 GiB stop reserve on the seven-day profile, versus
about 6–8 days unpruned; the retained whole-proof window of 20,160 blocks is ≈ 44.4 GB that
pruning does not shrink. The one-day profile keeps far fewer whole proofs (≈ 2,880 × record
size) and prunes more, at the cost of a one-day reorganisation window. These are projections,
not guarantees.

**Statements-cache effect on the projection (independent recalculation, 2026-12-31).** The
209 MiB/day model above predates the 256 MiB statements-cache cap of the v3.0.0 profiles and
treats the statements index as growing without bound. Recalculated from the same measured
inputs (whole-block mean 2.16–2.5 MB; digest record mean 28.7 KB; statements growth measured
at 92.8–107.4 MB/day, long-run mean ≈ 26.6 KB/block; checkpoint ≈ 10 MiB/day, archive
≈ 10 MB/day, witness < 1 MB/day; 2,880 blocks/day): steady-state growth is **196–211 MB/day
(187–201 MiB/day)** without the cap counted — the 209 MiB/day figure sits at the conservative
high end — i.e. a **96.6–97.2 %** reduction relative to the measured unbounded full-node growth
of 6.4–7.0 GB/day, so the published **96–97 %** projection is kept as a conservative headline.
Once the 256 MiB cap binds (after ≈ 2.5–3.5 days at the measured statement growth), the
statements file stops growing permanently (it oscillates between ≈ 192 and ≈ 256 MiB; each
compaction rewrites it — write amplification, not growth), leaving digest records + checkpoint
+ archive + witness at ≈ 104 MB/day (≈ 99 MiB/day), **≈ 98.4 %** below the unbounded node. Both
figures are projections, not measurements; the measured tablet figures are the ones listed
above.

**Units and the different estimates (v3.2.0 clarification).** The earlier **209 MiB/day** model
is **219.15 MB/day** in the dashboard's decimal units (1 MB = 1000² B, 1 GB = 1000³ B). It is
not the same figure as the pre-cap recalculation above (**≈ 196–211 MB/day**, 187–201 MiB/day)
or the capped model (**≈ 104 MB/day**, ≈ 99 MiB/day). All three are projections; none is a
measurement. The 256 MiB cap is applied in the model only — the statements-cache cap has not
been measured over multiple days on the tablet.

### v3.2.0 forecast verification contract view

`forecast::contract_eval` maps the forecast model to `GET /api/storage/forecast` and to the
`#saverForecastV2` section on the Storage and Pruning screens. The contract view is a
**verification surface**: it formats the same model outputs with exact two-decimal decimal
strings and never introduces a new estimate or fallback rate.

- **Fields:** `phase`, `measured_gb_day` (measured **physical allocated** growth, GB/day),
  `logical_gb_day`, `eligibility` (= first retained full-proof block + prune depth), `remaining_blocks`
  (= max(0, eligibility − tip)), `days_to_eligibility`, `extra_gb` (additional growth before
  eligibility), `free_after_gb`, `model_label` (`projected`), `projected_mb_day`,
  `projected_30d_gb`, `reserve_warning`, `reclaim_warning`, and the runtime-only `cutoff`
  (= tip − depth), `unconditional_days_left` (always `false`), `assumes_reclaimed` (always
  `false`), `eligible_now` and `substituted_model_for_measurement` (always `false`).
- **Separations:** measured physical growth is shown apart from logical growth, actual
  reclamation, prune-log counters and the conditional projection. The model is labelled
  `projected` and is never substituted for a measurement. With insufficient samples the values
  are `null` and the card shows **Insufficient samples** / `—`; no unconditional days-left is
  ever presented. `reserve_warning` is set when free space (or projected free space at fill
  end) falls below the stop reserve; `reclaim_warning` is set when the node is unhealthy, prune
  passes are failing and allocated space is still rising — eligibility is not reclamation.
- **Owner fixture numbers (synthetic regression input, not a measurement on the tablet):**
  fill trend **6.63 GB/day**; first eligible block **73,161** (53,001 + 20,160); from tip
  **57,793** → **15,368** blocks, **5.34** days, **35.38 GB** additional growth before
  eligibility and **39.62 GB** free after that growth; projected model **219.15 MB/day** and
  **6.57 GB/30 days**; capped model **104.00 MB/day** and **3.12 GB/30 days**.
  The 6.63 GB/day fill trend is the short filling-phase observation; **do not multiply it by 30
  as a monthly forecast** (that would be a different, unsupported statement). The window is
  the filling window; the 30-day projection is the conditional model output only.
- **Verification status:** the arithmetic is covered by the `forecast.rs` unit tests (18,
  including 4 contract tests) and the owner fixture above. Physical proof pruning and
  reclamation were exercised on 2027-01-02 on an isolated host ext4 copy of a real mainnet store
  with the seven-day Storage Saver profile (`dropped the proofs of 134 stored blocks (465 MiB
  reclaimed)`; `st_blocks × 512` fell 487,628,800 B; logical size unchanged; statements cache
  compacted to 243 MB; see the isolated validation section above and
  `audit-303/v321/evidence/phase4-final-remediation/storage-saver/`). **Physical reclamation on
  Android is not measured here:** the tablet's F2FS, the app-driven Storage Saver restart flow on
  a physical device and actual post-pruning growth on a supported Android test filesystem remain
  unverified.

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
  blocks N%"** after an unclean stop, and pauses restarts. Storage Saver restart requests are
  deferred while the fresh (≤ 90 s) `run/manager.state` reports `replay_active` **or**
  `logs/z0d.log` shows a `z0d: loading blocks ` line — or the `z0d: checkpoint not used (...);
  replaying the block store` line that starts a full replay before the first percent is logged —
  after the last startup/height line of a running z0d, and while the running storage policy is
  unconfirmed (no startup banner written by the current z0d process: the banner must be at least
  as new as the process start, taken from `/proc`, from the app's pid-matched uptime sample in
  `run/manager.state` on Android, or — when neither is readable — from the first time the
  dashboard observed the z0d pid, so a banner left by the previous process never counts; an
  unconfirmed node is **Activation pending** with the `pending-unconfirmed` detail, its
  details show the running policy as “not confirmed yet” instead of the saved profile, and it
  never claims Active or Disabled and never requests a restart). The Android service refreshes
  this state before it handles `run/ctl` and defers the restart while z0d is replaying **or**
  has not yet confirmed that its store is open (its own `height H (replayed R blocks)` /
  `RPC on http` line or a getinfo answer — the first ~1% of a replay prints no loading line);
  the deferred restart is applied once the node is confirmed open and not replaying. No restart
  is ever requested for a replaying node.

## Dashboard presentation

The Storage and Pruning tabs show one calm **Gabara Storage Saver** card. The *configured* policy
is read from `data/z0d.json` and the command line; the *running* policy from the latest `z0d`
startup banner in `logs/z0d.log` (v3 banners: `proofs of blocks N below the tip are dropped` for
past-checkpoint pruning; `… below the tip and under the checkpoint are dropped` for the legacy
checkpoint-only rule; `archive node: no proofs are dropped`; the statements cache line). **Active**
is shown only when the running node matches the saved profile and that policy is confirmed; a
mismatch is **Activation pending**. Other states: **Waiting for initial sync**, **Disabled**,
**Error** (invalid JSON, prune failure, unsupported filesystem or two failed restarts), plus
paused/stopped handling.
- **Prune errors follow the latest prune event (F026):** `last_prune_error` is set only when the
  latest prune-related line in the log tail is a failure (`proof pruning: …`, `proof pruning
  skipped …`, `dropped the proofs of N stored blocks but the file system released no space`); a
  later success (`dropped the proofs of N stored blocks (M MiB reclaimed)`, `gave back N MiB left
  by dropped proofs`) clears it. The startup statements fill line (`statements index: N blocks
  added`) is not a proof-pruning event and leaves a standing prune error untouched.
- **Hole-punch probe is tri-state (F077):** supported, unsupported (only a definite
  EOPNOTSUPP/ENOSYS/EINVAL or a successful punch that released nothing) or unknown — the probe
  failed and is retried after 30 s, keeping the last known answer; the cards show
  “hole punch unknown (checking)” and an unknown probe is never reported as unsupported.
- **Tiny measured values are labelled honestly (F076):** a measured allocated rate below
  1 MB/day shows “Below 1 MB/day” and a lifespan under one day (including 0, at/below the
  reserve) shows “Less than a day” instead of “Collecting samples” or a rounded 0.
- A confirmed startup statements-cache fallback (compaction failed, node running the stock
  unbounded index) is reported in the Active detail (“Statements cache is unbounded: compaction
  failed at startup and the node continues with the stock index (it retries at the next node
  start).”), replaces the “Statements cache bounded to 256 MiB” sentence of the one-day profile,
  explains itself as the one-day profile (never as “Storage Saver is off”), and never triggers a
  restart loop.

- **v3.2.0 forecast verification section (`#saverForecastV2`):** the Storage and Pruning screens also render the contract view (`#fcPhase`, `#fcMeasured`, `#fcEligible`, `#fcRemaining`, `#fcDays`, `#fcExtra`, `#fcFreeAfter`, `#fcModel`, `#fcProjMb`, `#fcProj30`, `#fcReserveWarn`, `#fcReclaimWarn`, plus separate measured, logical, reclaimed and projection lines) — see “v3.2.0 forecast verification contract view” above.
- Measured allocated bytes (`st_blocks`) are reported separately from logical file length and
  from model projections. Savings, prune-log bytes and the one-time cache compaction are never
  added together.
- During the initial sync **and during the first replay** measured growth and lifespan show
  **“Calculating after synchronisation”**. Too few samples show “Collecting samples”; an
  unstable trend “Growth varies”, a flat allocation “Not growing”, an unavailable reading
  “Unavailable”.
- The expandable **How pruning affects recovery** section restates irreversibility, the exact
  flags/keys, eligible height, filesystem/punch support, prune events/errors, the upstream
  distinction and the backup/peer requirement, and states that **equivocation evidence** for
  blocks older than the retention depth cannot be built from this node's store (run an archive
  node or obtain the proofs from a peer; attesting, claiming, exiting and withdrawing are
  unaffected — see “Slashing evidence and watchtowers”).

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
