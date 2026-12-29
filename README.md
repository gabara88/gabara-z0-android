<p align="center"><img src="assets/icon.png" width="120" alt="Gabara Z0 Node"></p>

# Gabara Z0 Node

**An autonomous Z0 full node, finality voter, wallet, staking and mining console that runs on an
Android tablet or phone — 24/7, without root, without Termux and without a PC.**

Gabara Z0 Node is an Android application (`com.gabara.z0node`, launcher name **Gabara Z0**) that
starts on boot, keeps running as a foreground service, and supervises the official
[z0](https://github.com/z0-Network/z0) node (`z0d`, which in turn runs the `z0-voter` finality
daemon) together with a loopback-only control panel. A storage guard watches free space,
forecasts exhaustion and stops the node gracefully before the disk fills. The app also includes
an **Android-native proof-pruning backend** (hole punching on F2FS/ext4) and a bounded statements
cache — presented as **Gabara Storage Saver**.

> **Status: `v2.2.0-rc11` (versionCode 28) — release candidate.** Built and tested on the host
> with fictitious fixtures; tested on one ARM64 Android 16 tablet during development. See
> [docs/COMPATIBILITY_MATRIX.md](docs/COMPATIBILITY_MATRIX.md) for honest compatibility status
> and [docs/ROADMAP.md](docs/ROADMAP.md) for what is next. This is an independent community
> project, not an official Z0 release.

## Highlights

- **Node & voter:** official `z0d` v2.0.0 (with Android storage patches) and `z0-voter`, started
  by an Android foreground service with watchdog, boot restart, thermal/power and storage guards.
- **Dashboard v7:** dark-first premium theme with optional light theme, eight sections (Overview,
  Wallet, Staking & Voting, Rewards, Mining, Node & Storage, System, Settings), charts from real
  one-minute telemetry, searchable log viewer, address book; responsive from phone to desktop
  (mobile settings navigation list, tablet/desktop pill row).
- **Native startup screen:** dark cards for node status, synchronisation, storage (including the
  Storage Saver status and “Calculating after synchronisation” during the initial sync), battery
  temperature and background operation; a collapsed Advanced section holds device, PIDs, RPC,
  loopback URL, `adb forward` and log paths.
- **Gabara Storage Saver (v2.2.0-rc11):** on a fresh installation it is ON by default, waits for
  the initial sync, verifies a sustained caught-up sync, saves
  `{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}` and performs
  one controlled graceful restart when no wallet operation or voting duty is active. A permanent
  ON/OFF switch with five statuses (🟢 Active, 🔵 Waiting for initial sync, 🟡 Activation pending,
  ⚪ Disabled, 🔴 Error) lives in Settings → Storage and Node & Storage → Storage / Pruning.
  Existing installations and custom configurations are never changed automatically; a user
  disable is permanent. **Older proofs may be permanently removed; disabling cannot restore
  them** — read [docs/PRUNING.md](docs/PRUNING.md).
- **Honest storage figures:** measured physical (allocated) growth and estimated lifespan after
  the sync, “Calculating after synchronisation” during it, projections labelled as projections;
  the old hardcoded growth fallback is gone.
- **Wallet & security:** voting-only by default; optional full local wallet (official
  `z0-wallet` encryption) or external watch-only signing; restricted-signing automatic
  attestation daemon (staking key only, spending locked while it runs); fresh passphrase
  re-authentication for sensitive actions; loopback-only dashboard with token login, hashed
  sessions, CSRF/Origin checks and device-lock protection; encrypted full-app backup/restore;
  verified in-app updates.
- **First-run wizard** (5 steps, skippable, remembered, no flicker while the dashboard refreshes)
  and **About the Developer — Made by Gabara** in Settings → About.
- **Privacy:** build paths remapped and stripped from binaries, privacy guards in the build, and
  an extended `scripts/secret_scan.sh` (archives, nested archives, image metadata, UTF-16,
  personal-term lists, whole-project scan). Screenshots and tests use fictitious fixture wallets
  and a fictional demo device only.

## Screenshots

Sanitized screenshots captured from the fixture server (fictitious demonstration wallets and
sample balances) are in [`screenshots/v2.2.0-rc11/`](screenshots/v2.2.0-rc11/):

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

The full set of 69 application screens (wallet, staking, voting, rewards, mining, node, system,
settings, modals, phone/tablet/desktop viewports, wizard steps) is in
[`screenshots/v2.2.0-rc11/app/`](screenshots/v2.2.0-rc11/app/). All screenshots are captured
from the fixture server with fictitious demo data.

## Install

Build the APK from this repository (see [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md)) and install
it on an ARM64 Android 9+ device, then follow [docs/INSTALLATION.md](docs/INSTALLATION.md).

```bash
export ANDROID_NDK_HOME=/path/to/android-ndk-r28c
export Z0_JDK_BIN=/path/to/jdk-17/bin Z0_BUILD_TOOLS_DIR=/path/to/build-tools/37.0.0 Z0_ANDROID_JAR=/path/to/android-36/android.jar
bash scripts/build_android.sh     # nine ARM64 binaries -> dist/android-arm64/
bash scripts/build_apk.sh         # -> dist/apk/z0node.apk (+ .sha256)
```

- The app needs an **ARM64 (arm64-v8a)** device; 32-bit devices and x86 emulators are not
  supported.
- For a fresh installation, Storage Saver starts in “Waiting for initial sync” and activates once
  the node is genuinely caught up. On an existing installation use the switch.
- The first-run wizard guides through permissions, wallet mode and services; the dashboard is
  reachable in-app and at `http://127.0.0.1:8080/` on the device (from a PC:
  `adb forward tcp:18080 tcp:8080`).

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
                     z0-Voter (MIT / Apache-2.0 — see NOTICE)
patches/             Android storage patches (lock fallbacks, prune punch, prune hardening,
                     statements cache) and upstream wallet patches (owner binder, dry-run safety)
scripts/             android_env.sh, build_android.sh, build_apk.sh, ZipFix.java, update_android.sh,
                     secret_scan.sh (+ scan_image_meta.pl, utf16_extract.pl, find_archives.pl),
                     storage_measure.sh, move_data_to_sdcard.sh (draft)
config/              example configuration (z0d pruning/archive, voter.addr, storage simulation,
                     installed-releases.json)
tests/host/          pure-Java helper tests (56 checks) and update-health tests (18 checks)
tests/ui/            UI harness: fixture server + fictitious fixtures, 300-step self-test,
                     API smoke test, screenshot/layout capture scripts (see tests/ui/README.md)
tests/punchtest/     standalone hole-punch filesystem test tool (Rust + libc)
tests/locktest/      Rust file-lock probe (historical)
docs/                installation, build, user, architecture, pruning, security, recovery,
                     database recovery, troubleshooting, roadmap, compatibility, manufacturer
                     guides, feature inventory, protocol investigation
screenshots/         sanitized screenshots captured from the fictitious fixture server
assets/              project icon
.github/             CI workflow (Android build) and issue templates — not yet executed
```

## Documentation

| Document | Content |
|---|---|
| [docs/INSTALLATION.md](docs/INSTALLATION.md) | requirements, install, first run, 24/7 operation, backups, updates |
| [docs/BUILD_GUIDE.md](docs/BUILD_GUIDE.md) | toolchain, build steps, patches, signing (incl. release builds), tests, privacy scan |
| [docs/USER_GUIDE.md](docs/USER_GUIDE.md) | dashboard sections, native startup screen, wallet/staking/voting/rewards/mining, Storage Saver, configuration files |
| [docs/PRUNING.md](docs/PRUNING.md) | Gabara Storage Saver — eligibility, hole-punch backend, statistics cache, automatic activation, expectations and the one-way caveat |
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

## Testing and privacy scan

```bash
(cd dashboard && cargo test --release --locked)          # 45 tests
(cd dashboard/updater && cargo test --release --locked)  # 3 tests
Z0_JDK_BIN=/path/to/jdk-17/bin bash tests/host/run_java_tests.sh   # 56 + 57 checks
bash tests/host/test_update_health.sh                              # 18 checks
bash scripts/secret_scan.sh --all-files --terms /path/to/private-terms.txt \
     --apk dist/apk/z0node.apk --apk dist/apk/z0node-release.apk
```

The UI self-test (300 steps), API smoke test (173 checks) and screenshot/layout capture run
against a fixture server with fictitious wallets and a fictional demo device; see
[tests/ui/README.md](tests/ui/README.md).

## About the Developer — Made by Gabara

This project is designed, built and maintained by **Gabara**, an independent developer and Z0
enthusiast. The app keeps the **Made by Gabara** branding and an About the Developer section in
Settings → About.

- Public donation address (Z0): `z01zrpa7cchh9pwrjaj8nwt0hvjuyfk68fty9jxwgms80fp8qmxxgcf5ld2cfc`
  (the same 62-character address shown in Settings → About → Support my work). It is the only
  wallet address this project publishes; donations are optional.

## License and credits

MIT License (see [LICENSE](LICENSE)). This project packages and patches third-party open-source
software — official z0, z0-Wallet, z0-Voter, z0-Miner, ZXing core and the qrcodegen crate — whose
licenses and notices are preserved in their source directories and summarised in [NOTICE](NOTICE).
"Z0" and the names of the upstream projects belong to their respective authors. This project is
an independent community packaging effort and is not an official Z0 release.
