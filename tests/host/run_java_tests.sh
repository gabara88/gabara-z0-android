#!/usr/bin/env bash
# Host tests for the pure-Java helpers in app/src (AppUpdate, BackupCrypto, BackupPolicy, BackupZip,
# KeeperHeartbeat, LogScrub, MinerActive, MinerGuard, NodeRpcJson, RelockPolicy, ReplayLog,
# StoragePolicy, SyncPolicy, VaultPolicy, VoteJournalRecovery, WalletAlertsPolicy, WatchdogPolicy,
# WatchPolicy, WatchRpcJson, WatchBonds, WatchLedgerBuilder, WatchSnapshotBuilder, WatchRpcClient,
# WatchScanner):
# JavaHelpersTest (367 checks), StoragePolicyTest (88 checks),
# AssetSyncTest/ReplayLog (126 checks, incl. the Phase 1 F024 reassessment cases and the
# 2027-01-01 F024 re-assessment checks: later-3.0.x KEEP marker, restore nuances, carried backup),
# SyncPolicyTest (102 checks, WP2 D1), NodeRpcJsonTest (97 checks, WP2 D2),
# C2HelpersTest (204 checks, WP2 C2: KeeperHeartbeat, WatchdogPolicy, MinerGuard),
# WP3HelpersTest (30 checks, WP3: MinerActive — running-argv snapshot and the CPU-workers cap /
# applied-cap rule; the pending-restart rule lives on the dashboard side in main.rs),
# WP4HelpersTest (41 checks, WP4: AppUpdate busy/install-outcome/verified-update helpers —
# F141/F144/F148/F100, plus the F147 review update_pending_id parser),
# VoteJournalRecoveryTest (276 checks, v3.2.0 guided vote-journal recovery — RECOVERY_CONTRACT.md:
# typed snapshot parsing, kind selection, resume variant, reviewDigest, pre/post-prompt blockers
# for wallet and voter, redacted-details whitelist, copy constants, typed-only detection and the
# BackupZip backup.last.json manifest),
# WalletAlertsPolicyTest (453 checks, v3.2.0 private-by-default wallet alerts — channel/kind
# constants, locked-screen redaction, unlocked detail, dedupe of replayed event ids, lifecycle
# markers that are not alerts, denied-permission history preservation, null/unknown safety; the
# Phase 2 kind additions run the kind/label/redaction/dedupe loops over all ten alert kinds),
# WalletAlertsDeliveryTest (433 checks, v3.2.0 Phase 2 Android alert delivery policy — strict
# outbox JSON parsing and bounds, delivered-id set cap/round trip, per-category toggles,
# duplicate prevention across restarts by cursor + delivered ids, locked/unlocked content and
# the generic public version, permission denied in-app only (never retro-posted), poster
# failure, cursor/more semantics, the bounded-retention trimmed_below jump, the server
# sequence-regression rewind and the ack body with numbers and enum strings only),
# WatchHelpersTest (565 checks, v3.2.0 Phase 1 live-balance scanner helpers: wallet identity
# vectors, run/watch.json parsing, opt-out/identity decisions, watch-only argv, canonical/reorg
# ports, strict z0d/wallet-rpc JSON parsers incl. the >1 MiB history bound and the
# getstakinginfo reward maturity, bond cache + public staking claim cache parsing/validation,
# exact-atom ledger cross-checks incl. staking/mining immature reward buckets and the fail-closed
# cache height/maturity/claimed-sum checks, the golden watch.snapshot.json fixture shared with the
# Rust test in main.rs, and the loopback HTTP client against a java.net.HttpServer stub),
# WatchScannerTest (315 checks, the pure refresh/canonical/reorg/catch-up/backoff state machine
# with fake z0d, wallet, clock and files — new-block live snapshot, fallback renewal and 150 s
# cap, bracket retries, reorg rollback, deep-reorg full rescan, behind/disconnected snapshots,
# bond provenance, opt-out/identity skips, checkpoint ring pruning, backoff and coalescing) and
# WP4InstallGuardTest (45 checks, WP4 F147 review): drives the REAL AppUpdateManager.install()
# (app/src) compiled against the minimal Android stubs in tests/host/android-stubs and a
# loopback mock dashboard that flips update_pending to true once run/update.pending exists —
# proves the guard's own marker no longer self-deadlocks the in-app install while a foreign or
# concurrent pending marker still refuses. Everything compiles and runs on a normal JDK 17.
# Usage: bash tests/host/run_java_tests.sh
#   needs a JDK 17: Z0_JDK_BIN, <repo>/tools/android/ext/jdk-*/bin, or javac on PATH (CI runners).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
JDK="${Z0_JDK_BIN:-}"
if [ -z "$JDK" ]; then
  for d in "$ROOT"/tools/android/ext/jdk-*/bin; do [ -d "$d" ] && JDK="$d" && break; done
fi
if [ -z "$JDK" ] && command -v javac >/dev/null 2>&1; then
  # A JDK on PATH (e.g. the GitHub ubuntu-latest runner): use its bin directory.
  JDK="$(cd "$(dirname "$(command -v javac)")" && pwd)"
fi
fx() { if [ -f "$1.exe" ]; then echo "$1.exe"; else echo "$1"; fi; }
[ -n "$JDK" ] && [ -d "$JDK" ] || { echo "run_java_tests.sh: JDK not found (set Z0_JDK_BIN or put javac on PATH)" >&2; exit 1; }
JAVAC="$(fx "$JDK/javac")"; JAVA="$(fx "$JDK/java")"
OUT="$ROOT/logs/host-java-tests"
rm -rf "$OUT"; mkdir -p "$OUT"
W() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }
"$JAVAC" -encoding UTF-8 -source 8 -target 8 -Xlint:-options -d "$(W "$OUT")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/AppUpdate.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/AssetSync.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/BackupCrypto.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/BackupPolicy.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/BackupZip.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/KeeperHeartbeat.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/LogScrub.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/MinerActive.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/MinerGuard.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/NodeRpcJson.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/RelockPolicy.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/ReplayLog.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/StoragePolicy.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/SyncPolicy.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/VaultPolicy.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/VoteJournalRecovery.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/WalletAlertsPolicy.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/WatchdogPolicy.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/WatchPolicy.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/WatchRpcJson.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/WatchBonds.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/WatchLedgerBuilder.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/WatchSnapshotBuilder.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/WatchRpcClient.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/WatchScanner.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/JavaHelpersTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/StoragePolicyTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/AssetSyncTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/SyncPolicyTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/NodeRpcJsonTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/C2HelpersTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/WP3HelpersTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/WP4HelpersTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/VoteJournalRecoveryTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/WalletAlertsPolicyTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/WalletAlertsDeliveryTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/WatchHelpersTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/WatchScannerTest.java")" 2>"$OUT/javac.log" || { cat "$OUT/javac.log" >&2; exit 1; }
grep -v "warning: \[options\]" "$OUT/javac.log" >&2 || true
# tests/host/fixtures/watch-snapshot.golden.json is located through Z0_ROOT (also read by the
# Rust test in dashboard/src/main.rs that feeds it to acc_parse_watch_snapshot + evaluate).
export Z0_ROOT="$ROOT"
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.JavaHelpersTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.StoragePolicyTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.AssetSyncTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.SyncPolicyTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.NodeRpcJsonTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.C2HelpersTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.WP3HelpersTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.WP4HelpersTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.VoteJournalRecoveryTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.WalletAlertsPolicyTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.WalletAlertsDeliveryTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.WatchHelpersTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.WatchScannerTest

# WP4 F147 review: AppUpdateManager.install() against the Android stubs + a loopback busy mock.
GUARD_OUT="$OUT/guard"
mkdir -p "$GUARD_OUT"
"$JAVAC" -encoding UTF-8 -source 8 -target 8 -Xlint:-options -d "$(W "$GUARD_OUT")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/AppUpdate.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/AppUpdateManager.java")" \
  "$(W "$ROOT/tests/host/android-stubs/android/app/PendingIntent.java")" \
  "$(W "$ROOT/tests/host/android-stubs/android/content/Context.java")" \
  "$(W "$ROOT/tests/host/android-stubs/android/content/Intent.java")" \
  "$(W "$ROOT/tests/host/android-stubs/android/content/IntentSender.java")" \
  "$(W "$ROOT/tests/host/android-stubs/android/content/pm/PackageInfo.java")" \
  "$(W "$ROOT/tests/host/android-stubs/android/content/pm/PackageInstaller.java")" \
  "$(W "$ROOT/tests/host/android-stubs/android/content/pm/PackageManager.java")" \
  "$(W "$ROOT/tests/host/android-stubs/android/content/pm/Signature.java")" \
  "$(W "$ROOT/tests/host/android-stubs/android/content/pm/SigningInfo.java")" \
  "$(W "$ROOT/tests/host/android-stubs/android/os/Build.java")" \
  "$(W "$ROOT/tests/host/android-stubs/com/gabara/z0node/UpdateInstallReceiver.java")" \
  "$(W "$ROOT/tests/host/android-stubs/org/json/JSONObject.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/WP4InstallGuardTest.java")" 2>"$OUT/javac-guard.log" || { cat "$OUT/javac-guard.log" >&2; exit 1; }
grep -v "warning: \[options\]" "$OUT/javac-guard.log" >&2 || true
"$JAVA" -cp "$(W "$GUARD_OUT")" com.gabara.z0node.WP4InstallGuardTest
