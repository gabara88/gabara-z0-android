# Contributing to Gabara Z0 Node

Thanks for helping. This project packages and supervises the official Z0 node on Android; the
consensus rules, block format and network protocol live upstream in
[z0-Network/z0](https://github.com/z0-Network/z0) and must not be changed here.

## Ground rules

- **No consensus changes and no bypassing finality.** The Android pruning patch only changes how
  already-eligible proofs are released on disk; it never changes which blocks may be pruned.
- **Never commit secrets or personal data**: no keystore, password, voter key, journal, wallet
  file, dashboard/RPC token, pairing secret, personal path, device serial, personal IP address,
  real balance/transaction history or production chain database. Debug keystores are generated
  locally and ignored.
- Keep the upstream trees in `native/` pristine (unmodified release snapshots). Put every local
  change in `patches/` so it can be reviewed and offered upstream.
- Do not silently change the Storage Saver seven-day profile depth (20,160 blocks) or the stock
  retention profile (40,320 blocks, checkpoint only) and never delete unfinalized blocks. The
  one-day profile (2,880 blocks, the upstream z0 3.0.0 default) is the explicit fresh-install /
  opt-in choice and must stay clearly labelled as a shorter reorganisation window.
- Test fixtures and screenshots must use fictitious demo wallets and devices only.

## Where changes go

| Change | Location |
|---|---|
| Android app (service, receivers, screens, bridge) | `app/` |
| Dashboard, JSON status, UI, soak logger | `dashboard/src/` |
| Release checker | `dashboard/updater/` |
| Changes to upstream z0 code | `patches/*.patch` against pristine `native/z0` |
| Build / deploy / scan tooling | `scripts/` |
| Tests and fixtures | `tests/host/`, `tests/ui/`, `tests/punchtest/`, `tests/locktest/` |
| Documentation | `docs/`, `README.md`, `CHANGELOG.md`, `SECURITY.md` |

## Building and testing before a pull request

```bash
# 1. host-side tests (no device needed)
(cd dashboard && cargo test --release --locked)            # 359 tests on Windows / 377 on Linux in Docker (incl. unix-only tests) for the final v3.2.0 candidate (the v3.1.0 line was 131 on Windows / 135 on Linux incl. the 4 unix-only tests; Linux run verified 2027-01-01)
(cd dashboard/updater && cargo test --release --locked)    # 13 tests
Z0_JDK_BIN=/path/to/jdk17/bin bash tests/host/run_java_tests.sh   # 3142 checks = 367 JavaHelpers + 88 StoragePolicy + 126 AssetSync + 102 SyncPolicy + 97 NodeRpcJson + 204 C2Helpers + 30 WP3 + 41 WP4 + 276 VoteJournalRecovery + 453 WalletAlertsPolicy + 433 WalletAlertsDelivery + 565 WatchHelpers + 315 WatchScanner + 45 WP4InstallGuard (v3.1.0 line: 367 + 63 + 126 + 102 + 97 + 204 + 30 + 41 + 45 checks = 1075)
bash tests/host/test_android_hardening.sh                   # 2026 Android source-contract checks
bash tests/host/run_native_tests.sh                             # eleven-patch native stack: z0-wallet + z0d bin tests on a clean patched copy
bash tests/host/run_native_tests.sh --node-tests               # also the z0-node statements, statements_cache, prune, pruning_staking and epoch_roots produce_final suites (the ~66k-block bond-exit test is #[ignore]d)
bash tests/host/test_update_health.sh                       # 20 checks
bash tests/host/test_update_android.sh                      # 220 checks (update_android.sh host tests)

# 2. UI self-test and API smoke (fictitious fixtures; see tests/ui/README.md)
rustc --edition 2021 -O tests/ui/fixture_server.rs -o tests/ui/fixture_server
tests/ui/fixture_server &
bash tests/ui/api_smoke.sh
bash tests/ui/update_sim_test.sh

# 3. ARM64 build from source (applies patches/ to native/z0 automatically)
export ANDROID_NDK_HOME=/path/to/android-ndk-r28c RUSTUP_TOOLCHAIN=1.96.0
bash scripts/build_android.sh
Z0_JDK_BIN=... Z0_BUILD_TOOLS_DIR=... Z0_ANDROID_JAR=... bash scripts/build_apk.sh

# 4. privacy scan before sharing any build
bash scripts/secret_scan.sh --all-files --terms /path/to/private-terms.txt
```

See [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md) for toolchain versions and environment variables.
If your change touches `patches/`, run the z0-node tests it enables (`cargo test -p z0-node --lib`,
`--test prune`, `--test prune_finality`, `--test prune_reorg`, `--test statements_cache`,
`--test pruning_staking` — the ~66k-block `bond_exit_after_pruning_replays` is `#[ignore]`d and
only runs with `--ignored` — and `--test epoch_roots produce_final_names_a_pruned_block`) on a
Linux host with the patch applied; `bash tests/host/run_native_tests.sh --node-tests` runs the
statements, pruning_staking and epoch_roots produce_final targets in CI.

## Pull requests

- Describe what changed, why and how you tested it (commands and results).
- Keep unrelated changes separate; one topic per pull request.
- For changes to pruning code, explain the effect on unfinalized blocks, the prune journal and
  recovery, and filesystems without hole punching.
- Never include real wallet data, tokens, device serials, personal paths or screenshots from a
  real wallet.

## Upstream

Found a bug in z0d, the voter, the wallet or the miner themselves? Please report it to the
appropriate upstream repository as well — patches here aim to be upstream-ready.
