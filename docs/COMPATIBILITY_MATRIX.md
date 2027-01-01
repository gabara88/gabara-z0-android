# Device compatibility matrix

> **v3.2.0 note (versionCode 36, published 2027-01-02, production-signed):** requirements are unchanged (Android 9+, ARM64, 4 GB+ RAM, 60 GB+ free recommended); the embedded Z0 core moves to official Z0 v3.0.2 (commit `634501b`, checkpoint 56,400; no consensus change). The v3.2.0 release was verified with host tests, the production-signed APK on an isolated Android 16 emulator with synthetic wallets and the production privacy scan; the physical tablet was not accessed and device acceptance remains pending. See [RELEASE_NOTES-v3.2.0.md](RELEASE_NOTES-v3.2.0.md).
>
> **v3.1.0 note (versionCode 34, published 2027-01-01, production-signed):** requirements are unchanged (Android 9+, ARM64, 4 GB+ RAM, 60 GB+ free recommended) and the embedded Z0 core stays v3.0.1 (commit `db20455`). v3.1.0 was verified with host tests, the Linux runtime verification of the lock/journal paths and fixture UI tests (suite matrix, UI self-test, update simulation, production-signed APK build, badging and in-app updater compatibility); the Android runtime paths changed in v3.1.0 (device-lock screen, Keystore v2 saved-passphrase key, FLAG_SECURE/Recents, backup/restore pickers, in-app update install, mining controls, sync/watchdog behaviour) have **not** been device-acceptance-tested by the developer — the owner installs the update on the tablet through Settings → Updates, and the spare-device plan remains available. See [RELEASE_NOTES-v3.1.0.md](RELEASE_NOTES-v3.1.0.md).
>
> **v3.0.0 note:** device requirements are unchanged (Android 9+, ARM64, 4 GB+ RAM, 60 GB+ free recommended). The v3.0.0 update was validated with host and fixture tests (see the release notes); the in-place update from the production-signed 2.2.0 APK was not observed on a physical device in this release run.
>
> **SDK levels (F117, decision D3):** the manifest keeps `minSdkVersion 28` **and
> `targetSdkVersion 28`** while the APK is compiled/linked against the Android 16 platform
> (`android-36`, build-tools 37.0.0). targetSdk 28 is deliberate for 24/7 supervision (legacy
> foreground-service start from boot/package-replaced, 15-minute alarm re-arm, notification
> behaviour); on Android 16 the app therefore runs in target-SDK compatibility mode. Raising
> targetSdk to 34/35/36 is a separate compatibility-tested change and is not part of v3.1.0 —
> runtime behaviour after such a bump is unverified. See
> [ARCHITECTURE.md](ARCHITECTURE.md#android-sdk-levels--targetsdk-28-decision-d3-f117) and
> [BUILD_GUIDE.md](BUILD_GUIDE.md).

**Honest status: compatibility beyond the reference device is not yet validated.** The app was
developed and tested on one reference device, a Samsung Galaxy Tab A11+ (ARM64, Android 16,
8 CPU cores, 5.6 GB RAM, 11-inch tablet). The same ARM64 binaries and Android APIs are used on
other devices, but other phones/tablets, Android versions and vendor skins have not been
acceptance-tested. Do not assume "runs on any Android device" without trying it.

The app's **System → Device** page (Device Detection, Feature Compatibility, Storage Sizing and
Background Reliability cards) detects the device at runtime (manufacturer, model, Android
version/API, ABIs, CPU cores, RAM total/available, storage free, filesystem/hole-punch support,
battery/thermal, live window size, pixel ratio and orientation, WebView version) and shows
per-feature verdicts; it refuses to start the node on a non-ARM64 CPU (the bundled
`z0d`/wallet/prover binaries are AArch64 ELF executables in `assets/bin/`).

## Device classes

| Device class | ABI | Android | Status | Notes |
|---|---|---|---|---|
| Reference tablet: Samsung Galaxy Tab A11+ | arm64-v8a | 16 (API 36) | **Tested** (development device) | Node, voter, dashboard, wallet/staking, mining, storage saver, updates, backup tested here |
| Other ARM64 phones/tablets (Samsung, Google Tensor, Qualcomm Snapdragon, MediaTek, Exynos) | arm64-v8a | 9–16 | **Untested** | Expected to work (same ARM64 binaries, minSdk 28); manufacturer background-reliability steps differ per vendor — see [MANUFACTURER_GUIDES.md](MANUFACTURER_GUIDES.md) |
| Android 16+ | arm64-v8a | 16+ | **Partially tested** | Only the reference tablet's Android 16 build was exercised |
| 32-bit-only (`armeabi-v7a`/`armeabi`) | — | — | **Unsupported** | No 32-bit binaries; the app shows an unsupported-CPU notice and does not start the node |
| x86/x86_64 emulators | — | — | **Unsupported** | Bundled binaries are AArch64 only |
| Android 8 and older | — | < 9 | **Unsupported** | minSdk 28 |

## Screen sizes

Layouts are checked at phone widths (360×640, 390×844, 412×915, 812×375 landscape) and tablet
and desktop sizes (800×1280, 1280×800, 1440×1000) with no horizontal overflow. Phone-width
Settings use a vertical navigation list; tablet landscape and desktop keep the pill row. Very
small screens (< 360 px wide) and foldables are untested.

## Feature requirements

| Feature | Requirement | Notes |
|---|---|---|
| Full node (`z0d`) + finality voter | arm64-v8a, Android 9+ (API 28+), 4 GB RAM minimum (6 GB recommended), 60 GB or more free internal storage recommended for an unpruned node (requirements grow as the blockchain grows), stable network, battery-optimisation exemption | Unpruned growth ≈ 6–6.5 GB/day; the app warns at 30 / 20 / 10 / 5 GiB free and stops the node gracefully below 5 GiB; on Android 12+ allow notifications and exempt the app from battery optimisation |
| Dashboard (loopback WebView) | Android System WebView (Chromium) | No external fonts/scripts/images; loopback only |
| Wallet / staking | arm64-v8a | Proving is CPU-heavy and on the main thread of the wallet processes; a mid-range device is slow but works |
| Pool miner (optional, off by default) | arm64-v8a, CPU | Pauses at Android thermal status ≥ 3, at the battery temperature limit (30–70 °C configurable, hard ceiling 45 °C), or when charging-only is on and the device is not on USB/AC power. Started with `Z0_MINER_PARENT_WATCH=1` (bundled `z0-miner` + `patches/miner-parent-watch.patch`) it stops itself within ~1–2 s after the app process dies (crash/OOM); device runtime acceptance pending (WP5) |
| Storage Saver (pruning + bounded cache) | filesystem with hole punching for space reclamation (F2FS/ext4 on Android) | Where punching is unsupported the card reports it and the store is not rewritten; bounded statements cache works regardless |
| External storage (microSD/USB) | — | **Not implemented** (chain data stays in app-private internal storage) |
| App backup / restore | Android Storage Access Framework | Restore is offered on a fresh installation only |
| In-app app updates | Android 9+ app (built-in PackageInstaller session; `REQUEST_INSTALL_PACKAGES`, user confirms) | Verifies the SHA-256 checksum, package name, versionCode and signer before installation |

## How to test on another device

1. Build or install the APK (see [INSTALLATION.md](INSTALLATION.md) and [BUILD_GUIDE.md](BUILD_GUIDE.md)).
2. Open the app, complete the first-run wizard, and check **System → Device**.
3. Let the node sync and watch the native startup screen for height/peers/temperature.
4. Send a bug report with the manufacturer, model, Android version and what failed (never include
   tokens, keys, addresses or personal data).
