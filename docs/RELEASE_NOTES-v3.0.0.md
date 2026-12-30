# Gabara Z0 Android v3.0.0

**Z0 core v3.0.0 update — ready before mainnet block 60,480 (expected 2 January 2027).**

Gabara Z0 Android **3.0.0** (versionCode **30**) replaces the embedded Z0 core with official
**Z0 v3.0.0** from the corrected upstream build, commit
**`06473144918d9bb972201fb76bb689c952ef7697`** (the initial `970f6fa` build could stop at
"loading blocks" on a node that keeps only recent proofs; this release uses the replacement
`0647314` build named in the upstream release). The node (`z0d`), wallet (`z0-wallet`), wallet
RPC (`z0-wallet-rpc`), finality voter (`z0-voter`), payment prover (`pa2-prover`) and stake
prover (`sa2-prover`) are rebuilt from that source for ARM64. The network bundle is the
official v3.0.0 mainnet bundle (114 files; `genesis.json` unchanged, SHA-256 `95d11590…618c`).
The optional CPU miner stays on upstream `z0-Miner` v1.0.0 (no newer release).

## What the new core brings (by block height, enforced by the official code)

- **Block 60,480:** payment suite 5 `PA2-MAIN-D2W` (`pa2-d2w-pqzk`) — smaller payment proofs;
  suite 4 stays accepted until block 80,640. Free short-address registration (Argon2id proof of
  work). The staking claim window becomes seven epochs. Weekly voting keys.
- **Block 63,360 (epoch 22):** reward claims weighted by the bond's finality votes
  (`getparticipation`).
- **Block 72,000:** emission reset (8.92 Z0 per block, falling by 1/75 every 87,600 blocks; cap
  63,000,000 Z0; miner parent reward share 5% → 100% at block 3,153,601).
- **Block 80,640:** suite 4 retired.
- Upstream node improvements: a new default proof-retention depth (one day, 2,880 blocks) with
  `--prune-depth N` and `--archive`, checkpoints for main blocks 1–46,500, a checkpoint written
  at every graceful stop, real "loading blocks N%" replay progress, digest-form reclamation on
  more file systems, a public light-wallet RPC with staking, and many fixes.

Gabara does not change consensus, proof verification or network rules, and the app never
switches the clock.

## Upgrading from 2.2.0 — what happens on the tablet

1. **Back up first** (wallet backup / recovery phrase, voter key and vote journal). Proofs
   already pruned before the update stay pruned.
2. **Settings → Updates → Check for Updates** in the 2.2.0 app finds this release. The app
   checks the SHA-256 checksum, package name, versionCode 30 > 29 and the same production
   signing certificate before Android asks you to confirm. Installation is refused while a
   wallet operation is in progress. Your wallet, voter key and vote journal, chain data,
   settings and backups stay in place.
3. **First start:** the app first migrates its bundled files safely — every binary and new
   network file is staged, verified by SHA-256 and atomically renamed; the 24 new suite 5 files
   (`payment-suites/pa2-main-d2w`, `pa2-test-d2w`) are added while the 90 existing network
   files are already identical. Unknown modifications are never overwritten; nothing in the
   data directory is replaced. Details: `docs/MIGRATION_V3.md`.
4. **First replay:** the new core opens the stored chain by replaying it once (a 2.2.0
   checkpoint cannot be reused). This validates the stored blocks and can take a while on a
   tablet. The app shows **"Replaying saved blocks N%"** from the z0d log and does **not**
   restart the node while the replay makes progress. Please do not force-stop it; if Android
   stops the app the replay simply starts again.
5. **After the replay:** the node answers RPC and syncs; a fresh checkpoint is written on the
   next graceful stop.

## Your storage settings are preserved

- **Storage Saver ON** (20,160 blocks, 256 MiB statements cache) keeps its exact meaning.
- **Archive mode** is unchanged.
- **Custom depths** keep their depth; a depth that was capped at the assume-valid checkpoint
  keeps that rule (`prune_without_finality: false`).
- **Storage Saver OFF / stock** keeps the 2.2.0 stock retention — 40,320 blocks (two weeks) of
  proofs, pruned only below the assume-valid checkpoint, unbounded statements cache. It is not
  silently switched to the new core's more aggressive one-day default.
- **New optional profiles** (Node & Storage → Storage / Pruning, Settings → Storage): **Seven
  days** (20,160), **One day** (2,880, the upstream default depth — shorter reorganisation
  window, confirmed explicitly) and **Stock** (40,320, checkpoint only). Fresh installations arm
  the one-day profile with the 256 MiB cache automatically after the first caught-up sync.
- Disabling Storage Saver now writes the stock retention profile instead of removing the keys,
  because on v3.0.0 removing them would select the more aggressive one-day default.

Hole punching on Android releases space with `fallocate` on whole file-system blocks; pruning
is skipped on a file system where punching releases nothing, and the reported reclaimed bytes
are only the bytes actually released. Measured allocated storage, logical file size and model
projections stay separate figures.

## Versions shown separately

The app shows the **app version** (3.0.0 (30)) and the **embedded core** (3.0.0 (g0647314))
separately, plus the version the running `z0d` reports. `data/installed-releases.json` is
refreshed to the v3.0.0 pins (`z0-Network/z0` v3.0.0, `z0-Wallet` v3.0.0, `z0-Miner` v1.0.0).

## Validation

Host-side checks for this release: upstream v3.0.0 tests, the Android patch tests, dashboard
and updater Cargo tests, the Java helper and asset-migration tests, the hole-punch tool, the
update health test, the UI self-test with fixtures (307 checks), the API smoke test, the update
simulation, the privacy scanner on the exact source and release artifacts, and the **published
v2.2.0 updater** exercised against realistic v3.0.0 release metadata (version selection, asset
and checksum selection, allowed hosts, 250 MiB APK cap). The in-place update from the
production-signed 2.2.0 APK to this APK was **not** observed on a physical Android device in
this release run; see the release report for the substitute tests and their limits.

## Release assets

- `GabaraZ0Node-v3.0.0-release.apk` — production-signed, non-debuggable, versionCode 30, ARM64
  (Android 9+); the same signing certificate as v2.2.0.
- `GabaraZ0Node-v3.0.0-release.apk.sha256` — SHA-256 of the APK.
- `GabaraZ0Node-v3.0.0-source.zip` — sanitised source at the tagged commit.
- `GabaraZ0Node-v3.0.0-source.zip.sha256` — SHA-256 of the source archive.
- `SHA256SUMS` — the checksums of both files.
