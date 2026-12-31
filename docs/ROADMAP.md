# Roadmap

> **v3.0.3 note:** the current release is app 3.0.3 (versionCode 33) with Z0 core v3.0.1 (commit `db20455`; no consensus change, faster sync); open items and limitations are listed in [MIGRATION_V3.md](MIGRATION_V3.md#known-limitations-and-coverage).

Status: **v3.0.3** (versionCode 33, embedded Z0 core v3.0.1) is the current official release
(experimental — see the README disclaimer). It runs on ARM64 Android 9+; the reference
environment is a Samsung Galaxy Tab A11+ (Android 16). The released line so far is `2.2.0` →
`3.0.0` → `3.0.1` → `3.0.2` → `3.0.3`; the next planned release is **v3.1.0** (versionCode 34),
the remediation line whose work packages are developed locally on the `fix/wp1-safety` branch
(not yet released or signed for production — production signing and publishing require the
owner's separate approval). `2.2.1` / `2.2.2` / `2.3.0` are not planned; the v2.2.x line was
superseded by v3.0.0.

## Done in v3.0.x

- Z0 core v3.0.1 in app 3.0.3 (Z0 core v3.0.0 in app 3.0.0–3.0.2; multi-peer sync and the
  checkpoints to block 53,000 are in 3.0.3 / core v3.0.1 only), one-time
  after-update replay with progress, bounded statements cache, Storage Saver retention profiles
  (one-day 2,880 / seven-day 20,160 / stock 40,320), encrypted in-app state, in-app updates,
  native Node screen sidebar entry (v3.0.1), in-app update confirmation fix (v3.0.2).
- v3.1.0 remediation in progress on the local development branch: WP1 safety (atomic wallet
  writes, restore gates, journal carry-over, Keystore vault binding), WP2 node/supervisor/Storage
  Saver reliability, WP3 staking/mining/navigation, WP4 update tooling/docs/CI (this line).

## Done in v2.2.0 (historical)

- Full node (`z0d`), finality voter, official wallet/wallet-RPC, optional pool miner and proving
  backends bundled for ARM64 and supervised by a foreground service with watchdog and boot restart.
- Dark-first dashboard v7 (optional light theme) with overview, wallet, staking & voting, rewards,
  mining, node & storage, system and settings; native startup screen; first-run setup wizard.
- **Gabara Storage Saver**: automatic profile on fresh installations (waiting for initial sync →
  sustained caught-up verification → one graceful restart when safe), permanent ON/OFF switch
  with five statuses, honest measured storage figures, irreversibility warnings.
- Wallet security: restricted staking daemon, fresh re-authentication, encrypted app backup,
  Keystore-sealed passphrase, token/session hardening, device-lock dashboard protection.
- Adaptive launcher icon and "Gabara Z0" launcher name; mobile Settings navigation list;
  flicker-free wizard.
- Privacy: build-path remapping and stripping, privacy guards, extended `secret_scan.sh`
  (archives, nested archives, image metadata, UTF-16, personal terms, whole-project scan).

## Next

1. Broader device testing: more ARM64 phones/tablets, Android versions and vendor skins;
   fill in [COMPATIBILITY_MATRIX.md](COMPATIBILITY_MATRIX.md) with results.
2. On-device acceptance of the Android-native paths (launcher, native startup screen, WebView
   rendering, device-lock prompts, notification permission, scanner, update install, backup
   restore) on a clean device.
3. Reproducible clean-checkout builds on a Linux host and CI. Status: `ci.yml` has run on
   GitHub for the v3.0.3 snapshot (host-tests job, recorded run 52732698100, conclusion
   success); the steps/jobs added there for v3.1.0 (update tooling tests, API smoke, update
   simulation, v2.2.0 compatibility, the UI self-test job) have not yet run on a GitHub runner.
   `android-build.yml` (ARM64 binaries + APK + privacy scan) is authored and has not been
   executed on a CI runner.
4. Release-key custody: the production release key signs v2.2.0 and future releases; keep an
   offline backup of the keystore and document a staged migration path for test-signed installs.
5. When the network's finality parameters become active: monitor finality participation and
   record the effects on storage pruning.
6. Offer the Android pruning/statements-cache patches upstream where applicable.
7. External storage relocation for the chain database (not implemented; would need a filesystem
   with hole punching — exFAT does not support it).
8. Longer soak runs (24–72 h) across reboot, low-battery and network-loss scenarios.

## Known limitations

- Compatibility beyond the reference device is untested; x86 emulators and 32-bit devices are not
  supported.
- Proof pruning is irreversible; old proofs cannot be restored by disabling Storage Saver.
- The optional miner pauses on thermal limits and is off by default; solo mining is not supported
  on Android.
- Storage estimates are model projections when not measured; they are labelled as such.
