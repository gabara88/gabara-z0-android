# Gabara Z0 Android v3.0.3

**Core update — Z0 core v3.0.1 (faster sync). App 3.0.3 (versionCode 33), same production signing key.** No consensus change: Z0 v3.0.0 and v3.0.1 follow the same chain. No wallet, voter, chain or settings data is touched by the update.

## What changes: the embedded core is now Z0 v3.0.1

The app's embedded Z0 core moves from v3.0.0 (`3.0.0 (g0647314)`) to **v3.0.1** — upstream
commit `db20455`; `z0d version` and `getinfo` report `3.0.1 (gdb20455)`. Upstream's notes for
z0 v3.0.1: *"Faster sync. No consensus change: 3.0.0 and 3.0.1 follow the same chain. Updating
is optional for home nodes and recommended for pools and exchanges."* From its changelog:

- A node that is behind downloads different blocks from several peers at once and connects them
  in order. The block the chain waits for is asked of a second peer after 15 s, and a peer that
  sends nothing for 120 s is left out.
- The payment proofs of downloaded blocks are checked on several threads before the blocks are
  connected.
- The ids of main-chain blocks **1 to 53,000** ship as checkpoints (46,500 in v3.0.0).
- Updated header check for the parent chain relay.
- Wallet changes in the `z0-wallet` crate and desktop-wallet changes travel in the same
  upstream release.

Why it matters on a tablet: blocks covered by the compiled checkpoints are accepted without
re-verifying every proof, and past them every block must be verified in full. The v3.0.0 core
did that one block at a time from one peer (about 2–10 blocks per minute on a Galaxy Tab A11+);
v3.0.1 reaches block 53,000 with checkpoints, downloads from several peers at once and verifies
proofs on several threads.

## What stays the same

- Same production signing key as v3.0.0 – v3.0.2; installs over 3.0.2 in place from
  **Settings → Updates** (Android's confirmation dialog, fixed in v3.0.2).
- The Android patches are unchanged (lock fallbacks, storage hole punching, statements cache,
  wallet owner binder and dry-run safety) and apply to the v3.0.1 source without modification.
- The mainnet network bundle is unchanged: the same 114 files are byte-identical to the
  `network/` folder of the official v3.0.1 release archive.
- Wallet, voter key and vote journal, chain data, settings and Storage Saver settings are kept.
  On the first start after the update the node restarts with the new binaries; the restart
  checkpoint of the old build is not reused, so the stored blocks are replayed once. Blocks at
  or below 53,000 are covered by the new checkpoints and digest-form records replay without
  their proofs, so the replay is short for the stored range.
- `z0-miner` stays at upstream z0-Miner v1.0.0 (unchanged).

## Validation

Host-side checks: dashboard 48 tests, updater 4, host Java helpers 86, StoragePolicy 57,
AssetSync/ReplayLog 71, update health 18, published v2.2.0 updater compatibility 44, API smoke
189, update simulation 45, UI self-test 314/314, the six patches applied in sequence to the
pristine v3.0.1 tree (build and CI), the privacy scanner on the exact source and release
artifacts, and both the published v2.2.0 and v3.0.0 updaters against the live metadata (3.0.2
→ 3.0.3 offered). The in-app update from 3.0.2 to 3.0.3 on the test tablet is exercised after
publication; see the release report for the result.

## Release assets

- `GabaraZ0Node-v3.0.3-release.apk` — production-signed, non-debuggable, versionCode 33, ARM64 (Android 9+); the same signing certificate as 3.0.2, 3.0.1, 3.0.0 and 2.2.0.
- `GabaraZ0Node-v3.0.3-release.apk.sha256` — SHA-256 of the APK.
- `GabaraZ0Node-v3.0.3-source.zip` — sanitised source at the tagged commit.
- `GabaraZ0Node-v3.0.3-source.zip.sha256` — SHA-256 of the source archive.
- `SHA256SUMS` — the checksums of both files.
