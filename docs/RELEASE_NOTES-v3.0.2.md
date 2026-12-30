# Gabara Z0 Android v3.0.2

**Patch release — in-app update fix on Android 12+. App 3.0.2 (versionCode 32), same embedded core (Z0 v3.0.0, `3.0.0 (g0647314)`), same production signing key.** No consensus, proof-verification or network change; no stored chain or wallet data is touched by the update itself.

## Fixed: the Android confirmation dialog for in-app updates never appeared

On Android 12+ the app hands the downloaded, verified APK to Android's PackageInstaller with
"user action required" and shows *"Android is asking you to confirm the update…"*. The system then
first answers with `STATUS_PENDING_USER_ACTION` and delivers the installer's confirmation screen
as an `Intent` (`Intent.EXTRA_INTENT`), which the app's `UpdateInstallReceiver` is supposed to
start. The receiver only logged the status, so **the system dialog never appeared** and the
update stayed pending (the tablet kept running the old version). This affected in-app updates on
Android 12–16 the first time the in-app update was actually exercised on a device.

`UpdateInstallReceiver` now starts the confirmation screen (with `FLAG_ACTIVITY_NEW_TASK`) when
the status is `STATUS_PENDING_USER_ACTION`; Android then asks you to confirm, installs the update
in place and restarts the app. Nothing else about the update flow changed (same SHA-256 / package
/ versionCode / signing-identity checks, same wallet-busy refusal, same 250 MiB cap).

## How to get it (one-time bootstrap for 3.0.0 / 3.0.1 users)

The receiver that handles an install belongs to the **installed** app, so a device still on
3.0.0 or 3.0.1 cannot install this fix from inside the app — after **Download & verify update**
the system confirmation will not appear (nothing is installed or changed; you can leave that card
alone). Install this one release once from the APK:

- download `GabaraZ0Node-v3.0.2-release.apk` on the device and open it (allow "Install unknown
  apps" for the browser/file manager), or
- `adb install -r GabaraZ0Node-v3.0.2-release.apk` (same signing key; versionCode 32 > 31 keeps
  all app data).

From 3.0.2 onward **Settings → Updates → Check for Updates → Download & verify update → Install
update** shows Android's confirmation and installs in place. (Devices installing 3.0.2 fresh, or
updating from v2.2.0, are unaffected by the bootstrap note.)

## Validation

Host-side checks: dashboard 48 tests, updater 4, host Java helpers 86, StoragePolicy 57,
AssetSync/ReplayLog 71, update health 18, published v2.2.0 updater compatibility 44, API smoke 189,
update simulation 45, UI self-test 314/314, the privacy scanner on the exact source and release
artifacts, and both the published v2.2.0 and v3.0.0 updaters against the live metadata (3.0.1 →
3.0.2 offered). The fixed in-app confirmation flow on Android 16 is exercised for the first time
with the next release after this one; this build was installed on the test tablet via `adb
install -r`.

## Release assets

- `GabaraZ0Node-v3.0.2-release.apk` — production-signed, non-debuggable, versionCode 32, ARM64 (Android 9+); the same signing certificate as 3.0.1, 3.0.0 and 2.2.0.
- `GabaraZ0Node-v3.0.2-release.apk.sha256` — SHA-256 of the APK.
- `GabaraZ0Node-v3.0.2-source.zip` — sanitised source at the tagged commit.
- `GabaraZ0Node-v3.0.2-source.zip.sha256` — SHA-256 of the source archive.
- `SHA256SUMS` — the checksums of both files.
