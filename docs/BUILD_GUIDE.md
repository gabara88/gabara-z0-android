# Build Guide

Everything needed to build the ARM64 binaries and the APK is in this repository. No prebuilt
binaries are committed (`dist/android-arm64/` and `dist/apk/` are build outputs; the official
mainnet network bundle `app/assets/network/` and the ZXing jar `app/libs/` are included).

## What gets built

| Output | Source | Notes |
|---|---|---|
| `z0d` | `native/z0` (official z0 v2.0.0) + `patches/android-prune-punch.patch` + `patches/android-prune-hardening.patch` + `patches/android-statements-cache.patch` | node with the Android hole-punch pruning backend and bounded statements cache |
| `z0-voter`, `z0-wallet`, `z0-wallet-rpc` | `native/z0` (z0-wallet crate) + lock patch; `z0-wallet` / `z0-wallet-rpc` also get `patches/upstream-wallet-rpc-owner-binder.patch` and `patches/upstream-wallet-dry-run-safety.patch` | finality voter, wallet CLI, hot-wallet JSON-RPC |
| `z0-miner` | `native/z0-Miner` (Apache-2.0, CPU only) | optional pool miner, off by default |
| `z0-dashboard` | `dashboard/` (Rust std + `qrcodegen = "=1.8.0"`) | loopback HTTP server, JSON status, composed UI (`ui.html` + `ui.css` + `ui_icons.svg` + `gabara-wallet-eye.js` + `ui.js`, all bundled locally). `Z0_BUILD_VERSION` is embedded as a fallback for `run/app-version`; default `2.2.0` |
| `z0-updater` | `dashboard/updater/` | upstream/app release checker |
| `sa2-prover`, `pa2-prover` | `native/z0/circuits/*/pqzk` | stake/payment proving backends (bundled; mainnet binding) |
| APK | `app/` + the nine binaries in `app/assets/bin/` + `config/installed-releases.json` + `app/assets/network/` + `app/libs/zxing-core-3.5.3.jar` + `app/res/` | `dist/apk/z0node.apk` |

`native/` holds pristine upstream snapshots (z0 v2.0.0, z0-Miner v1.0.0, z0-Wallet v2.1.0,
z0-Voter snapshot). Do not edit them; put local changes in `patches/`. `scripts/build_android.sh`
applies the patches to `native/z0` automatically (idempotent) before building.

## Toolchain

| Tool | Version | Notes |
|---|---|---|
| Rust | 1.96.0 + target `aarch64-linux-android` | `rustup toolchain install 1.96.0`, `rustup target add aarch64-linux-android --toolchain 1.96.0` |
| Android NDK | r28c | `ANDROID_NDK_HOME` (clang/linker for aarch64, `llvm-strip`) |
| Android build-tools | 37.0.0 | `aapt2`, `zipalign`, `lib/d8.jar`, `lib/apksigner.jar` (`Z0_BUILD_TOOLS_DIR`) |
| JDK | 17 | `java`, `javac`, `jar`, `keytool` (`Z0_JDK_BIN`) |
| Android platform | API 36 (`android.jar`) | `Z0_ANDROID_JAR` |
| Host tools | bash, `git`, coreutils (`sha256sum`), `tar`, `unzip`, `zip`, `gzip`/`xz`/`bzip2`, `iconv`, Perl 5 (core `Compress::Zlib`) | for the build scripts and the privacy scanner helpers |

Tested on Linux/WSL and Windows Git Bash (with MSYS paths). If the environment variables are not
set, the scripts fall back to `<repo>/tools/`: the NDK at `tools/ndk/android-ndk-r28c`
(`scripts/android_env.sh`), the JDK, build-tools and `android.jar` under `tools/android/ext/`
(`scripts/build_apk.sh`, `scripts/update_android.sh`) and `adb` at `tools/platform-tools/adb`
(`scripts/update_android.sh`, `scripts/secret_scan.sh`).

## Build the ARM64 binaries

```bash
export ANDROID_NDK_HOME=/path/to/android-ndk-r28c
export RUSTUP_TOOLCHAIN=1.96.0
bash scripts/build_android.sh
```

Environment overrides: `ANDROID_NDK_HOME`, `ANDROID_API` (default 26 — the NDK API level the
native binaries link against; the APK itself is minSdk 28 / Android 9), `RUSTUP_TOOLCHAIN`
(default 1.96.0), `Z0_BUILD_VERSION` (default `2.2.0`), `CARGO_HOME`/`RUSTUP_HOME` as usual.
Cargo fetches crates from crates.io into the normal cargo cache; the `Cargo.lock` files pin
versions.

What the script does:

1. `scripts/android_env.sh` derives privacy path remaps from the build machine at build time
   (`--remap-path-prefix` for the home directory, cargo registry/git and the checkout; clang
   `-ffile-prefix-map`/`-fdebug-prefix-map`/`-fmacro-prefix-map`), so binaries do not embed the
   builder's personal paths. `CARGO_PROFILE_RELEASE_DEBUG=0` and
   `CARGO_PROFILE_RELEASE_STRIP=symbols` keep debug info out (including the upstream provers).
2. Applies `patches/*.patch` to `native/z0` if not already applied (checks reverse-apply first).
3. Cross-compiles the nine binaries for `aarch64-linux-android` (logs in `logs/build-*.log`).
4. Copies them to `dist/android-arm64/`, runs `llvm-strip --strip-all --remove-section=.comment`
   on each, and runs a privacy guard that **refuses to finish** if a binary still contains a
   Windows user-profile path, a POSIX home path or `%USERPROFILE%`.
5. Writes `dist/android-arm64/SHA256SUMS`.

## Build the APK

```bash
export Z0_JDK_BIN=/path/to/jdk-17/bin
export Z0_BUILD_TOOLS_DIR=/path/to/build-tools/37.0.0
export Z0_ANDROID_JAR=/path/to/platforms/android-36/android.jar
bash scripts/build_apk.sh
```

What the script does:

1. Checks that the nine binaries exist in `dist/android-arm64/` and that they pass the same
   privacy guard (personal path strings refuse packaging).
2. Checks `app/assets/network/` is complete (`genesis.json`, `payment-suites`, `stake-suites`,
   `epoch-roots`); if the folder is missing, `Z0_NETWORK_BUNDLE` is copied in.
3. Copies the binaries and `installed-releases.json` into `app/assets/bin/`.
4. Compiles the Android resources `app/res/` (adaptive launcher icon foreground/monochrome
   vector drawables, black icon background colour, `AppTheme`) with
   `aapt2 compile --dir app/res -o build/res.zip` and links the manifest, assets and the
   compiled resource archive with `aapt2 link` (the resource archive is passed as a positional
   input; `aapt2 link -R` rejects overlay entries). `scripts/ZipFix.java` normalises asset entry
   names (aapt2 on Windows writes backslashes).
5. Compiles the Java sources (source/target 8; classpath `android.jar` + ZXing core 3.5.3),
   converts classes to `classes.dex` with `d8` (min-api 28), adds the dex to the APK, aligns with
   `zipalign` and signs/verifies with `apksigner`.
6. Writes `dist/apk/z0node.apk` and `dist/apk/z0node.apk.sha256`.

### Signing

- **Default (test-signed / sideload build).** `app/debug.keystore`, generated on first use with alias
  `z0`, password `android`, DN `CN=Gabara Z0 Node, O=Gabara, C=AU`. It is **not** committed
  (`.gitignore`); every fresh checkout that builds gets its own key, so an APK built from a new
  checkout cannot install over an APK from another keystore unless you keep and pass the same
  keystore with `Z0_KEYSTORE=/path/to/your.keystore Z0_KS_PASS=... Z0_KEY_PASS=... [Z0_KS_ALIAS=...]`.
  Keep your keystore outside the repository and backed up offline; losing it means a new signing
  identity.
- **Release build (`Z0_RELEASE=1`).** Generates a non-debuggable manifest and requires a real
  keystore (never the debug one, and passwords must not be the debug password):

  ```bash
  keytool -genkeypair -keystore /secure/path/z0node-release.jks -alias z0release -keyalg RSA \
          -keysize 4096 -validity 10000 -dname "CN=Gabara Z0 Node, O=Gabara, C=AU"
  export Z0_RELEASE=1 Z0_KEYSTORE=/secure/path/z0node-release.jks Z0_KS_ALIAS=z0release
  export Z0_KS_PASS=... Z0_KEY_PASS=...
  bash scripts/build_apk.sh     # -> dist/apk/z0node-release.apk (.sha256)
  ```

  Keep the keystore path outside the repository everywhere (as above). `keytool` asks for the
  keystore and key passwords: use the same values you export as `Z0_KS_PASS` and `Z0_KEY_PASS`
  (not empty and not `android`). Passwords are passed to `apksigner` through environment
  variables and are never printed.
  A release-signed APK has a different signing identity from the debug/test-signed line: it
  installs on fresh devices and upgrades only future builds signed with the same release key
  (the production release key is preserved across official releases; v2.2.0 is the first
  official release signed with it). Moving an existing test-signed installation requires the
  app's encrypted backup (Export app backup → uninstall → install → Restore app backup).
  For a GitHub release, upload the APK as `GabaraZ0Node-v<version>-release.apk` together with a
  sidecar named `GabaraZ0Node-v<version>-release.apk.sha256` that lists that exact file name
  (`sha256sum -b GabaraZ0Node-v<version>-release.apk > GabaraZ0Node-v<version>-release.apk.sha256`):
  the in-app updater picks the `.apk` asset containing "gabara" and matches the `<apk>.sha256`
  sidecar by name.
- **Never commit** a keystore, `.jks`, password file or exported key. `scripts/secret_scan.sh`
  fails if credential files are tracked, sit untracked in the repository, or are packaged in an
  APK or binaries directory. A keystore or password file left in a git-ignored location must
  still be removed by hand before sharing the folder.

## Tests

```bash
# dashboard + updater unit tests (Rust, no device)
(cd dashboard && cargo test --release --locked)           # 45 tests
(cd dashboard/updater && cargo test --release --locked)   # 4 tests

# pure-Java helpers (AppUpdate, BackupCrypto, BackupZip, StoragePolicy)
Z0_JDK_BIN=/path/to/jdk-17/bin bash tests/host/run_java_tests.sh   # 71 + 57 checks
bash tests/host/test_update_health.sh                              # 18 checks

# UI, API and screenshot tests (fixture server + host-built dashboard) — see tests/ui/README.md
rustc --edition 2021 -O tests/ui/fixture_server.rs -o tests/ui/fixture_server.exe
tests/ui/fixture_server.exe &            # 127.0.0.1:18120, fictitious fixtures only
bash tests/ui/api_smoke.sh               # 174 checks against the real host dashboard binary
bash tests/ui/update_sim_test.sh         # 45 checks: isolated update flow + simulated newer releases
# self-test (301 steps) and local screenshot/layout captures: tests/ui/run_selftest.ps1,
# capture_rc11.ps1 and capture_screens.ps1 (headless Chrome; default output screenshots\v2.2.0,
# a git-ignored local folder — the full capture set is not published; only the small curated set
# of screens on the README main page is)
```

The z0 patch tests (`prune`, `prune_finality`, `prune_reorg`, `statements_cache`, `stripped_sync`,
wallet `exchange_rpc`, `stake_preview`, `stake_dry_run`) run on a Linux host with the patches
applied to a copy of `native/z0` (they are upstream/patched Rust tests; not needed for a normal
build).

## Privacy scan (before sharing any build)

```bash
bash scripts/secret_scan.sh --all-files --terms /path/to/private-terms.txt
```

- Default mode checks the Git tree and history, `dist/android-arm64/` and the current APKs.
- `--all-files` additionally walks the whole project folder including untracked and ignored
  files. `--binaries <dir>` and `--apk <file>` (repeatable) point at build outputs elsewhere.
- `--terms <file>` supplies a private list of personal fixed strings (one per line, `#` comments):
  usernames, hostnames, device serials, personal addresses or balances. Matching is
  case-insensitive; the scanner prints only T-indices and file names, never the terms. Keep the
  terms file **outside** the project.
- Coverage: credential-shaped literals and credential file names; personal path patterns;
  ZIP/JAR/AAR/APK, TAR, TAR.GZ/TGZ, GZ, XZ and BZ2 archives with nesting to any depth;
  image metadata (PNG tEXt/zTXt/iTXt/eXIf/tIME/caBX/JUMBF, JPEG EXIF/XMP/IPTC/COM/JUMBF, WebP
  EXIF/XMP, GIF comments, TIFF); UTF-16LE/BE text in files, binaries, archives and metadata; the
  Git history for terms (paths under `native/`, `dist/`, `screenshots/` and `logs/` are excluded
  from the history search; the current tree is still checked); the `--adb` option compares
  against a connected device's live secrets read-only.
- Helpers: `scripts/scan_image_meta.pl`, `scripts/utf16_extract.pl`, `scripts/find_archives.pl`
  (Perl core only; `Compress::Zlib` for PNG compressed text chunks).
- If the scanner reports a hit, remove the file or rephrase the content — never pass a personal
  term by editing the scanner's output. The script exits non-zero on any hit.

## Build outputs and repository hygiene

- Build outputs (`app/build/`, `app/gen/`, `app/assets/bin/`, `dist/android-arm64/`, `target/`,
  `logs/`, keystores, APKs under `dist/apk/backups/`) are git-ignored. Only the APKs you decide
  to publish belong in a release, with their `.sha256` sidecars.
- The official mainnet network bundle (`app/assets/network/`) is public bootstrap data from the
  official Z0 release; it is not generated by this build.
- A clean build from a fresh checkout produces the same binaries up to the embedded toolchain
  metadata; the dashboard embeds `Z0_BUILD_VERSION`, and `z0d` embeds the checkout's git describe
  string at compile time.
