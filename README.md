# Gabara Z0 Node for Android

> [!WARNING]
> **Experimental · Testers and forks welcome**
>
> Tested on a Samsung Galaxy Tab A11+. Try it on a spare device and skip wallet setup for your first test.

Run a Z0 node on your phone or tablet, even when your PC is off. Manage your wallet, staking, voting and optional pool mining in one dashboard.

![The white G sits above a closed eye when spending is locked. The eye opens when spending is unlocked.](docs/images/gabara/wallet-eye.gif)

*An open eye means spending is unlocked. Staking can continue with the eye closed.*

## Will the APK work on my device?

| Requirement | What to check |
| --- | --- |
| Device | Android 9 or newer on a 64-bit ARM phone or tablet (`arm64-v8a`). No root required. |
| Memory | At least 4 GB RAM. 6 GB or more recommended. |
| Storage | 60 GB or more of free internal storage recommended for an unpruned node — requirements grow as the blockchain grows. The block file alone used about 46 GB in one test, and an unpruned node grows about 6–6.5 GB/day. Storage Saver, on by default on fresh installs, frees space from eligible older blocks. |

This build doesn’t support 32-bit ARM or x86 devices. It can’t store the chain on a microSD card or USB drive.

## Get started

1. **Verify the APK.** Download the release APK from the [GitHub releases page](https://github.com/gabara88/gabara-z0-android/releases) (or another trusted source) and check the SHA-256 against the release checksum.
2. **Open the app on Wi-Fi.** Follow setup (it asks for notifications and the battery-optimisation exemption) and check the background-reliability steps for your device under **System → Device**.
3. **Check sync.** Under **Node & Storage → Node**, look for peers and a block height approaching the [latest block](https://explorer.z0.network/).

## How Storage Saver works

The first sync downloads the chain, so storage grows quickly at first. Wait for the sync to finish before judging daily growth. In **Node & Storage → Storage**, watch **Available storage** and **Physical blockchain size** (the space actually used on disk; the file's full length is shown underneath).

**Fresh installations turn it on automatically.** Since v2.2.0-rc11, a new installation starts with **Storage Saver** on and the status **Waiting for initial sync**. Once the node is genuinely caught up — running, answering, with peers and new blocks arriving — and stays that way, the app saves its settings and performs **one controlled graceful restart** when no wallet operation or voting duty is active. The status becomes **Active** once the node is running with those settings. Network finality (a separate network-wide state shown next to the status) is not required.

**Your ON/OFF choice is permanent.** Turn Storage Saver on or off in **Settings → Storage**, **Node & Storage → Storage** or **Node & Storage → Pruning**. The five statuses are **Active**, **Waiting for initial sync**, **Activation pending** (saved and waiting for the node restart), **Disabled** and **Error**. Turning it off is permanent — automatic mode never turns it back on. Installations made before v2.2.0-rc11 are not switched on automatically, and custom `z0d.json` storage settings are never overwritten; use the switch.

When active, **Storage Saver** keeps the latest **20,160 blocks** in full. It can replace eligible older blocks with summaries and free space on supported devices. It limits the statements cache (a rebuildable lookup index of block statements) to **256 MiB** and rebuilds older entries as needed.

> [!IMPORTANT]
> **Pruning can permanently remove older proofs before network finality.** Turning Storage Saver off won’t bring them back. You’ll need a backup or another node that still has those proofs.

<details>
<summary><strong>Tablet results and Windows comparison</strong></summary>

On the test tablet (measured when Storage Saver first activated), pruning and the one-time cache reduction freed **2.70 GiB** of disk space. Over the next hour the block file grew by **311 MiB** in file length but used only **158 MiB** of additional disk space. One hour can’t establish a daily savings rate. Longer-term figures are labelled: the **Optimised growth** projection and, until enough measured samples exist, the lifespan estimate are projections or estimates — not multi-day measurements; **Measured daily growth** comes from measured physical (allocated) samples (3 stable samples over at least 20 min). [docs/PRUNING.md](docs/PRUNING.md) lists the measured results separately from the model projections.

The [official Windows wallet v2.1.0](https://github.com/z0-Network/z0-Wallet/releases/tag/v2.1.0) can download compact history. Its [bundled node](https://github.com/z0-Network/z0/blob/20fab195effe76dfc430fc8752f24ac05197c03a/crates/z0-node/src/store.rs#L224-L243) leaves the space allocated when it rewrites older blocks on Windows. Gabara can release those gaps on supported Android storage. No Windows benchmark was run.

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

## Install and build from source

**Current source: `v2.2.0-rc11` (versionCode 28, release candidate).** Built and tested on the host with fictitious fixtures and on one Samsung Galaxy Tab A11+ (ARM64, Android 16) during development. This is an independent community project, not an official Z0 release.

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
- For a fresh installation, Storage Saver starts in “Waiting for initial sync” and activates once the node is genuinely caught up. On an existing installation use the switch.
- The first-run wizard guides through permissions, wallet mode and services; the dashboard is reachable in-app and at `http://127.0.0.1:8080/` on the device. From a PC: run `adb forward tcp:18080 tcp:8080`, then open `http://127.0.0.1:18080/` and sign in with your dashboard token from **Settings → Access & security**.

## Documentation

| Document | Content |
|---|---|
| [docs/INSTALLATION.md](docs/INSTALLATION.md) | requirements, install, first run, 24/7 operation, backups, updates |
| [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md) | toolchain, build steps, patches, signing (incl. release builds), tests, privacy scan |
| [docs/USER_GUIDE.md](docs/USER_GUIDE.md) | dashboard sections, native startup screen, wallet/staking/voting/rewards/mining, Storage Saver, configuration files |
| [docs/PRUNING.md](docs/PRUNING.md) | Gabara Storage Saver — eligibility, hole-punch backend, statements cache, automatic activation, measured results and projections, and the one-way caveat |
| [docs/SECURITY.md](docs/SECURITY.md) | threat model, key handling, dashboard/API security, permissions, secrets layout, privacy and release hygiene |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | components, supervision, data layout, wallet bridge, Storage Saver backend, telemetry |
| [docs/RECOVERY.md](docs/RECOVERY.md) | backup/restore, wallet recovery, voter key/journal safety |
| [docs/DATABASE_RECOVERY.md](docs/DATABASE_RECOVERY.md) | safe copies, replay/recovery, prune journal |
| [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md) | common problems and fixes |
| [docs/COMPATIBILITY_MATRIX.md](docs/COMPATIBILITY_MATRIX.md) | honest device compatibility status |
| [docs/MANUFACTURER_GUIDES.md](docs/MANUFACTURER_GUIDES.md) | per-manufacturer background-reliability settings |
| [docs/FEATURE_INVENTORY.md](docs/FEATURE_INVENTORY.md) | feature map of the dashboard |
| [docs/ROADMAP.md](docs/ROADMAP.md) | current candidate, next steps, known limitations |
| [docs/PHASE17_PROTOCOL_INVESTIGATION.md](docs/PHASE17_PROTOCOL_INVESTIGATION.md) | official wallet/staking/voting/rewards/mining protocol notes |
| [CHANGELOG.md](CHANGELOG.md) | version history |
| [SECURITY.md](SECURITY.md) | how to report vulnerabilities |
| [CONTRIBUTING.md](CONTRIBUTING.md) | ground rules and where changes go |
| [tests/ui/README.md](tests/ui/README.md) | UI/API test harness |

## Screenshots

Sanitized screenshots captured from the fixture server (fictitious demonstration wallets and sample balances) are in [`screenshots/v2.2.0-rc11/`](screenshots/v2.2.0-rc11/):

| Preview | File |
|---|---|
| Overview (active Storage Saver) | `01-overview-active-desktop-dark.png` |
| Storage Saver card — Active, measured physical figures | `05-storage-active-desktop-dark.png` |
| Storage Saver — Waiting for initial sync | `07-storage-waiting-desktop-dark.png` |
| Storage Saver — Activation pending | `08-storage-pending-desktop-dark.png` |
| Storage Saver — Error | `09-storage-error-desktop-dark.png` |
| Storage Saver — Disabled by the user | `10-storage-disabled-user-desktop-dark.png` |
| Enable confirmation (irreversible-removal warning) | `16-storage-switch-confirm-phone-dark.png` |
| Settings → Storage (phone) | `22-settings-storage-phone-portrait-dark.png` |
| Mobile Settings navigation list | `23-settings-nav-mobile-390-dark.png` |
| First-install wizard (phone, step 2) | `31-wizard-fresh-step2-phone-dark.png` |
| Launcher icon geometry preview | `34-icon-adaptive-preview.png` |

The full set of 69 application screens (wallet, staking, voting, rewards, mining, node, system, settings, modals, phone/tablet/desktop viewports, wizard steps) is in [`screenshots/v2.2.0-rc11/app/`](screenshots/v2.2.0-rc11/app/). All screenshots are captured from the fixture server with fictitious demo data; the launcher icon preview is a geometry render of the vector icon paths, not a device screenshot; the example screens in this README use demo figures too.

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
native/              pristine upstream snapshots: z0 v2.0.0, z0-Miner v1.0.0, z0-Wallet v2.1.0,
                     z0-Voter (z0 is MIT; z0-Miner is Apache-2.0 — see NOTICE)
patches/             Android storage patches (lock fallbacks, prune punch, prune hardening,
                     statements cache) and upstream wallet patches (owner binder, dry-run safety)
scripts/             android_env.sh, build_android.sh, build_apk.sh, ZipFix.java, update_android.sh,
                     secret_scan.sh (+ scan_image_meta.pl, utf16_extract.pl, find_archives.pl),
                     storage_measure.sh, move_data_to_sdcard.sh (experimental draft, not supported)
config/              example configuration (z0d pruning/archive, voter.addr, storage simulation,
                     installed-releases.json)
tests/host/          pure-Java helper tests (56 checks) + StoragePolicy tests (57 checks); update-health tests (18 checks)
tests/ui/            UI harness: fixture server + fictitious fixtures, 300-step self-test,
                     API smoke test, screenshot/layout capture scripts (see tests/ui/README.md)
tests/punchtest/     standalone hole-punch filesystem test tool (Rust + libc)
tests/locktest/      Rust file-lock probe (historical)
docs/                installation, build, user, architecture, pruning, security, recovery,
                     database recovery, troubleshooting, roadmap, compatibility, manufacturer
                     guides, feature inventory, protocol investigation
screenshots/         sanitized screenshots captured from the fictitious fixture server
assets/              project icon
.github/             CI workflows (Android build, checks) and issue templates — not yet executed
```

## Testing and privacy scan

```bash
(cd dashboard && cargo test --release --locked)          # 45 tests
(cd dashboard/updater && cargo test --release --locked)  # 4 tests
Z0_JDK_BIN=/path/to/jdk-17/bin bash tests/host/run_java_tests.sh   # 56 + 57 checks
bash tests/host/test_update_health.sh                              # 18 checks
bash scripts/secret_scan.sh --all-files --terms /path/to/private-terms.txt
```

The UI self-test (300 steps), API smoke test (174 checks) and screenshot/layout capture run against a fixture server with fictitious wallets and a fictional demo device; see [tests/ui/README.md](tests/ui/README.md).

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
