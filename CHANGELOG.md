# Changelog

All notable changes to Gabara Z0 Node. Versions are release candidates (`v2.x.0-rcN`); dates are
given as year-month and are the local build dates of each candidate.

## [2.2.0-rc11] — 2026-12

- **GitHub release preparation.** Recommended free internal storage raised to **60 GB or more**
  for an unpruned node — requirements grow as the blockchain grows — in the README, docs, the
  dashboard Device page and the first-run wizard; the runtime storage-guard thresholds
  (30 / 20 / 10 / 5 GiB warnings, graceful stop below 5 GiB, resume at 8 GiB) are unchanged. The
  in-app update checker (**Settings → Updates**, automatic check every 12 h) now defaults to the
  project's GitHub repository `gabara88/gabara-z0-android` when no update source has been saved:
  a saved repository overrides it, and **Clear** disables checks until a source is entered again
  ("Update source not configured."). Official z0 upstream releases stay separate.
- **Automatic Gabara Storage Saver for fresh installations.** A fresh install records once that
  no data directory existed (`run/install.json`), arms automatic mode (`run/saver.auto.json`),
  shows **Waiting for initial sync**, and applies `{"prune_depth":20160,
  "prune_without_finality":true,"statements_cache_mb":256}` to `data/z0d.json` only after the
  node has been genuinely caught up (running, RPC ok, height > 0, outbound peer, fresh tip ≤ 600 s,
  not stalled) for a sustained 600 s with the height advancing (gaps over 180 s reset it). One
  controlled graceful restart is requested via `run/ctl` only when safe — deferred while a wallet
  operation is busy, a voting duty is recent, the node is user-stopped or storage-paused; at most
  two attempts (300 s confirmation window, 120 s minimum interval) then an error instead of a
  loop. Existing installations and custom `z0d.json` storage settings are never changed
  automatically. A user disable is permanent.
- **Permanent ON/OFF switch** in Settings → Storage, Node & Storage → Storage and Node & Storage
  → Pruning, with five coloured statuses (🟢 Active, 🔵 Waiting for initial sync, 🟡 Activation
  pending, ⚪ Disabled, 🔴 Error), the irreversible-removal warning and explicit enable/disable
  confirmations (`POST /api/storage/saver`).
- **Honest storage figures.** The hardcoded 6,500 MB/day fallback was removed. During the initial
  sync measured growth and lifespan show “Calculating after synchronisation” (“Waiting for node”
  when offline); afterwards measured physical (allocated) growth and lifespan are used. The
  Storage Saver card shows Available storage, Physical blockchain size, Actual space reclaimed,
  Measured daily growth, Estimated remaining lifespan, Storage Saver status, Statements cache,
  Prune passes reported, Logical growth and Optimised growth (labelled projection, not measured);
  figures are never added together.
- **Launcher icon, theme and name.** Adaptive launcher icon (black background, turquoise ring,
  white G; monochrome layer for themed icons), dark `AppTheme`, launcher name **Gabara Z0**
  (application label Gabara Z0 Node). `build_apk.sh` compiles `app/res/` with `aapt2`.
- **Redesigned native startup screen** (`MainActivity`): dark cards for node status,
  synchronisation (same caught-up rule), storage (with “Calculating after synchronisation”),
  battery temperature and background operation; actions Open control panel / Start node service /
  Stop all services; collapsed **Advanced** section (device, ABIs, PIDs, RPC, loopback URL,
  hidden-token note, `adb forward`, log paths).
- **Mobile Settings navigation list** (≤ 1023 px): full-width aligned rows with consistent icons;
  tablet landscape and desktop keep the wrapped pill row.
- **First-install wizard flicker fix:** status polling no longer rebuilds the wizard, dialogs
  restore it, the current step and completion are remembered locally (`z0wiz` cookie, never
  secrets), duplicate wizard starts are refused.
- **Privacy tooling:** `scripts/secret_scan.sh` extended with TAR/TAR.GZ/GZ/XZ/BZ2 and nested
  archives, image metadata, UTF-16 text, personal-term lists and whole-project (`--all-files`)
  scanning; helpers `scan_image_meta.pl`, `utf16_extract.pl`, `find_archives.pl`.
- Tests: dashboard Rust 45, UI self-test 300, API smoke 174, host Java helpers 56 + StoragePolicy
  57, update-health 18, updater 4; screenshots and layout checks from fictitious fixtures.
- **Documentation, CI and licensing cleanup (final RC11 publication pass):** corrected the
  RAM/storage requirements across the docs (4 GB minimum, 6 GB recommended; free-storage
  guidance raised to 60 GB or more in the GitHub release preparation entry above; ≈ 6–6.5 GB/day
  unpruned), recorded the measured tablet results separately from
  model projections in `docs/PRUNING.md`, replaced the README Storage Saver example with the
  rc11 screenshot (ON/OFF switch, Active), refreshed stale architecture/feature/build/
  troubleshooting statements and test counts, added the updater's Rust crate licences to
  `NOTICE`, fixed the GitHub build/CI workflows and made the privacy scanner public-ready.

## [2.2.0-rc10.3] — 2026-12

- Privacy hardening of the build: `scripts/android_env.sh` remaps builder paths out of all nine
  native binaries (no personal path strings remain), binaries are stripped of symbols, debug
  sections and compiler comments, build scripts refuse to package a binary with personal paths,
  `scripts/secret_scan.sh` scans binaries, APK contents, nested archives and tracked files, and
  `Z0_RELEASE=1` produces a non-debuggable release-signed APK with passwords passed via
  environment variables. No app or UI behaviour change. Test fixtures use fictitious data only.

## [2.2.0-rc10.2] — 2026-12

- **Gabara Storage Saver** name and calm running-node status card (Active / Activation pending /
  Disabled / Error with network finality reported separately), measured-vs-projected storage
  figures, expandable “How pruning affects recovery”.
- Animated **wallet status eye** in the hero ring (open only while spending is confirmed
  unlocked; closed with the white G when locked, disconnected or attestation-only).

## [2.2.0-rc10.1] — 2026-12

- Persistent wallet-operation progress card: live elapsed timer, device-measured ETA, stage
  chips, multi-bond counters, genuine progress bars, persistence across navigation/refresh,
  paused-daemon label, duplicate-submission guard and automatic refresh after completion.

## [2.2.0-rc10] — 2026-12

- **Wallet payment fix:** the hot-wallet RPC attaches the d2 owner binder so incoming payments
  alongside staking claim notes are received (`patches/upstream-wallet-rpc-owner-binder.patch`).
- **Dry-run safety:** `stake --denomination --dry-run` is a true preview; send dry-runs do not wait
  on the prover slot; fixed-term unstake dry-run is a preview
  (`patches/upstream-wallet-dry-run-safety.patch`).
- Send/Stake dialogs require a matching Preview before Confirm and state why Confirm is disabled;
  live job progress, prover-readiness card, wallet sync-health banner.
- Storage accounting: measured physical growth/lifespan, prune-eligibility card, production
  pruning opt-in through `data/z0d.json` with explicit user control.

## [2.2.0-rc9] — 2026-12

- **Bounded statements cache** (`patches/android-statements-cache.patch`, `--statements-cache-mb` /
  `statements_cache_mb`; off by default): caps the statements index, drops the oldest entries
  first, rebuilds misses from `blocks.z0`.
- Storage optimisation card: pruning status, cache usage/limit, reclaimed bytes and measured
  growth vs projections.

## [2.2.0-rc8] — 2026-12

- Storage accounting v2: allocated (`st_blocks`) sampling, forecast states, time-to-safe-stop
  countdown, physical growth chart.
- **Prune hardening patch** (`patches/android-prune-hardening.patch`): finish a pending prune
  journal at the start of every pass, retry transient hole-punch probe errors, restore pruned
  losing-branch bodies from stored digests on reorg replay, add the default-off
  `--prune-without-finality` option.
- Battery/thermal/power display fixes.

## [2.2.0-rc5 … rc7] — 2026-12

- rc5: in-app dashboard as the launcher with the native node screen beside it; Settings → Access
  & security (256-bit tokens for fresh installs, show/copy/regenerate, device-lock protection,
  Stop all services); 5-step first-run wizard; mining hashrate parser fix and in-place log
  handling; Gabara App Updates (GitHub Releases source, checksum/signature/version verification,
  PackageInstaller); encrypted full-app backup/restore; release-signing build path.
- rc6: Wallet → My address modal — Copy full address, Copy short address, full QR code view.
- rc7: Available balance strip in the Send Z0 and Stake Z0 dialogs.
- rc4: About the Developer (“Made by Gabara”, public donation address), header brand “Gabara z0
  Node”, hardware detection, System → Device page, manufacturer background
  guides, Settings → Performance profiles; sub-tabs wrap on narrow screens.

## [2.2.0-rc1 … rc3] — 2026-12

- Dashboard v7 redesign: dark-first premium theme with optional light theme, eight sections
  (Overview, Wallet, Staking & Voting, Rewards, Mining, Node & Storage, System, Settings),
  collapsible sidebar, mobile bottom navigation, charts from one-minute telemetry samples,
  searchable log viewer, address book, bonds cache.
- Restricted-signing automatic-attestation daemon (consent + fresh authentication; spending
  locked while it runs), session login with CSRF/Origin checks, fresh re-authentication window.
- rc2: watchdog/duplicate-process fixes and adoption of a running staking daemon across a
  dashboard restart; rc3: expandable details stay open across refreshes.

## [2.1.0-rc1] and [2.0.0-rc1] — 2026-12

- Initial integrated Android node, voter, dashboard and proof-pruning backend (v2.0.0-rc1).
- Dashboard v6, wallet modes (voting-only / full local / external watch-only), voter pairing,
  QR scanning (ZXing core), backup/recovery phrase/view-key export, rewards and mining pages
  (v2.1.0-rc1).
