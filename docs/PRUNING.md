# Gabara Storage Saver — pruning, statements cache and storage reclamation (technical reference)

> **Gabara Storage Saver** is Gabara's product name for this Android app's local storage
> optimisation profile: proof pruning of the official z0 node plus the 256 MiB bounded statements
> cache, driven by `data/z0d.json` and the Android storage patches in `patches/`. It is **Gabara's
> own feature layered on upstream proof-pruning mechanics — not an official Z0 feature**; it does
> not change consensus, block ids/hashes, proof verification, protocol rules or the block-store
> format, and long-term reliability is not guaranteed. The dashboard's normal pages do not use
> the upstream "experimental" wording; the node's startup log still prints the upstream-compatible
> flag name `--prune-without-finality`.
>
> **Defaults.** Proof pruning is off on existing installations (stock defaults). Since
> v2.2.0-rc11 a *fresh* installation arms automatic mode: the app shows **Waiting for initial
> sync**, verifies a sustained caught-up sync, writes the profile
> `{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}` to
> `data/z0d.json` and performs one controlled graceful restart when safe. Existing installations
> and custom `z0d.json` storage settings are never changed automatically; the permanent ON/OFF
> switch is in Settings → Storage, Node & Storage → Storage and Node & Storage → Pruning.
> **Removing older proofs is irreversible**: disabling Storage Saver or rolling back the app cannot
> restore proofs that were already removed. Independent verification of those proofs requires a
> backup containing them or an available peer that still has them.

## What proof pruning does

`blocks.z0` holds one record per block. At typical mainnet activity a block record averages a few
MiB (about 2.2 MB per block at the time of testing; whole proof records dominate). In testing,
an unpruned node grew **≈ 6–6.5 GB/day (≈ 2.3 TB/year)** at the time of measurement; growth
depends on network activity.
Proof pruning releases storage by rewriting old whole-block records as small **digest records**
(the block hash/state commitment, without the full proof bodies) and punching holes in the file
where the filesystem supports it (Linux gnu, F2FS/ext4 on Android).

### Which records are eligible (upstream rules, unchanged)

| Policy | Whole-block records kept for | Rule |
|---|---|---|
| stock (no pruning) | every block | — |
| `prune_depth = 40,320` (two weeks of 30 s blocks) | the last 40,320 blocks | `min(tip − depth, finalized height or checkpoint)` |
| `prune_depth = 20,160` + `prune_without_finality` (Storage Saver) | the last 20,160 blocks | `min(tip − depth, reorg base)` — no finality requirement |
| `archive: true` | every block with its proofs | pruning refused |

- The depth may not be lower than the reorg horizon (20,160 blocks).
- `prune_without_finality` is refused together with `archive`/`epoch-roots` and requires
  `prune_depth ≥ 20160`.
- Only whole blocks deeper than the limit are rewritten; digest records and the newest whole
  blocks stay untouched, so recent blocks remain fully verifiable and reorgs inside the window
  replay normally (the hardening patch restores bodies from stored digests for losing branches).
- Pruning never deletes unfinalized blocks and never changes which blocks the network accepts.
- Trade-off: peers cannot fetch the pruned gap as whole blocks from this node. With finality
  inactive there is no network-finality guarantee for the dropped proofs — they can be
  re-verified only from a backup or a peer that still has them.
- With network finality inactive, stock pruning (and `prune_depth` alone) is capped at the
  compiled assume-valid checkpoint (28,700 blocks in z0 v2.0.0): it releases that initial span
  and then nothing usable as the chain grows. Storage Saver's `prune_without_finality` lifts
  that cap and uses the depth and reorg-base rule above.

### The prune journal and recovery

A pruning pass writes its pending rewrites to the journal `blocks.z0.prune` (cursor, payloads,
checks, a SHA3-512 seal), syncs, applies them to the store, syncs, then empties the journal. On
open a complete journal is finished under the reader gate (`recover`); a torn journal never
reached the store and is dropped. A later pass first completes any journal batch still pending
(hardening patch). A cursor at the end of the file makes the next pass continue from there.

## The Android hole-punch backend (`patches/android-prune-punch.patch`, `-hardening`, `-statements-cache`)

- **Hole punching:** after rewriting a record to digest form the bytes after it are released with
  the filesystem punch-hole operation where available (Linux gnu and Android; on Android the
  whole file-system blocks inside the range are punched). `Pruned::freed` counts the bytes the
  filesystem actually released — never the space a failed call merely aimed at. Where punching
  releases nothing the store is not rewritten.
- **Hardening (`android-prune-hardening.patch`):** finishes a pending journal batch at the start
  of every pass; retries transient hole-punch probe errors instead of caching them; restores the
  body of a pruned losing branch from its stored digest during reorg replay (fixes a silent
  wrong-chain replay) and checks the digest against the block id; adds the default-off
  `--prune-without-finality` option (`prune_without_finality` in `z0d.json`).
- **Bounded statements cache (`android-statements-cache.patch`):** `--statements-cache-mb N` /
  `statements_cache_mb` caps the statements index. The oldest entries are dropped first, misses
  are rebuilt from `blocks.z0`, and the one-time startup compaction is separate from prune
  savings. Off by default (stock = unbounded). In the Storage Saver profile the limit is 256 MiB.
- **Lock fallbacks (`android-lock-fallbacks.patch`):** file-lock fallbacks for Android used by
  the voter/wallet.

## Measured results and projections

Keep these three groups apart: what was measured on the test tablet, what was measured in
isolated validation runs, and what is only a model projection.

### Measured on the test tablet (v2.2.0-rc10 activation, 2026-12-29)

- **At activation: 2,764 MiB (≈ 2.70 GiB)** of physical storage was reclaimed in the app data
  directory (allocated 48,080 → 45,316 MiB; free space +2,762 MiB). Two changes happened then:
  - a one-time startup statements-cache compaction: 1,354,316,926 → 201,578,757 B (≈ 1.07 GiB
    logical; 192.2 MiB remains, 75% of the 256 MiB cap);
  - the first prune pass: 467 blocks, 1,677 MiB logged.
  This 2.70 GiB is the overall measured drop in allocated storage; the dashboard card keeps
  punched space, prune-log bytes and the cache as separate figures and never adds them together.
- **The following hour (a single-hour observation, not a daily rate):** 6 more prune passes
  (53 blocks, 150 MiB logged; cumulative logged 1,677 → 1,827 MiB). `blocks.z0` grew +311 MiB
  in length (45,135 → 45,446 MiB) while its allocated size grew only +158 MiB (43,502 →
  43,659 MiB, rounded). That +158 MiB includes the prune passes and active proving and is far
  below the unpruned ≈ 6–6.5 GB/day (measured pre-pruning on the tablet: ≈ 6.0–6.3 GB/day), but
  one hour **cannot** be read as a daily rate; no multi-day series was measured.

### Isolated validation (v2.2.0-rc8, disposable store copies — not a live-wallet run)

The storage stack was validated on disposable mainnet store copies and synthetic fixtures:

- **Reclamation:** experimental pruning on a mainnet store copy rewrote 134 old records to digest
  form and reclaimed **487,628,800 B (465.0 MiB)** of physical allocation from a single catch-up
  pass, with the store scan clean afterwards (record count and checksums valid).
- **Interrupted pruning:** two SIGKILLs with pending journals; each restart recovered the journal
  before reading records, kept the cursor and finished the next pass without redo or skip.
- **Replay parity:** an unmodified official node replayed the pruned store from genesis with
  identical block ids/state/statements; a patched node replayed from the checkpoint identically;
  the official binary rebuilt a deleted statements index from the pruned store.
- **Bounded cache:** a 256 MiB cap compacted a 1,325,448,861 B (1.3 GB) index to ≈ 201 MB;
  evicted ranges were rebuilt on read and answered identically to the official node.

### Model projections (not measured)

These figures come from a model built on measured record sizes and are labelled projections in
the dashboard. They are not multi-day measurements and can change with network activity.

- **Steady-state growth after pruning:** digest records plus statements ≈ 209 MiB/day
  (0.21–0.23 GB/day).
- **Lifespan:** about 180–190 days from ≈ 50 GB free above the 5 GiB stop reserve, versus
  about 6–8 days unpruned. The recommended free internal storage is **60 GB or more**, and
  requirements grow as the blockchain grows; with more free space above the reserve the model's
  lifespan grows roughly in proportion.
- **Fixed retained window:** the latest 20,160 blocks kept as whole proofs are about
  20,160 × 2.2 MB ≈ 44.4 GB that pruning does not shrink.
- **Dashboard model (`model_optimised`):** the dashboard's own projection has shown
  156.48 MB/day and ≈ 258 days; it is explicitly a model projection, not a measurement.
- **Earlier estimates:** previous rough figures (≈ 0.23 GB/day, 6–8 months on a 128 GB tablet)
  were model projections too, not measurements.

## How to enable

### Fresh installation (v2.2.0-rc11 automatic mode)

1. After the wizard, Storage Saver is ON and shows **Waiting for initial sync**.
2. Once the node is genuinely caught up (running, RPC answering, at least one outbound peer, a
   fresh tip, not stalled) and stays so for a sustained period with the height advancing, the app
   merges the profile into `data/z0d.json` and asks the node for **one graceful restart**.
3. The restart is deferred while a wallet operation is busy, a voting duty is active, the node
   was stopped on purpose or storage is paused. At most two attempts are made before the app
   reports an error instead of looping.
4. When the running node reports the profile the state becomes **Active**. Network finality is a
   separate protocol state and is never required.

### Existing installation or manual control

- Use the permanent switch (Settings → Storage or Node & Storage → Storage / Pruning). Turn it ON
  to save the profile and restart once when safe; turn it OFF to remove the profile keys and
  restart once if the node is still pruning. **OFF is permanent** — automatic mode never turns it
  back on. Disabling cannot restore proofs already removed.
- Or edit `files/z0/data/z0d.json` by hand (`prune_depth`, `prune_without_finality`,
  `statements_cache_mb`, `archive`; unknown keys are rejected by `z0d`) and restart the node.
  Example: `config/z0d.rc9-storage.json.example`.
- A custom storage configuration is never overwritten: automatic mode stands down when the
  configured policy is not the Storage Saver profile.

## Dashboard presentation

The Storage and Pruning tabs show one calm **Gabara Storage Saver** card. The *configured* policy
is read from `data/z0d.json` and the command line; the *running* policy from the latest `z0d`
startup banner in `logs/z0d.log`. **Active** is shown only when the running node matches the
saved profile; a mismatch is **Activation pending**. Other states: **Waiting for initial sync**,
**Disabled**, **Error** (invalid JSON, prune failure, unsupported filesystem or two failed
restarts), plus paused/stopped handling.

- **Network finality** is reported separately (`Network finality · Inactive/Active`); an active
  profile without finality is never marked "Not ready".
- The card shows Available storage, Physical blockchain size (allocated of `blocks.z0`, logical as
  sub-text), Actual space reclaimed (`logical − allocated`; prune-log-reported bytes separate),
  Measured daily growth, Estimated remaining lifespan (to the 5 GiB stop reserve; labelled
  estimate), Storage Saver status, Statements cache, Prune passes reported, Logical growth
  (`blocks.z0` file length, explicitly not the physical allocation) and Optimised growth (model
  projection, labelled not measured). Savings, prune-log bytes and the one-time cache compaction
  are never added together.
- During the initial sync measured growth and lifespan show **“Calculating after
  synchronisation”** (“Waiting for node” when offline); afterwards only measured physical
  (allocated) samples are used. Too few samples show “Collecting samples”; a trend that is too
  variable shows “Growth varies”, a flat or shrinking allocation “Not growing” and an
  unavailable reading “Unavailable”. The former hardcoded 6,500 MB/day estimate was removed in
  v2.2.0-rc11.
- The expandable **How pruning affects recovery** section restates the irreversibility, the exact
  flags/keys, eligible height, filesystem/punch support, prune events/errors, the upstream
  distinction and the backup/peer requirement.

## Configuration (`data/z0d.json`)

```json
{"prune_depth": 20160, "prune_without_finality": true, "statements_cache_mb": 256}
```

- `prune_depth` — whole-block window (blocks); upstream default 40,320; Storage Saver 20,160.
- `prune_without_finality` — boolean (default false); allows pruning past the checkpoint without
  network finality; a deeper-than-reorg-horizon depth is still required.
- `statements_cache_mb` — bounded statements index in MiB (0 or absent = stock unbounded index).
- `archive` — `true` keeps every block with its proofs; pruning is refused.
- `peers`, `seeds`, `proxy`, `dandelion`, `discovery`, `outbound`, `advertise`, `upnp` — upstream
  node options accepted in the same file; other keys are rejected by `z0d`.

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
