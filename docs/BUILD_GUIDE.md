# Build Guide

Everything needed to build the ARM64 binaries and the APK is in this repository. No prebuilt
binaries are committed (`dist/android-arm64/` and `dist/apk/` are build outputs; the official
mainnet network bundle `app/assets/network/` and the ZXing jar `app/libs/` are included).

## What gets built

| Output | Source | Notes |
|---|---|---|
| `z0d` | `native/z0` (official z0 v3.0.2, commit `634501b`) + `patches/android-v3-storage.patch` + `patches/android-statements-cache.patch` (+ `patches/android-v3-storage-tests.patch` for the tests) + `patches/android-log-privacy.patch` | node with the Android hole-punch pruning backend (whole file-system blocks, probe gate, released-byte counting, legacy config keys; `--epoch-roots` refused unless the policy is archive mode) and bounded statements cache (background `statements-compact` thread every 10 s off the node lock, non-fatal startup compaction; companion `patches/android-statements-cache.md`); the `--voter` start line keeps the pairing code out of z0d's log when `Z0_NO_PAIRING_CODE_LOG=1` (fingerprint only; the authenticated dashboard flow and the pairing file still show the code); `z0d version` reports `3.0.2 (g634501b)` |
| `z0-voter`, `z0-wallet`, `z0-wallet-rpc` | `native/z0` (z0-wallet crate v3.0.1) + `patches/android-lock-fallbacks.patch` + `patches/android-journal-safety.patch`; `z0-wallet-rpc` also gets `patches/upstream-wallet-rpc-owner-binder.patch`, `z0-wallet` gets `patches/upstream-wallet-dry-run-safety.patch`, both get `patches/upstream-wallet-rpc-flush-save.patch` (explicit `refresh` saves unconditionally) and `patches/upstream-wallet-claim-binding-pairing.patch` (WP3 F022: the staking daemon loads the paired voter's keys at start / before every step and uses the voter's weekly key for the first claim binding) | finality voter, wallet CLI, hot-wallet JSON-RPC; journal host binding (`Z0_MACHINE_ID`), `ever_issued` voter marker, atomic staking journal with restore barrier |
| `z0-miner` | `native/z0-Miner` (Apache-2.0, CPU only) + `patches/miner-parent-watch.patch` | optional pool miner, off by default. With `Z0_MINER_PARENT_WATCH=1` (set by `NodeService` only for `z0-miner`; argv unchanged) the miner records its parent pid at startup and stops itself (exit code 0, `logs/miner.log` line `parent process exited; miner stopping`) within ~1–2 s after the app process that started it dies (crash / OOM); without the variable (manual / host runs) it is unchanged. Companion `patches/miner-parent-watch.md` (F090) |
| `z0-dashboard` | `dashboard/` (Rust std + `qrcodegen = "=1.8.0"`) | loopback HTTP server, JSON status, composed UI (`ui.html` + `ui.css` + `ui_icons.svg` + `gabara-wallet-eye.js` + `ui.js`, all bundled locally). `Z0_BUILD_VERSION` is embedded as a fallback for `run/app-version`; default `3.2.0` |
| `z0-updater` | `dashboard/updater/` | upstream/app release checker |
| `sa2-prover`, `pa2-prover` | `native/z0/circuits/*/pqzk` | stake/payment proving backends (bundled; mainnet binding) |
| APK | `app/` + the nine binaries in `app/assets/bin/` + `bin/SHA256SUMS` + `bin/core-version.txt` + `config/installed-releases.json` + `app/assets/network/` + `app/assets/network-manifest.txt` + `app/assets/network-legacy.txt` + `app/libs/zxing-core-3.5.3.jar` + `app/res/` | `dist/apk/z0node.apk` (debug) or `dist/apk/z0node-release.apk` (`Z0_RELEASE=1`) |

`native/` holds pristine upstream snapshots (z0 v3.0.2 at commit
`634501b2083c47bebe2b03067f4345696a4d50fe`, z0-Miner v1.0.0, z0-Wallet v3.0.1 desktop
reference, z0-Voter docs-only snapshot). Do not edit them; put local changes in `patches/`.
`scripts/build_android.sh` applies the patches to `native/z0` (eleven-patch stack) and the
`miner-parent-watch` patch to `native/z0-Miner` automatically (idempotent, same `apply_patch`
helper: reverse-check then apply) before building. `patches/` (they apply to the v3.0.1 tree without modification; the v3.1.0 safety
branch adds the `upstream-wallet-*` patches (`upstream-wallet-rpc-owner-binder`,
`upstream-wallet-dry-run-safety`, `upstream-wallet-rpc-flush-save`,
`upstream-wallet-claim-binding-pairing`; a fifth, `upstream-wallet-stake-json`, is the v3.2.0
Phase 3 eleventh patch) and rewrites `android-lock-fallbacks`, the
backup/journal cluster adds `android-journal-safety`, and the log-privacy patch
`android-log-privacy` is the ninth patch (`upstream-wallet-claim-binding-pairing`, WP3 F022, is
applied tenth; `upstream-wallet-stake-json`, v3.2.0 Phase 3, is eleventh and last); **WP2 C3 regenerated the three storage patches** —
`android-v3-storage` (586 lines: `--epoch-roots` archive-only refusal, `epochs::produce_final`
pruned-block reason, legacy prune options module doc), `android-statements-cache` (1069 lines:
put-only appends, background compaction, bulk sync before the file lock, stale temp cleanup,
non-fatal startup; companion `patches/android-statements-cache.md`) and
`android-v3-storage-tests` (621 lines: `tests/pruning_staking.rs`, `tests/epoch_roots.rs`
produce_final pruned-block test) — on the same base, and the
eleven-patch stack is listed in CI / host-test order (and applies in that order in
`tests/host/run_native_tests.sh` and CI; `scripts/build_android.sh` applies the three
`upstream-wallet-*` patches first, then `android-lock-fallbacks` and the remaining patches);
the companion
markdown files for `android-statements-cache`, `android-journal-safety` and
`android-log-privacy` and `upstream-wallet-stake-json` carry the current line counts and sha256;
WP3 added the tenth patch `upstream-wallet-claim-binding-pairing` and v3.2.0 Phase 3 added the
eleventh `upstream-wallet-stake-json` — the eleven patches are):
`android-lock-fallbacks`, `upstream-wallet-rpc-owner-binder`,
`upstream-wallet-dry-run-safety`, `upstream-wallet-rpc-flush-save`, `android-v3-storage`,
`android-statements-cache`, `android-v3-storage-tests`, `android-journal-safety`,
`android-log-privacy`, `upstream-wallet-claim-binding-pairing`, `upstream-wallet-stake-json` (the 2.2.0 patches
`android-prune-punch` and `android-prune-hardening` were retired: upstream v3 carries journal
recovery and digest-form replay). `upstream-wallet-claim-binding-pairing` (233 lines, sha256
`417e7d090c765bd8db2918ada3e08617e687e04bc75de5fc98f24101cbf2be67`) is applied tenth
(after `android-log-privacy`): it loads the paired voter's keys at staking-daemon start,
refreshes them at the top of `step_until` and lazily in `claim_binding`, and adds the host
unit test `the_first_step_binds_the_claim_to_the_paired_voters_weekly_key` (including the
`pairing-stale` case: a real `step_until` after a key rotation rewrites the pairing following
daemon start; it fails if the `step_until` refresh is removed) (WP3 F022).
`android-journal-safety`, `android-log-privacy`, `upstream-wallet-claim-binding-pairing` and
`upstream-wallet-stake-json` are applied after the stack, outside the `STACK_PATCHES` shortcut
(see `scripts/build_android.sh`): journal-safety also reaches trees that already carry the older
storage stack; log-privacy is the ninth patch, upstream-wallet-claim-binding-pairing the tenth,
and upstream-wallet-stake-json the eleventh and last.
The WP1 follow-up regenerated `android-journal-safety.patch` (520 → 1049 lines: the moved-aside
vote-journal carry-over), and v3.2.0 regenerated it again (1049 → 3723 lines: the read-only
`vote-journal-status` probe, the guided `vote-journal-migrate` helper and its tests); a
`native/z0` tree patched by an earlier build still carries the old journal-safety hunks, which
the regenerated patch cannot reverse — restore `native/z0` once (`git checkout -- native/z0`)
before re-running `scripts/build_android.sh` on such a tree. Fresh checkouts are unaffected.
The patch count is now eleven; the v3.2.0 Phase 3 eleventh patch (`upstream-wallet-stake-json`)
adds machine-readable stake plan/result JSON and the enforced fee cap for automatic staking (see
below); the earlier ten patches and their order are unchanged.

**Miner patch (applied to `native/z0-Miner`, not to `native/z0`; the eleven-patch stack above is
unchanged):** `patches/miner-parent-watch.patch` (763 lines, sha256
`61663f19dd98ddd4d9b2951dca737bab2bdaa82347aef856b8608b3c44def80f`; companion
`patches/miner-parent-watch.md`) adds the parent-process watch to upstream z0-Miner v1.0.0
(F090): `src/miner/parent_watch.rs` (new), `pub mod parent_watch;` in `src/miner.rs`,
`super::parent_watch::spawn_from_env();` at the top of `src/miner/cli.rs` `main()`, and the
integration test `tests/parent_watch.rs`. With `Z0_MINER_PARENT_WATCH=1` the miner records its
parent pid at startup and a 1 s `getppid()` thread calls `std::process::exit(0)` after logging
`parent process exited; miner stopping` when the parent changes (the app process died);
already re-parented at startup (ppid 0/1) stops at once; without the variable the miner
behaves as before. On Windows hosts (host testing only; the Android build uses the Unix path)
the watch reads the parent pid from a Toolhelp32 process snapshot and polls a `SYNCHRONIZE`
handle opened with `OpenProcess` (`WaitForSingleObject(..., 0)`; kernel32 via `extern
"system"`, no new crate). The integration tests include real runtime tests that
force-kill a helper supervisor process (`TerminateProcess` / `SIGKILL`) and assert that the
real `z0-miner` binary logs the stop line and exits within 5 s (negative control: with the
watch disabled it keeps running until killed). It is client-side only (no consensus change) and the
miner's argv is unchanged (`NodeService.spawn` passes only the environment variable, for
`z0-miner` only). `scripts/build_android.sh` applies it with `apply_patch
"$ROOT/native/z0-Miner" "$ROOT/patches/miner-parent-watch.patch"`; `run_native_tests.sh` and
CI cover the `native/z0` stack only.

## Toolchain

| Tool | Version | Notes |
|---|---|---|
| Rust | 1.96.0 + target `aarch64-linux-android` | `rustup toolchain install 1.96.0`, `rustup target add aarch64-linux-android --toolchain 1.96.0` |
| Android NDK | r28c | `ANDROID_NDK_HOME` (clang/linker for aarch64, `llvm-strip`) |
| Android build-tools | 37.0.0 | `aapt2`, `zipalign`, `lib/d8.jar`, `lib/apksigner.jar` (`Z0_BUILD_TOOLS_DIR`) |
| JDK | 17 | `java`, `javac`, `jar`, `keytool` (`Z0_JDK_BIN`) |
| Android platform | API 36 (`android.jar`) | `Z0_ANDROID_JAR`; the manifest declares **minSdkVersion 28 and targetSdkVersion 28** (decision D3 — see below and [ARCHITECTURE.md](ARCHITECTURE.md#android-sdk-levels--targetsdk-28-decision-d3-f117)) |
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
(default 1.96.0), `Z0_BUILD_VERSION` (default `3.2.0`), `Z0D_GIT_DESCRIBE` (default
`g634501b`, the upstream commit the `z0d` build reports in `z0d version` and
`getinfo`), `Z0_CORE_VERSION` (default `3.0.2 (g634501b)`, written to
`app/assets/bin/core-version.txt`), `CARGO_HOME`/`RUSTUP_HOME` as usual.
Cargo fetches crates from crates.io into the normal cargo cache; the `Cargo.lock` files pin
versions.

**Android SDK levels (F117, decision D3).** The APK is compiled and linked against the Android 16
platform (`android-36`, build-tools 37.0.0) but the manifest keeps `minSdkVersion="28"` and
`targetSdkVersion="28"` (`app/AndroidManifest.xml`). targetSdk 28 is deliberate for the app's
24/7 supervision (legacy foreground-service start from `BootReceiver` on boot / package-replaced,
the 15-minute `AlarmManager` watchdog re-arm, notification behaviour); on Android 16 the app runs
in target-SDK compatibility mode. The cleartext rule is tightened independently by the
loopback-only network security config. Raising targetSdk to 34/35/36 is a separate
compatibility-tested change and is not part of v3.1.0. `scripts/build_apk.sh` ends by printing the
badging `minSdkVersion` / `targetSdkVersion` lines of the APK it built. Details:
[ARCHITECTURE.md](ARCHITECTURE.md#android-sdk-levels--targetsdk-28-decision-d3-f117) and
[COMPATIBILITY_MATRIX.md](COMPATIBILITY_MATRIX.md).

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
   converts classes to `classes.dex` with `d8` (min-api 28), adds the dex to the APK with a fixed
   ZIP timestamp (`jar --update --date=<JAR_DATE>`, default `1980-01-01T00:00:04Z` UTC),
   aligns with `zipalign` and signs with `apksigner` using v2+v3 only (no v1 `META-INF/*`
   files), then verifies the signature and checks that every ZIP entry keeps the canonical DOS
   timestamp (see "Reproducibility: measured behaviour and the prover root cause" below).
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

## Reproducible build (v3.1.0)

v3.1.0 (versionCode 34) keeps the embedded Z0 core at v3.0.1 (`gdb20455`) and adds client-side
patches only — no consensus change. A build is reproducible when it is made from the recorded
commit, patch stack and toolchain. Record all of these with the output hashes.

**Inputs to record**

- Commit: the `v3.1.0` release tag commit being built (v3.1.0 remediation; `git rev-parse HEAD`).
- `Z0_BUILD_VERSION=3.2.0` (embedded as the dashboard's `run/app-version` fallback; also the
  default in `scripts/build_android.sh` since v3.2.0).
- `Z0D_GIT_DESCRIBE=g634501b` (the upstream z0 v3.0.2 commit `z0d version` / `getinfo` report;
  never this repository's own git describe).
- `Z0_CORE_VERSION` default `3.0.2 (g634501b)` (written to `app/assets/bin/core-version.txt`).
- Manifest version: `app/AndroidManifest.xml` `versionName 3.2.0`, `versionCode 36`,
  `minSdkVersion 28`, `targetSdkVersion 28`.

**Toolchain versions**

| Tool | Version |
|---|---|
| Rust | 1.96.0 + `aarch64-linux-android` target (`RUSTUP_TOOLCHAIN=1.96.0`; cargo on `PATH`) |
| Android NDK | r28c (`ANDROID_NDK_HOME`) |
| Android build-tools | 37.0.0 (`aapt2`, `zipalign`, `lib/d8.jar`, `lib/apksigner.jar`) |
| JDK | 17 (`java`, `javac`, `jar`, `keytool`) |
| Android platform | API 36 `android.jar` |
| Host tools | bash, git, coreutils (`sha256sum`), tar, unzip, zip, gzip/xz/bzip2, iconv, Perl 5 (`Compress::Zlib`) |

**The eleven-patch stack** (line counts and SHA-256 of each patch; patches 1-10 at v3.1.0, patch
11 added in v3.2.0; applied to `native/z0` in this CI / host-test order by
`tests/host/run_native_tests.sh`; `scripts/build_android.sh` applies the three older
`upstream-wallet-*` patches first, then `android-lock-fallbacks`, the storage stack,
`android-journal-safety`, `android-log-privacy`, `upstream-wallet-claim-binding-pairing` and
last `upstream-wallet-stake-json`):

| # | Patch | Lines | SHA-256 |
|---|---|---|---|
| 1 | `android-lock-fallbacks.patch` | 728 | `191f0971bc5142c25676f493e40ae1cd3469ec5bbdfc258e71e4358042d03034` |
| 2 | `upstream-wallet-rpc-owner-binder.patch` | 365 | `2a64190424df9019b185b1ec0609a36255a96c9969f0c8d92658faa879d49445` |
| 3 | `upstream-wallet-dry-run-safety.patch` | 1824 | `0845e0b719d6531e5180ea800df392a11848d2888f75c6a1c1988b2c45e67b91` |
| 4 | `upstream-wallet-rpc-flush-save.patch` | 230 | `45bbcc35171b417aae318dcd950ee8c913d73895d34728e926dc8754a82a1fe9` |
| 5 | `android-v3-storage.patch` | 586 | `d9d736a9667d416f88cfa77c6196911dfa60b398c42f731471cb4f12a97ef94f` |
| 6 | `android-statements-cache.patch` | 1069 | `09a50e83cb7b2b455ad0712afbd3c3b8fdc1899c34da3fd507a171d34f69324e` |
| 7 | `android-v3-storage-tests.patch` | 624 | `58a34cd27e167420e6d0b47b46d761f58e43c1a0cdbf7894d8ee2d3dcd3dccd2` |
| 8 | `android-journal-safety.patch` | 3723 | `c70318c2b30a6aa35315c0df6a06fab2927b086cbbe2da6214ffcd813f1d515c` |
| 9 | `android-log-privacy.patch` | 190 | `e1fe69c247ba7236b08c7c1330b9b7173e664c409d2f526f07ad21019de7eb93` |
| 10 | `upstream-wallet-claim-binding-pairing.patch` | 233 | `417e7d090c765bd8db2918ada3e08617e687e04bc75de5fc98f24101cbf2be67` |
| 11 | `upstream-wallet-stake-json.patch` | 5414 | `122905c7b3f89fc432bda63c2cbc9fe32d664d5a04b06e909da45346b8f6c2c6` |

**Miner patch** (applied to `native/z0-Miner`, not to `native/z0`; the eleven-patch stack above is
unchanged):

| Patch | Lines | SHA-256 |
|---|---|---|
| `miner-parent-watch.patch` | 763 | `61663f19dd98ddd4d9b2951dca737bab2bdaa82347aef856b8608b3c44def80f` |

Check them with `wc -l patches/*.patch` and `sha256sum patches/*.patch`. The companion notes
(`patches/android-statements-cache.md`, `android-journal-safety.md`, `android-log-privacy.md`,
`upstream-wallet-dry-run-safety.md`, `upstream-wallet-rpc-flush-save.md`,
`upstream-wallet-rpc-owner-binder.md`, `upstream-wallet-stake-json.md`, `miner-parent-watch.md`)
carry the same figures where present. Patch 11 (`upstream-wallet-stake-json`, 5414 lines, sha256
`122905c7b3f89fc432bda63c2cbc9fe32d664d5a04b06e909da45346b8f6c2c6`; companion
`patches/upstream-wallet-stake-json.md`) adds `stake --plan-json PATH --result-json PATH
--max-fee-atoms ATOMS`, the shared planner/executor (`next_queue_step`), exact-note/prep/merge
fee preview, runtime fee cap before every proof and lost-`submitbond` expected stake id; no
z0d/ledger/stake/consensus change.

**Build commands (test-signed build — no production signing)**

```bash
# in a clean checkout (or copy) of the branch; native/z0 is pristine at HEAD
export ANDROID_NDK_HOME=/path/to/android-ndk-r28c
export RUSTUP_TOOLCHAIN=1.96.0
export Z0_BUILD_VERSION=3.2.0
export Z0D_GIT_DESCRIBE=g634501b
export PATH="$HOME/.cargo/bin:$PATH"
export Z0_JDK_BIN=/path/to/jdk-17/bin
export Z0_BUILD_TOOLS_DIR=/path/to/build-tools/37.0.0
export Z0_ANDROID_JAR=/path/to/platforms/android-36/android.jar
bash scripts/build_android.sh      # nine ARM64 binaries -> dist/android-arm64/ + SHA256SUMS
bash scripts/build_apk.sh          # default TEST-SIGNED -> dist/apk/z0node.apk (+ .sha256)
```

`scripts/build_android.sh` applies the patches to `native/z0` in place (idempotent); run it in a
copy or restore `native/z0` afterwards (`git checkout -- native/z0`; the patched tree is not
committed). `scripts/build_apk.sh` without `Z0_RELEASE` is the test-signed build
(`app/debug.keystore`, `android:debuggable="true"`). **Production signing** (`Z0_RELEASE=1` with
the release keystore and passwords) is a separate, owner-authorised step: the owner authorised
production signing for v3.1.0 on 2027-01-01 with the original production key (certificate
SHA-256 `12b961d3097c5ab4d56207d88b7d741c2223ceb2e4de2056c119974dae3c0f02`, the same key as
v3.0.3); it is not part of test builds, and no keystore or password file is ever read, printed
or committed by the test-signed build.

**Verify the outputs**

```bash
(cd dist/android-arm64 && sha256sum -c SHA256SUMS)
sha256sum -b dist/apk/z0node.apk > /tmp/apk.sha256 && diff /tmp/apk.sha256 dist/apk/z0node.apk.sha256
"$Z0_BUILD_TOOLS_DIR/aapt2" dump badging dist/apk/z0node.apk | head -3
#   package: name='com.gabara.z0node' versionCode='34' versionName='3.1.0'
#   and application-debuggable (test-signed default build)
"$Z0_BUILD_TOOLS_DIR/aapt2" dump badging dist/apk/z0node.apk | grep -E '^(minSdkVersion|targetSdkVersion):'
#   minSdkVersion:'28' / targetSdkVersion:'28'
"$Z0_BUILD_TOOLS_DIR/apksigner" verify --print-certs dist/apk/z0node.apk
bash tests/host/run_native_tests.sh     # eleven patches on a clean copy of native/z0 + native tests
```

`app/assets/bin/SHA256SUMS` (regenerated by `scripts/build_apk.sh`) lists the hashes of the nine
bundled binaries, `installed-releases.json` and `core-version.txt`; the built APK embeds those
files, so the binary hashes can be compared between two builds without unpacking the APK.
`dist/apk/z0node.apk.sha256` holds the APK hash in the same `<hash> *<name>` form as
`sha256sum -b`.

**Reproducibility: measured behaviour and the prover root cause.** Two clean builds of the same
commit with the same toolchain at *different* checkout directories produce byte-identical
`z0d`, `z0-voter`, `z0-wallet`, `z0-wallet-rpc`, `z0-miner`, `z0-dashboard` and `z0-updater`
(7 of 9), and identical `classes.dex`, `resources.arsc`, `AndroidManifest.xml`, resources and
network bundle, but different `pa2-prover` and `sa2-prover`. The cause is **checkout-path
dependence of the two proving backends**: the `pqzk` workspaces
(`native/z0/circuits/stake-air/pqzk`, `.../payment-air/pqzk`) are standalone `[workspace]` roots
whose path dependencies and `[patch]` overrides lie outside the workspace directory; Cargo
hashes such out-of-workspace path packages with their **absolute** path into the crate
disambiguator (`-C metadata`, fingerprint `"path"`, rlib `extra-filename`), which changes rustc
symbol hashes / DefPathHash and slightly perturbs ThinLTO code layout (section sizes shift;
strings and semantics are unchanged — the 27 `--remap-path-prefix` remaps keep the binaries free
of checkout-path strings). Workspace members and the path packages of the main `native/z0`
workspace hash workspace-relative and are path independent (identical fingerprints at two
checkout paths). There is **no run-to-run randomness**: two clean builds at the **same**
absolute directory are byte-identical for all nine binaries (all rlib/rmeta pairs included).
No practical stable-Cargo knob removes the path dependence: `--remap-path-prefix` only rewrites
recorded path strings, `-C codegen-units=1` and `-C lto=fat` were tested and still differ (and
change codegen), `RUSTFLAGS=-C metadata=...` cannot override Cargo's own path-dependent
metadata, `[patch]` path spelling and `CARGO_TARGET_DIR` have no effect (Cargo canonicalises
path packages to absolute paths), and Cargo 1.96.0 exposes only unstable `-Z` options
(`no-embed-metadata`, `root-dir`, `trim-paths`, `build-std`, ...) without a path-package
metadata remap. A source-level fix — making the pqzk packages members of a workspace whose root
contains their path deps (merging the pqzk manifests into `native/z0`'s workspace or moving
`stark-backend`/`crates` under the pqzk root) — would change feature unification, `[patch]`
scope, `Cargo.lock` resolution and the release profile of the provers: proof-relevant, needing a
dedicated design and proof-vector validation, so **not part of v3.2.0**.

**Canonical fixed-path rebuild procedure** (the achievable, verified guarantee: 9/9 identical
binaries and a byte-identical APK):

1. Clone the exact commit/tag to **one fixed absolute directory** on every build machine (for
   example `C:\z0-build\src` on Windows or `/src` in the build container/VM) and build there;
   differently named checkouts give different provers.
2. Run `scripts/build_android.sh` (`dist/android-arm64/` + `SHA256SUMS`), then
   `scripts/build_apk.sh` with the recorded JDK/build-tools/`android.jar` and the same **RSA**
   keystore (PKCS#1 v1.5 signatures are deterministic; an ECDSA key would randomise them).
3. To prove reproducibility, delete every build output **in place at the same path** (`target/`,
   `dist/`, `app/build`, `app/gen`, `app/assets/bin`; or `git clean -fdx` and re-clone at the
   same path), rebuild **sequentially** (never run two clean Rust builds concurrently on one
   host), and compare `dist/android-arm64/SHA256SUMS` (9/9 hashes, provers included) and the APK
   SHA-256.
4. Record the commit, toolchain (`rustc 1.96.0`, NDK r28c, JDK 17.0.21.1, build-tools 37.0), the
   keystore certificate SHA-256, the canonical path and all output hashes (`dist/android-arm64/*`,
   `dist/apk/z0node.apk(.sha256)`, the per-binary lines of `app/assets/bin/SHA256SUMS`, badging
   output, `core-version.txt`). Cross-host byte equality (Linux vs Windows host toolchains)
   remains untested.

**APK: byte-identical for identical dist binaries.** `scripts/build_apk.sh` makes the APK
reproducible for the same `dist/android-arm64/` binaries and the same RSA keystore.
`jar --update --date=<JAR_DATE>` stamps `classes.dex` — and every existing entry jar rewrites,
including the aapt2 entries — with a fixed UTC timestamp (default `1980-01-01T00:00:04Z`, TZ
independent; `Z0_JAR_DATE` overrides it, `SOURCE_DATE_EPOCH` is honoured inside the jar `--date`
range `1980-01-01T00:00:02Z`..`2099-12-31T23:59:59Z`). Before that change jar stamped
`classes.dex` with the d8 output's mtime (build wall-clock time) and apksigner copied the newest
entry's timestamp onto `META-INF/*`, so the signed entries and the v2/v3 digest differed on every
rebuild even though all entry contents (CRCs) were identical. Signing now emits **v2+v3 only**
(`--v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true
--min-sdk-version 28`; minSdk is 28, `apksigner verify` reports v3 true / v1 false and the same
certificate as before; the v1 `META-INF/*` files are gone, 136 entries instead of 139), and a
**post-sign guard** fails the build if any ZIP entry's DOS date is not the canonical `JAR_DATE`
date or its time is later than `JAR_DATE` (it catches a jar/apksigner regression back to
wall-clock timestamps). `tests/host/check_repro_apk.sh` proves it on the host: it copies
`app/`, `config/`, `scripts/` and the current `dist/android-arm64/` to a throwaway tree, generates
a throwaway RSA test keystore with `keytool` (never a release/production key), builds the APK
twice — 3 s apart, build 1 in `TZ=UTC` and build 2 in `Pacific/Kiritimati` (UTC+14, also as the
JVM `-Duser.timezone` so the timezone really changes even on Windows) — and asserts
`cmp`-identical APKs (same SHA-256 and size), `dist/apk/z0node.apk.sha256`, `apksigner verify`
(v3 true, v1 false, test certificate, RSA), unchanged badging (`minSdkVersion`/`targetSdkVersion`
28), no `META-INF/*` entries and every entry's DOS timestamp `1980-01-01 00:00:00` or
`00:00:04` (`unzip -Z -T -l`). It takes about a minute, skips (exit 0) when
`dist/android-arm64/` or the toolchain is missing (`Z0_REPRO_REQUIRE=1` turns that into exit 2),
and uses the same `Z0_JDK_BIN`/`Z0_BUILD_TOOLS_DIR`/`Z0_ANDROID_JAR`/`Z0_ANDROID_TOOLS_EXT`
discovery as `scripts/build_apk.sh` (a `Z0_JDK_BIN` in an `.../ext/jdk-*/bin` layout locates the
sibling build-tools and `android.jar` automatically). The v3.1.0 build record (commit, patch
hashes, toolchain, commands, output hashes; test-signed and production-signed) is kept with the
local deliverables, not in the repository.

## Tests

```bash
# dashboard + updater unit tests (Rust, no device)
(cd dashboard && cargo test --release --locked)           # 359 tests on Windows / 377 on Linux (Docker rust:1.96, incl. unix-only tests) for the final v3.2.0 release
(cd dashboard/updater && cargo test --release --locked)   # 13 tests

# pure-Java helpers (AppUpdate, BackupCrypto, BackupPolicy, BackupZip, LogScrub, RelockPolicy, VaultPolicy, StoragePolicy, AssetSync/ReplayLog, SyncPolicy, NodeRpcJson, KeeperHeartbeat, WatchdogPolicy, MinerGuard, MinerActive, VoteJournalRecovery, WalletAlertsPolicy)
Z0_JDK_BIN=/path/to/jdk-17/bin bash tests/host/run_java_tests.sh   # 3142 checks = 367 JavaHelpers + 88 StoragePolicy + 126 AssetSync + 102 SyncPolicy + 97 NodeRpcJson + 204 C2Helpers + 30 WP3 + 41 WP4 + 276 VoteJournalRecovery + 453 WalletAlertsPolicy + 433 WalletAlertsDelivery + 565 WatchHelpers (incl. staking claim cache/reward maturity) + 315 WatchScanner + 45 WP4InstallGuard
bash tests/host/test_android_hardening.sh                          # 2026 Android source-contract checks
bash tests/host/run_native_tests.sh                                # eleven-patch native stack: z0-wallet + z0d bin tests on a clean patched copy
bash tests/host/run_native_tests.sh --node-tests                   # also --lib statements::, statements_cache, prune, pruning_staking, epoch_roots produce_final
bash tests/host/test_update_health.sh                              # 20 checks
bash tests/host/test_update_android.sh                             # 220 checks (update_android.sh host tests: replay/stopped/wallet guard/offline check; frozen simulated clock + deadline-edge confirmation polls)
bash tests/host/check_repro_apk.sh                                 # reproducible APK: two builds ~1 min, byte-identical + DOS-1980-01-01 guard; SKIPs without dist/android-arm64 or Android toolchain
bash tests/host/check_docs_links.sh                                # README/docs relative links, images and #anchors

# v3.2.0 release-checks acceptance harness (test-only, synthetic offline chain; NOT in the APK) — see tests/acceptance/README.md
rustc --edition 2021 tests/acceptance/acc_selftest.rs -o tests/acceptance/acc_selftest.exe
tests/acceptance/acc_selftest.exe --inputs <package>/inputs-approval.json --out tests/acceptance/acc_selftest_out.json
#   optional comparator check (owner package, Python 3.10+):
#   python check.py --mode approval contract > contract_approval.json
#   tests/acceptance/acc_selftest.exe --inputs <package>/inputs-approval.json --oracle contract_approval.json
#   real-UI acceptance run (rebuilds the test-only ACC_MODE=1 fixture server, drives the real
#   dashboard UI in headless Chrome through acceptance.js, writes evidence under
#   tests/acceptance/out/ by default, optionally runs the owner's check.py via ACC_CHECK_PY):
bash tests/acceptance/run_acceptance.sh --apk <candidate.apk> --commit <full-git-commit>

# UI, API and screenshot tests (fixture server + host-built dashboard) — see tests/ui/README.md
rustc --edition 2021 -O tests/ui/fixture_server.rs -o tests/ui/fixture_server.exe
tests/ui/fixture_server.exe &            # 127.0.0.1:18120, fictitious fixtures only
bash tests/ui/api_smoke.sh               # 392 checks against the real host dashboard binary
bash tests/ui/update_sim_test.sh         # 97 checks: isolated update flow + simulated newer releases (incl. 4b version selection and 6 concurrent runs / source change)
# self-test (666 steps) and local screenshot/layout captures: tests/ui/run_selftest.ps1,
# capture_v320.ps1 (screenshots\v3.2.0; fixture port 18144, DevTools port 9344; identity-gated
# against the v3.2.0 fixture app 3.2.0 (36) / core 3.0.2 (g634501b) / Z0 v3.0.2;
# -PublishDir docs\images\gabara refreshes the curated README set, including the five-theme,
# guided-recovery and truthful Storage Saver screenshots, and composes banner-v3.2.0.png),
# capture_v310.ps1 (screenshots\v3.1.0; kept working for the v3.1.0 line),
# capture_eye_gif.ps1 (the animated Eclipse-eye README demonstration,
# docs\images\gabara\wallet-eye.gif), capture_rc11.ps1 and capture_screens.ps1 (headless Chrome;
# git-ignored local folders — the full capture set is not published; only the small curated set
# of screens on the README main page is)
```

`tests/host/test_update_android.sh` freezes its simulated clock: right after the fake `sleep()`
that advances `SECONDS` by the requested seconds, the fixture runs `unset SECONDS; SECONDS=0`.
Bash's `SECONDS` is otherwise a live wall clock, so under host load (two concurrent clean Rust
builds) one health-poll iteration could consume the whole timeout and fail the rollback health
wait intermittently (`ROLLBACK VERIFY FAILED to v3.0.3`, exit 4); with the frozen clock every
deadline depends only on iteration counts. A guard check asserts the fixture clock does not move
with real time, and two deterministic deadline-edge checks cover `wait_healthy_running()` and
`wait_healthy_stopped()`: both loops now also take the second confirmation sample when the first
fully healthy sample landed in the last poll interval before the deadline (`ok_streak == 1`), so a
node that recovers at the deadline edge is not falsely declared unhealthy or rolled back; the
negative paths keep `ok_streak == 0` and the same iteration counts. `tests/host/check_repro_apk.sh`
(usage, environment and assertions) is described under "Reproducibility" above; it runs on the
host in about a minute, never touches the repository working tree or `dist/apk/`, and uses only a
throwaway RSA keystore generated for the run.

`--edition 2021` is required when compiling the fixture server or the acceptance driver: both
include `dashboard/src/forecast.rs` via `#[path]` and that module uses edition-2021 `use FJ::*`
imports, so a plain `rustc` without `--edition 2021` (default 2015 edition) fails on `forecast.rs`.
The v3.2.0 additional-scope modules `dashboard/src/autobond.rs` (51 tests),
`viewwatch.rs` (50 tests), `alerts.rs` (38 tests), `autostake_plan.rs` (7 tests) and `forecast.rs`
(18 tests, 4 new contract tests) are pure std with no external crates, so they compile standalone (as their header
comments note, `rustc --edition 2021 --test <file>`) and are included unchanged by the dashboard,
the fixture server (`forecast.rs`) and the acceptance adapter (`autobond`, `viewwatch`, `alerts`,
`forecast`). The 666-step UI self-test has no new steps for the additional-scope cards; the
browser-driven real-UI acceptance run (`acceptance.js` via `run_acceptance.sh` against the
test-only `ACC_MODE=1` fixture server) writes its evidence under `tests/acceptance/out/` by
default, and its verified result is recorded in the [v3.2.0 release notes](RELEASE_NOTES-v3.2.0.md)
(`tests/acceptance/README.md`).

The z0 patch tests (`prune`, `prune_finality`, `prune_reorg`, `statements_cache`, `stripped_sync`,
wallet `exchange_rpc`, `stake_preview`, `stake_dry_run`) run on a Linux host with the patches
applied to a copy of `native/z0` (they are upstream/patched Rust tests; not needed for a normal
build). `bash tests/host/run_native_tests.sh --node-tests` runs the new z0-node storage tests
(`--lib statements::`, `--test statements_cache`, `--test prune`, `--test pruning_staking` and
the `epoch_roots` produce_final pruned-block test) in the CI `wallet-lock-tests` job;
`pruning_staking`'s ~66k-block `bond_exit_after_pruning_replays` is `#[ignore]`d and runs only
with `--ignored` (manually, about 3-4 minutes).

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
  metadata; the dashboard embeds `Z0_BUILD_VERSION`, and `z0d` embeds `Z0D_GIT_DESCRIBE`
  (pinned to the upstream commit — `g634501b` for v3.0.2; without the override `z0-node/build.rs`
  would record this repository's own git describe, which is unrelated).
- `scripts/build_apk.sh` regenerates `app/assets/bin/SHA256SUMS` (nine binaries +
  `installed-releases.json` + `core-version.txt`), verifies `app/assets/network/` against
  `app/assets/network-manifest.txt` (114 files, z0-main genesis SHA-256 `95d11590…618c`) and
  refuses to package an incomplete bundle. `network-legacy.txt` holds the 2.2.0 bundle's
  checksums (the migration's "known legacy file" list).

### Tests (host, v3.1.0)

```bash
(cd dashboard && cargo test --locked)                           # 359 tests on Windows / 377 on Linux (Docker rust:1.96, incl. unix-only tests) for the final v3.2.0 release
(cd dashboard/updater && cargo test --locked)                   # 13 tests
Z0_JDK_BIN=/path/to/jdk/bin bash tests/host/run_java_tests.sh   # 3142 checks = 367 JavaHelpers + 88 StoragePolicy + 126 AssetSync + 102 SyncPolicy + 97 NodeRpcJson + 204 C2Helpers + 30 WP3 + 41 WP4 + 276 VoteJournalRecovery + 453 WalletAlertsPolicy + 433 WalletAlertsDelivery + 565 WatchHelpers + 315 WatchScanner + 45 WP4InstallGuard
bash tests/host/test_android_hardening.sh                       # 2026 Android source-contract checks
bash tests/host/run_native_tests.sh                             # eleven-patch native stack: z0-wallet + z0d bin tests on a clean patched copy
bash tests/host/run_native_tests.sh --node-tests                # also the z0-node statements, statements_cache, prune, pruning_staking, epoch_roots targets
bash tests/host/test_update_health.sh                           # 20 checks
bash tests/host/test_update_android.sh                          # 220 checks
bash tests/host/check_repro_apk.sh                              # reproducible APK (two builds, byte-identical, DOS 1980-01-01 timestamps)
bash tests/host/test_v220_updater_compat.sh                     # 44 checks (frozen v2.2.0 snapshots under tests/host/v220 vs v3.0.0 metadata)
rustc --edition 2021 -O tests/ui/fixture_server.rs -o tests/ui/fixture_server.exe
tests/ui/fixture_server.exe &                                   # then run tests/ui/run_selftest.ps1: 666 steps
bash tests/ui/api_smoke.sh                                      # 392 checks
bash tests/ui/update_sim_test.sh                                # 97 checks
rustc --edition 2021 tests/acceptance/acc_selftest.rs -o tests/acceptance/acc_selftest.exe
tests/acceptance/acc_selftest.exe --inputs <package>/inputs-approval.json   # 62 approval-mode cases (test-only; see tests/acceptance/README.md)
bash tests/acceptance/run_acceptance.sh --apk <candidate.apk>               # real-UI acceptance run (ACC_MODE=1 fixture server + acceptance.js + headless Chrome)
```

The v3.2.0 additional-scope modules (`autobond.rs` 51 tests, `viewwatch.rs` 50, `alerts.rs` 38
incl. the Phase 2 engine/outbox/ack tests, `forecast.rs` 18 incl. 4 contract tests) are part of
the dashboard Rust suite; the Java total includes `WalletAlertsPolicyTest` (453 checks) and
`WalletAlertsDeliveryTest` (433 checks) for the Phase 2 Android alert delivery policy. The acceptance harness is test-only and
uses a synthetic offline chain; the comparator (`python check.py --mode approval ...`) and the
real-UI acceptance evidence are described in `tests/acceptance/README.md` and the final result
is recorded in the [v3.2.0 release notes](RELEASE_NOTES-v3.2.0.md).

The one-command form is `bash tests/host/run_native_tests.sh`: it extracts a clean copy of
`native/z0` from the repository (`git archive HEAD`), applies the eleven patches in CI order with
`git apply` (the repository's `native/z0` is never modified) and runs
`cargo test --locked -p z0-wallet --lib --test os_lock --test stake_journal --test stake_signer
--test stake_history --test vote_duty -- --test-threads=1`, then
`cargo test --locked -p z0-node --bin z0d -- --test-threads=1` (the `z0d` bin tests, including
the R4 log-privacy tests) (the CI `wallet-lock-tests` job runs the same script with `--node-tests`, which also runs
`--lib statements::`, `--test statements_cache`, `--test prune`, `--test pruning_staking` and
the `epoch_roots` produce_final pruned-block test; `pruning_staking`'s ~66k-block
`bond_exit_after_pruning_replays` is `#[ignore]`d and runs only with `--ignored`; `--all` runs
every `z0-wallet` test target, the `z0d` bin tests run in both modes, `--keep` keeps the
patched copy and `--help` prints the header).
On the Windows host the cross-platform tests run (195 lib tests, os_lock 12, stake_journal 8,
vote_duty 8, z0d bin 7); the `#[cfg(unix)]` flock(2) and CLI side-effect tests run on
Linux/macOS and in CI.
Upstream and patch tests on the host: `cargo test -p z0-wallet --lib --bins --test stake_dry_run
--test stake_preview --test exchange_rpc --test rpc_refresh_save --test vote_duty --test stake_journal`
(195 lib tests on the Windows host, 207 including the unix-only ones, plus the binder,
dry-run/preview, explicit-refresh-save and journal tests: `vote_duty::z0_machine_id_binds_the_vote_journal_to_a_device_and_refuses_a_copy`,
`stake_journal::a_staking_journal_killed_before_its_barrier_is_barriered_on_reopen` and
`stake_journal::create_new_with_barrier_writes_header_and_barrier_in_one_file` are added by
`patches/android-journal-safety.patch`, which also adds the moved-aside-journal carry-over and
fail-closed `.old` tests
(`vote_duty::tests::a_new_installation_inherits_the_moved_aside_journals_history`,
`a_damaged_moved_aside_journal_refuses_a_new_installation`,
`a_recovered_installation_still_refuses_double_and_surround_votes_of_the_old_one`,
`a_recovered_installation_votes_only_in_its_own_registration_periods`, and in `tests/vote_duty.rs`
`z0_voter_carries_the_moved_aside_journal_into_a_new_installation` and
`z0_voter_refuses_a_damaged_moved_aside_journal`; `patches/android-log-privacy.patch` adds
`pairing_note_keeps_the_code_out_of_the_log_when_it_is_hidden`, `pairing_hide_value_rule` and
`pairing_note_is_hidden_when_the_environment_variable_is_set` to the `z0d` bin tests (7 total,
which `run_native_tests.sh` runs; the pre-existing pairing test now calls the pure
`pairing_note_with(.., false)` so it does not depend on the caller's environment)), and
`voter::tests::ever_issued_marks_a_used_voter_and_survives_ageing`
is one of the 195 lib tests; `rpc_refresh_save` is added by
`patches/upstream-wallet-rpc-flush-save.patch`),
`cargo test -p z0-node --lib` (store tests that rewrite files fail on a Windows host with
`PermissionDenied` on pristine v3.0.1 too; unix-only integration tests `tests/prune.rs`,
`tests/stripped_sync.rs` and `tests/statements_cache.rs` need a Linux/macOS host),
`cargo test -p z0-node --test statements_cache --test payment_suites`,
`cargo test -p z0-ledger --lib --test duty_weighted_claims --test weekly_keys --test staking`.
`patches/android-lock-fallbacks.patch` adds `crates/z0-wallet/tests/os_lock.rs` and
`stake_journal::zero_length_and_damaged_journals_restart_the_daemon_in_the_same_process`; running
`cargo test -p z0-wallet --test os_lock --test stake_journal -- --test-threads=1` gives 20 tests
on the Windows host and 22 on a Linux/unix host (the `#[cfg(unix)]` flock(2) branch and the
Unix-only cases run only there; `android-journal-safety.patch` adds the two F143 stake-journal
tests and `--test vote_duty` adds the `Z0_MACHINE_ID` process test).
The CI workflow (`ci.yml`) checks that the eleven patches apply cleanly in sequence to the
pristine `native/z0` copy, and its `wallet-lock-tests` job runs `--lib --test os_lock --test
stake_journal --test stake_signer --test stake_history --test vote_duty` on the Linux host, where
the same `cfg(unix)` flock(2) code the Android build ships is compiled and executed (including
the blocking `os_lock::lock` path through the prover-slot unit tests and the anchor lock).
The job was authored with the lock patch; its first GitHub run is still to be observed.

### Android lock tests (emulator, manual — never the live tablet)

On Android the wallet's file locks are `flock(2)` through bionic. The adb steps below run the
test binary as the `shell` user, which verifies the bionic/kernel flock behaviour on Android but
does **not** exercise the app's own process environment (an app-process seccomp filter could in
principle refuse `flock`; the code fails safe — the voter/daemon refuse to start with an error
instead of double-signing). For that reason a release should also confirm, on the same throwaway
emulator, that the installed app itself takes its locks: a throwaway debug build with a
throwaway wallet where `z0-voter` and the staking daemon actually open `data/voter/votes`
(`votes.lock`) and `stakesign` under the app uid without a lock error (the app's own logs show
the voter/daemon running). Never use the owner's live tablet. Steps:

```bash
# 1. Build the patched native/z0 (scripts/build_android.sh applies patches/) and the test binary
export ANDROID_NDK_HOME=/path/to/android-ndk-r28c RUSTUP_TOOLCHAIN=1.96.0
bash scripts/build_android.sh
. scripts/android_env.sh
(cd native/z0 && cargo test --no-run --locked -p z0-wallet --test os_lock --target aarch64-linux-android)
# 2. Run the os_lock test binary on the emulator (also covers two-process zombie and hard-link)
BIN=$(ls native/z0/target/aarch64-linux-android/debug/deps/os_lock-* | grep -v '\.d$' | head -1)
adb push "$BIN" /data/local/tmp/z0-oslock-test
adb shell chmod 755 /data/local/tmp/z0-oslock-test
adb shell TMPDIR=/data/local/tmp /data/local/tmp/z0-oslock-test --test-threads=1
# 3. Raw bionic flock probe: same-process second open and a child process must fail to lock
(cd tests/locktest && cargo build --release --locked --target aarch64-linux-android)
adb push tests/locktest/target/aarch64-linux-android/release/locktest /data/local/tmp/
adb shell /data/local/tmp/locktest /data/local/tmp/locktest.lock
```

All `os_lock` tests must pass on the emulator, and `locktest` must print `child flock -> -1`
(the child cannot take the lock the parent holds). The Android build workflow compiles the same
test binary with `cargo test --no-run` for `aarch64-linux-android`; it does not run it.
