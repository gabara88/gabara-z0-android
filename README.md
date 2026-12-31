# Gabara Z0 Android

> [!WARNING]
> **⚠️ Experimental software — Use with caution**
>
> Gabara Z0 is an independently developed Android application created by a Z0 enthusiast. It is unaffiliated with the official Z0 development team.
>
> This application has been tested on my own devices. Compatibility, stability and security cannot be guaranteed across all devices.
>
> Please test with an empty wallet before using real funds. Always maintain secure backups of your wallet and recovery phrase.
>
> Use at your own risk. Feedback, improvements, contributions and forks are welcome.

Run a Z0 node on your phone or tablet, even when your PC is off. Manage your wallet, staking, voting and optional pool mining in one dashboard.

> [!NOTE]
> **v3.1.0 release candidate — remediation (versionCode 34), not yet published.** App **3.1.0** is the v3.1.0 remediation release candidate on the local `fix/wp1-safety` branch, awaiting the owner's approval. It is **not yet published on GitHub** (the latest published release remains **v3.0.3**), and the locally built release candidate is **test-signed** — the production-signed release is prepared separately and requires the owner's separate approval. The embedded Z0 core is unchanged at **v3.0.1** (commit `db20455`; no consensus change) plus ten client-side patches on Z0 v3.0.1 and the `miner-parent-watch` patch on z0-Miner v1.0.0. v3.1.0 fixes audit findings across security and safety (wallet auto-lock tied to user actions, Keystore auth-bound saved-passphrase vault v2 with v1 migration, re-lock after system prompts, backup/restore gates, voting-journal `.old` carry-over, pairing-code log privacy, Recents/FLAG_SECURE, kernel file-lock fallback, fresh-auth gates, loopback-only network security config), synchronisation truth and watchdog reliability, Storage Saver storage-key ownership and database recovery, updater version selection, update tooling and install UX, mining controls, bond statuses, the Android Back button and accessibility. When published, the production upgrade from v3.0.3 is signed with the same official key and installs in place (wallet, voter key and vote journal, chain data, settings and Storage Saver state kept). See [docs/RELEASE_NOTES-v3.1.0.md](docs/RELEASE_NOTES-v3.1.0.md) — expected asset name `GabaraZ0Node-v3.1.0-release.apk` once published — and the earlier [docs/RELEASE_NOTES-v3.0.3.md](docs/RELEASE_NOTES-v3.0.3.md), [docs/RELEASE_NOTES-v3.0.2.md](docs/RELEASE_NOTES-v3.0.2.md), [docs/RELEASE_NOTES-v3.0.1.md](docs/RELEASE_NOTES-v3.0.1.md), [docs/RELEASE_NOTES-v3.0.0.md](docs/RELEASE_NOTES-v3.0.0.md) and [docs/MIGRATION_V3.md](docs/MIGRATION_V3.md).

![The white G sits above a closed eye when spending is locked. The eye opens when spending is unlocked.](docs/images/gabara/wallet-eye.gif)

*An open eye means spending is unlocked. Staking can continue with the eye closed.*

## App screens

A few screens of the app's dashboard, captured from the fixture server with fictitious demo data. None of them shows wallet balances or addresses; the full capture set stays local and is not published.

| **System → Resources** — live CPU, memory, battery and storage readings | **System → Services** — service controls and process status |
| :---: | :---: |
| ![System Resources screen: CPU, memory, battery and free storage charts](docs/images/gabara/system-resources.png) | ![System Services screen: service controls and process list](docs/images/gabara/system-services.png) |

| **Staking & Voting → Voting** — voter process, finality and key registration | **Settings → Appearance** — dark and light themes, bundled offline assets |
| :---: | :---: |
| ![Staking and Voting screen: voter process, finality and key registration schedule](docs/images/gabara/staking-voting.png) | ![Settings Appearance screen in the light theme](docs/images/gabara/settings-appearance.png) |

| **System → Device** on a tablet — compatibility verdicts for this device | **Node & Storage → Storage** on a phone — Storage Saver controls |
| :---: | :---: |
| ![System Device screen on a tablet portrait viewport: device detection and feature compatibility](docs/images/gabara/tablet-device.png) | ![Node and Storage screen on a phone viewport with Storage Saver disabled](docs/images/gabara/phone-storage.png) |

## Will the APK work on my device?

| Requirement | What to check |
| --- | --- |
| Device | Android 9 or newer on a 64-bit ARM phone or tablet (`arm64-v8a`). No root required. |
| Memory | At least 4 GB RAM. 6 GB or more recommended. |
| Storage | 60 GB or more of free internal storage recommended for an unpruned node — requirements grow as the blockchain grows. The block file alone used about 46 GB in one test, and an unpruned node grows about 6–6.5 GB/day. Fresh installs arm the one-day proof profile (2,880 blocks + 256 MiB statements cache) after the first caught-up sync; Storage Saver (seven days, 20,160 blocks) is a switch. |

This build doesn’t support 32-bit ARM or x86 devices. It can’t store the chain on a microSD card or USB drive.

## Get started

1. **Verify the APK.** Download the latest published release APK (`GabaraZ0Node-v3.0.3-release.apk`; once the v3.1.0 release is approved and published, the asset will be `GabaraZ0Node-v3.1.0-release.apk`) from the [GitHub releases page](https://github.com/gabara88/gabara-z0-android/releases) (or another trusted source) and check the SHA-256 against the release checksum. Later releases can be installed directly in the app under **Settings → Updates**.
2. **Open the app on Wi-Fi.** Follow setup (it asks for notifications and the battery-optimisation exemption) and check the background-reliability steps for your device under **System → Device**.
3. **Check sync.** Under **Node & Storage → Node**, look for peers and a block height approaching the [latest block](https://explorer.z0.network/).

## How Storage Saver works

The first sync downloads the chain, so storage grows quickly at first. Wait for the sync to finish before judging daily growth. In **Node & Storage → Storage**, watch **Available storage** and **Physical blockchain size** (the space actually used on disk; the file's full length is shown underneath).

**Fresh installations arm the one-day profile automatically.** In v3.0.0 a new installation starts with **Storage Saver** in **Waiting for initial sync**. Once the node is genuinely caught up — running, answering, with peers and new blocks arriving — and stays that way, the app saves the **one-day profile** (`prune_depth 2880`, the upstream z0 3.0.0 default depth, with the 256 MiB statements cache) and performs **one controlled graceful restart** when no wallet operation or voting duty is active. The status becomes **Active** once the node runs with those settings. Network finality (a separate network-wide state shown next to the status) is not required. The one-day profile keeps only about one day of full proofs, so a reorganisation deeper than 2,880 blocks is not followed.

**Your ON/OFF choice is permanent.** Turn Storage Saver on or off in **Settings → Storage**, **Node & Storage → Storage** or **Node & Storage → Pruning**. The five statuses are **Active**, **Waiting for initial sync**, **Activation pending** (saved and waiting for the node restart), **Disabled** and **Error**. ON selects the seven-day Storage Saver profile (20,160 blocks + 256 MiB cache). OFF selects the **stock retention profile** (40,320 blocks, proofs pruned only below the assume-valid checkpoint, unbounded statements cache — the z0 2.2.0 stock rule), not the more aggressive one-day default: on z0 3.0.0 a node without prune settings keeps only one day. A **Storage retention profiles** card offers the three explicit choices — **Seven days** (20,160), **One day** (2,880, upstream default) and **Stock** (40,320, checkpoint only) — each confirmed before it is saved. Turning Storage Saver off is permanent — automatic mode never turns it back on. Existing installations keep their storage settings through the v3.0.0 migration (Storage Saver ON stays 20,160; archive and custom depths are kept; an opt-out keeps the 2.2.0 stock retention), and custom `z0d.json` settings are never overwritten.

When active, **Storage Saver** keeps the latest **20,160 blocks** in full (the one-day profile keeps 2,880). It can replace eligible older blocks with summaries and free space on supported devices. It limits the statements cache (a rebuildable lookup index of block statements) to **256 MiB** and rebuilds older entries as needed.

> [!IMPORTANT]
> **Pruning permanently removes older proofs.** Turning Storage Saver off won’t bring them back, and a reorganisation deeper than the proofs kept is not followed. You’ll need a backup or another node that still has those proofs.

<details>
<summary><strong>Tablet results and Windows comparison</strong></summary>

On the test tablet (measured when Storage Saver first activated), pruning and the one-time cache reduction freed **2.70 GiB** of disk space. Over the next hour the block file grew by **311 MiB** in file length but used only **158 MiB** of additional disk space. One hour can’t establish a daily savings rate. Longer-term figures are labelled: the **Optimised growth** projection and, until enough measured samples exist, the lifespan estimate are projections or estimates — not multi-day measurements; **Measured daily growth** comes from measured physical (allocated) samples (3 stable samples over at least 20 min). [docs/PRUNING.md](docs/PRUNING.md) lists the measured results separately from the model projections.

The official Z0 v3.0.0 release reclaims digest-record space on Linux, macOS and Windows; Gabara's Android build uses `fallocate` hole punching on whole file-system blocks (ext4/F2FS), skipped automatically on a file system where punching releases nothing. No Windows benchmark was run.

</details>

## Security and safe testing

- **Keep your dashboard token private.** Manage it in **Settings → Access & security**. Your wallet has a separate passphrase.
- **Use an empty test wallet.** Never import a funded wallet. Keep your [24 recovery words](https://z0.network/docs/) private and offline.
- **Verify your backup** before clearing data or [uninstalling](https://developer.android.com/training/data-storage/app-specific). Both remove local app files.
- **Use one active voter per identity.** Never run a duplicate or roll back the voting journal.
- **Before sharing screenshots or logs**, hide balances, addresses, QR codes, tokens and personal details.

<details>
<summary><strong>See the storage and staking screens</strong></summary>

**Storage Saver** is ON and **Active**: the card shows the ON/OFF switch, the running profile, available storage, physical and logical size, reclaimed space, measured growth and cache usage. This example uses demo figures.

![Gabara Storage Saver active with its ON/OFF switch, measured physical figures and cache readings](docs/images/gabara/storage-saver.png)

**Automatic attestations** have their own status. Here, spending is unlocked and the staking daemon is stopped.

![The staking daemon is stopped and the wallet is unlocked for spending](docs/images/gabara/attestations.webp)

</details>

## Updates

In **Settings → Updates** (also **Node & Storage → Updates**) the **Gabara App Updates** card checks the project's GitHub Releases repository (`gabara88/gabara-z0-android`) automatically every 12 hours while the node service runs, or when you tap **Check for Updates**. It shows the newest available version, its release notes, the download size and the update package. Before anything is installed the app verifies the APK's SHA-256 checksum, package name, a strictly newer versionCode and the signing identity, then asks you to confirm (and Android asks again). Your wallet, voter key and vote journal, chain data, settings and Storage Saver settings stay in place across an update. Downgrades and differently signed builds are refused, and installation is blocked while a wallet operation is in progress. The updater selects the highest version among all published (non-draft) releases, not simply the newest-created one; stable installations are offered stable releases only, and a release whose tag carries a pre-release suffix (for example `v4.0.0-rc1`) is treated as a pre-release too, even when GitHub does not mark it as one. Tags `vX.Y.Z`, `X.Y.Z` and `android-vX.Y.Z` are understood (at least a `major.minor` core; date-like tags such as `2026-12-31` or `2026.12.31` are not versions). If the installed version cannot be read as a version, or no published release tag can be read as a version, the card says 'Cannot compare versions' (naming the tag and installed version) instead of claiming the app is up to date; when some tags are not versions and others are valid, the valid releases are compared and reported and the unreadable tags are listed as ignored (`ignored_tags`). Official z0 upstream releases are listed separately and are never installed as app updates.

## Install and build from source

**Current release: `v3.1.0` (versionCode 34) — release candidate on branch `fix/wp1-safety`, awaiting owner approval; not yet published on GitHub and not production-signed. The latest published release remains `v3.0.3` (versionCode 33).** Embedded core: Z0 v3.0.1 (commit `db20455`, unchanged from 3.0.3; no consensus change) plus ten client-side patches on Z0 v3.0.1 and the `miner-parent-watch` patch on z0-Miner v1.0.0. The test-signed release candidate was built and tested on the host with fictitious fixtures; device acceptance of the v3.1.0 Android runtime paths (device-lock/Keystore prompts, Recents/FLAG_SECURE, SAF backup/restore, in-app update install, mining controls, sync/watchdog behaviour) is pending — the live tablet was not touched. The v2.2.0 build was tested on one Samsung Galaxy Tab A11+ (ARM64, Android 16) during development, where 3.0.0 → 3.0.2 was installed with `adb install -r`; the in-app update to 3.0.3 on a physical device (Settings → Updates with Android's confirmation dialog) and the v3.0.0 in-place update from the signed v2.2.0 APK were not observed before that release (see [docs/MIGRATION_V3.md](docs/MIGRATION_V3.md) and the release notes for the substitute tests). This is an independent community project, unaffiliated with the official Z0 development team.

Build the APK from this repository (see [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md)) and install it on an ARM64 Android 9+ device, then follow [docs/INSTALLATION.md](docs/INSTALLATION.md).

```bash
export ANDROID_NDK_HOME=/path/to/android-ndk-r28c
export RUSTUP_TOOLCHAIN=1.96.0
export Z0_JDK_BIN=/path/to/jdk-17/bin Z0_BUILD_TOOLS_DIR=/path/to/build-tools/37.0.0 Z0_ANDROID_JAR=/path/to/platforms/android-36/android.jar
bash scripts/build_android.sh     # nine ARM64 binaries -> dist/android-arm64/
bash scripts/build_apk.sh         # -> dist/apk/z0node.apk (+ .sha256)
```

For a non-debuggable, release-signed build for distribution (`Z0_RELEASE=1` with your own keystore) and signing details, see [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md#signing).

- The app needs an **ARM64 (arm64-v8a)** device; 32-bit devices and x86 emulators are not supported.
- For a fresh installation, Storage Saver starts in “Waiting for initial sync” and arms the one-day profile (2,880 blocks + 256 MiB cache) once the node is genuinely caught up. On an existing installation the storage settings are preserved; use the switch or the Storage retention profiles.
- The first-run wizard guides through permissions, wallet mode and services; the dashboard is reachable in-app and at `http://127.0.0.1:8080/` on the device. From a PC: run `adb forward tcp:18080 tcp:8080`, then open `http://127.0.0.1:18080/` and sign in with your dashboard token from **Settings → Access & security**.

## Documentation

| Document | Content |
|---|---|
| [docs/INSTALLATION.md](docs/INSTALLATION.md) | requirements, install, first run, 24/7 operation, backups, updates |
| [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md) | toolchain, build steps, patches, signing (incl. release builds), tests, privacy scan |
| [docs/USER_GUIDE.md](docs/USER_GUIDE.md) | dashboard sections, native startup screen, wallet/staking/voting/rewards/mining, Storage Saver, configuration files |
| [docs/PRUNING.md](docs/PRUNING.md) | Gabara Storage Saver — v3.0.0 retention profiles, eligibility, hole-punch backend, statements cache, automatic activation, measured results and projections, and the one-way caveat |
| [docs/MIGRATION_V3.md](docs/MIGRATION_V3.md) | v3.0.0 upgrade: upstream pins, safe asset/config migration, first replay, legacy storage settings, tablet steps, limitations |
| [docs/RELEASE_NOTES-v3.0.0.md](docs/RELEASE_NOTES-v3.0.0.md) | v3.0.0 release notes (also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.0.1.md](docs/RELEASE_NOTES-v3.0.1.md) | v3.0.1 release notes (restore fix, navigation cleanup; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.0.2.md](docs/RELEASE_NOTES-v3.0.2.md) | v3.0.2 release notes (in-app update fix on Android 12+; also the GitHub release text) |
| [docs/RELEASE_NOTES-v3.1.0.md](docs/RELEASE_NOTES-v3.1.0.md) | v3.1.0 release notes (remediation; release candidate, not yet published) |
| [docs/RELEASE_NOTES-v3.0.3.md](docs/RELEASE_NOTES-v3.0.3.md) | v3.0.3 release notes (Z0 core v3.0.1: faster sync; also the GitHub release text) |
| [docs/SECURITY.md](docs/SECURITY.md) | threat model, key handling, dashboard/API security, permissions, secrets layout, privacy and release hygiene |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | components, supervision, data layout, wallet bridge, Storage Saver backend, telemetry |
| [docs/RECOVERY.md](docs/RECOVERY.md) | backup/restore, wallet recovery, voter key/journal safety |
| [docs/DATABASE_RECOVERY.md](docs/DATABASE_RECOVERY.md) | safe copies, replay/recovery, prune journal |
| [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) | common problems and fixes |
| [docs/COMPATIBILITY_MATRIX.md](docs/COMPATIBILITY_MATRIX.md) | honest device compatibility status |
| [docs/MANUFACTURER_GUIDES.md](docs/MANUFACTURER_GUIDES.md) | per-manufacturer background-reliability settings |
| [docs/FEATURE_INVENTORY.md](docs/FEATURE_INVENTORY.md) | feature map of the dashboard |
| [docs/ROADMAP.md](docs/ROADMAP.md) | current release, next steps, known limitations |
| [docs/PHASE17_PROTOCOL_INVESTIGATION.md](docs/PHASE17_PROTOCOL_INVESTIGATION.md) | official wallet/staking/voting/rewards/mining protocol notes |
| [CHANGELOG.md](CHANGELOG.md) | version history |
| [SECURITY.md](SECURITY.md) | how to report vulnerabilities |
| [CONTRIBUTING.md](CONTRIBUTING.md) | ground rules and where changes go |
| [tests/ui/README.md](tests/ui/README.md) | UI/API test harness |

## Repository layout

```text
app/                 Android app: manifest, res/ (adaptive launcher icon, AppTheme), Java sources
                     (NodeService, MainActivity, DashboardActivity, StoragePolicy, BackupZip, ...),
                     libs/ (ZXing core 3.5.3 + licenses, checksums), assets/network/ (official
                     mainnet network bundle: genesis.json, payment-suites, stake-suites, epoch-roots)
dashboard/           z0-dashboard (Rust std + qrcodegen): main.rs (HTTP API, status, Storage Saver
                     backend), wallet.rs, insights.rs, sha256.rs, ui.html, ui.css, ui.js,
                     ui_icons.svg, gabara-wallet-eye.js, ui_logo.jpg
dashboard/updater/   z0-updater: upstream release checker + --app app-update check
native/              pristine upstream snapshots: z0 v3.0.1 (commit db20455), z0-Miner v1.0.0,
                     z0-Wallet v3.0.1 (desktop reference), z0-Voter (docs-only)
                     (z0 is MIT; z0-Miner is Apache-2.0 — see NOTICE)
patches/             Android patches: lock fallbacks, v3 storage (hole punch, probe gate, legacy
                     config keys) + storage tests, statements cache; upstream wallet patches
                     (owner binder, dry-run safety, refresh flush-save, claim-binding pairing);
                     journal safety (Z0_MACHINE_ID vote-journal host binding, ever_issued voter
                     marker, atomic staking journal with restore barrier); log privacy (ten
                     patches on native/z0 listed in CI / host-test order; scripts/build_android.sh
                     applies the three upstream-wallet-* patches first, then the rest); plus
                     miner-parent-watch (F090: z0-miner stops itself when the app process dies;
                     applied to native/z0-Miner; companion patches/miner-parent-watch.md)
scripts/             android_env.sh, build_android.sh, build_apk.sh, ZipFix.java, update_android.sh,
                     secret_scan.sh (+ scan_image_meta.pl, utf16_extract.pl, find_archives.pl),
                     storage_measure.sh, move_data_to_sdcard.sh (experimental draft, not supported)
config/              example configuration (z0d pruning/archive, voter.addr, storage simulation,
                     installed-releases.json)
tests/host/          pure-Java helper tests (367) + StoragePolicy (63) + AssetSync/ReplayLog (121)
                     + SyncPolicy (102) + NodeRpcJson (97) + C2Helpers (204: KeeperHeartbeat, WatchdogPolicy, MinerGuard) + WP3Helpers (30: MinerActive) + WP4Helpers (41: AppUpdate busy/outcome/verified helpers) + WP4InstallGuard (45: AppUpdateManager.install() against Android stubs and a loopback mock);
                     Android hardening source contract (1454); update-health (20); update_android.sh
                     host tests (217: replay, stopped node, wallet-busy guard, offline check); published v2.2.0
                     updater compatibility (44); run_native_tests.sh (the 10-patch native stack on a
                     clean copy: z0-wallet lib + os_lock/stake_journal/stake_signer/stake_history/
                     vote_duty tests + z0-node z0d bin tests; --node-tests adds the z0-node
                     statements, pruning_staking and epoch_roots produce_final targets)
tests/ui/            UI harness: fixture server + fictitious fixtures, 547-step self-test,
                     API smoke test, local screenshot/layout capture scripts (captures are
                     git-ignored; only the small curated set on this page is published; see
                     tests/ui/README.md)
tests/punchtest/     standalone hole-punch filesystem test tool (Rust + libc)
tests/locktest/      Rust file-lock probe (historical)
docs/                installation, build, user, architecture, pruning, security, recovery,
                     database recovery, troubleshooting, roadmap, compatibility, manufacturer
                     guides, feature inventory, protocol investigation
assets/              project icon
.github/             CI workflows and issue templates: ci.yml (host tests, API smoke, update simulation,
                     v2.2.0 compat, UI self-test job) ran on GitHub only for the v3.0.3 host-tests job
                     (run 52732698100) — the v3.1.0 additions have not run on a GitHub runner yet;
                     android-build.yml (ARM64 binaries + APK + privacy scan) is authored and has not run on a CI runner yet
```

## Testing and privacy scan

```bash
(cd dashboard && cargo test --release --locked)          # 130 tests on Windows (134 on unix expected; unix not run here)
(cd dashboard/updater && cargo test --release --locked)  # 13 tests
Z0_JDK_BIN=/path/to/jdk-17/bin bash tests/host/run_java_tests.sh   # 367 + 63 + 121 + 102 + 97 + 204 + 30 + 41 + 45 checks
bash tests/host/test_android_hardening.sh                          # 1454 Android source-contract checks
bash tests/host/test_update_health.sh                              # 20 checks
bash tests/host/test_update_android.sh                             # 217 checks (update_android.sh host tests)
bash tests/host/test_v220_updater_compat.sh                        # 44 checks (frozen v2.2.0 snapshots)
bash tests/host/run_native_tests.sh [--node-tests]                  # 10-patch native stack: z0-wallet + z0d bin tests on a clean patched copy (--node-tests adds the z0-node statements/pruning/epoch-root suites; the ~66k-block bond-exit test is #[ignore]d)
bash scripts/secret_scan.sh --all-files --terms /path/to/private-terms.txt
```

The UI self-test (547 steps), API smoke test (392 checks) and isolated update simulation (`tests/ui/update_sim_test.sh`, 97 checks with the real updater and simulated newer releases) run against fixtures with fictitious wallets and a fictional demo device; see [tests/ui/README.md](tests/ui/README.md). The screenshot/layout capture scripts are local-only: they write into a git-ignored `screenshots/` folder. Only the small curated set of app screens shown on this page is published in the repository; the full capture set is not.

## License and credits

MIT License (see [LICENSE](LICENSE)). This project packages and patches third-party open-source software — official z0, z0-Wallet, z0-Voter, z0-Miner, ZXing core, the qrcodegen crate and the updater's Rust crates (ureq, serde_json and their transitive dependencies pinned in `dashboard/updater/Cargo.lock`) — whose licenses and notices are preserved in their source directories or crate metadata and summarised in [NOTICE](NOTICE). "Z0" and the names of the upstream projects belong to their respective authors. This project is an independent community packaging effort and is not an official Z0 release.

## Support my work

If you enjoy using the app and would like to support my work, here is my Z0 address. Thank you for your support! :)

Donations are optional. All features are available to everyone.

**Z0 mainnet · Short address**  
You can also check this address in **Settings → About → Support my work**.

```text
z01zrpa7cchh9pwrjaj8nwt0hvjuyfk68fty9jxwgms80fp8qmxxgcf5ld2cfc
```
