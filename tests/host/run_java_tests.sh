#!/usr/bin/env bash
# Host tests for the pure-Java helpers in app/src (AppUpdate, BackupCrypto, BackupPolicy, BackupZip,
# StoragePolicy): JavaHelpersTest (see its final total line), StoragePolicyTest (57 checks) and
# AssetSyncTest (71 checks). These classes have no Android imports, so they compile and run on a
# normal JDK 17.
# Usage: bash tests/host/run_java_tests.sh   (needs Z0_JDK_BIN or tools/android/ext/jdk-*/bin)
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
JDK="${Z0_JDK_BIN:-}"
if [ -z "$JDK" ]; then
  for d in "$ROOT"/tools/android/ext/jdk-*/bin; do [ -d "$d" ] && JDK="$d" && break; done
fi
fx() { if [ -f "$1.exe" ]; then echo "$1.exe"; else echo "$1"; fi; }
[ -n "$JDK" ] && [ -d "$JDK" ] || { echo "run_java_tests.sh: JDK not found (set Z0_JDK_BIN)" >&2; exit 1; }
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
  "$(W "$ROOT/app/src/com/gabara/z0node/ReplayLog.java")" \
  "$(W "$ROOT/app/src/com/gabara/z0node/StoragePolicy.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/JavaHelpersTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/StoragePolicyTest.java")" \
  "$(W "$ROOT/tests/host/com/gabara/z0node/AssetSyncTest.java")" 2>"$OUT/javac.log" || { cat "$OUT/javac.log" >&2; exit 1; }
grep -v "warning: \[options\]" "$OUT/javac.log" >&2 || true
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.JavaHelpersTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.StoragePolicyTest
"$JAVA" -cp "$(W "$OUT")" com.gabara.z0node.AssetSyncTest
