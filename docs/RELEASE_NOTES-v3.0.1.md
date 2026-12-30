# Gabara Z0 Android v3.0.1

**Patch release — restore fix on fresh installs and a cleaner app screen. App 3.0.1 (versionCode 31), same embedded core (Z0 v3.0.0, `3.0.0 (g0647314)`), same production signing key.** No consensus, proof-verification or network change; no stored chain or wallet data is touched by the update itself.

Update from inside the app: **Settings → Updates → Check for Updates → Download & verify update → Install update**. Keep your usual backups.

## Fixed: "Restore app backup" on a fresh installation

Restoring an encrypted app backup onto a fresh install (moving from another device, or from the test-signed rc builds to the official release-signed app) was blocked: the node is started with the voter and **creates a new voter identity by itself within seconds of the first start** (`z0-voter init` writes `voter.key`, an empty `voter.json` and a header-only vote journal) before the dashboard can offer the restore. The app then saw "existing wallet or voter data" and kept *Restore app backup* disabled.

- A **never-used, auto-created voter identity** (nothing issued or counted in `voter.json`, no vote record in the journal) now still counts as a fresh installation, so the first-run wizard's **Restoring an existing installation? → Restore from backup…** card and **Settings → Backup & recovery → Restore app backup** are available.
- Any wallet file, or a voter identity that has issued or counted session keys or cast a vote, still makes the installation non-fresh — a used identity is never treated as disposable.
- A restore now always marks the installation non-fresh (`run/install.json`), gives a backup that carries no Storage Saver decision the neutral `run/saver.auto.json` (so an old restored backup can never switch Storage Saver on by itself), applies the same configuration rules as an in-place upgrade to a restored `data/z0d.json` (a 2.2.0 stock config keeps its 40,320-block checkpoint-only retention instead of falling to the one-day default; a Saver/archive/custom config is kept), and the node restarts gracefully so the restored RPC token, p2p identity, voter identity and settings take effect. The app waits for the restarted dashboard before reloading the page with the restored token.

## Changed: app navigation

- The native **top toolbar** above the dashboard (**‹ Node screen** and **Reload**) is gone.
- The native **Node screen** (node, synchronisation, storage, battery, background cards and service controls) is now the sidebar entry **Node screen**, directly below **System**, in the same style as the other sidebar items. On phones, where the sidebar is hidden, it is also at **System → Services → Open node screen**. Devices with an unsupported CPU get an **Open node screen** button on the start screen.
- **Reload** moved into the native Node screen as **Reload control panel** — it brings the control panel to the front and reloads the dashboard page (same as a browser refresh; useful if the page ever looks stuck).

## Validation

Host-side checks for this release: dashboard 48 tests, updater 4, host Java helpers 86 checks (including the auto-created voter restore cases), StoragePolicy 57, AssetSync/ReplayLog 71, update health 18, published v2.2.0 updater compatibility 44, API smoke 189, update simulation 45, UI self-test 314/314, patch stack + CI, and the privacy scanner on the exact source and release artifacts. The in-app update from 3.0.0 to this build was not observed on a physical device at publication time; see the release report for details.

## Release assets

- `GabaraZ0Node-v3.0.1-release.apk` — production-signed, non-debuggable, versionCode 31, ARM64 (Android 9+); the same signing certificate as v3.0.0 and v2.2.0.
- `GabaraZ0Node-v3.0.1-release.apk.sha256` — SHA-256 of the APK.
- `GabaraZ0Node-v3.0.1-source.zip` — sanitised source at the tagged commit.
- `GabaraZ0Node-v3.0.1-source.zip.sha256` — SHA-256 of the source archive.
- `SHA256SUMS` — the checksums of both files.
