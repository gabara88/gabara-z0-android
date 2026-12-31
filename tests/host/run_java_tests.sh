#!/usr/bin/env bash
# Host tests for the pure-Java helpers in app/src (AppUpdate, BackupCrypto, BackupPolicy, BackupZip,
# KeeperHeartbeat, LogScrub, MinerActive, MinerGuard, NodeRpcJson, RelockPolicy, ReplayLog,
# StoragePolicy, SyncPolicy, VaultPolicy, WatchdogPolicy):
# JavaHelpersTest (see its final total line), StoragePolicyTest (57 checks), AssetSyncTest
# (71 checks, incl. ReplayLog), SyncPolicyTest (WP2 D1), NodeRpcJsonTest (WP2 D2),
# C2HelpersTest (WP2 C2: KeeperHeartbeat, WatchdogPolicy, MinerGuard) and WP3HelpersTest (WP3:
# MinerActive — running-argv snapshot and the CPU-workers cap / applied-cap rule; the
# pending-restart rule lives on the dashboard side in main.rs). These
# classes have no Android imports, so they compile and run on a normal JDK 17.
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
  "$(W "$ROOT/app/src/com/gabara/z0node/WatchdogPolicy.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/JavaHelpersTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/StoragePolicyTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/AssetSyncTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/SyncPolicyTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/NodeRpcJsonTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/C2HelpersTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/WP3HelpersTest.java")" 2>"$OUT/javac.log" || { cat "$OUT/javac.log" >&2; exit 1; }
grep -v "warning: \[options\]" "$OUT/javac.log" >&2 || true
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.JavaHelpersTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.StoragePolicyTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.AssetSyncTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.SyncPolicyTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.NodeRpcJsonTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.C2HelpersTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.WP3HelpersTest
