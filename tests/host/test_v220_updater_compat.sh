#!/usr/bin/env bash
# Compatibility of the PUBLISHED v2.2.0 updater with the v3.0.0 release metadata.
#
# A tablet still running v2.2.0 discovers the new release with the updater and the AppUpdate
# helpers that shipped in the v2.2.0 APK. This test builds that updater from FROZEN copies of
# the published v2.2.0 sources under tests/host/v220/ (byte-identical to git tag v2.2.0, pinned
# by SHA-256; the working-tree dashboard/updater and AppUpdate sources may change and are not
# pinned here) and feeds it realistic v3.0.0 GitHub release metadata through the loopback mock
# API: version selection (draft ignored, standard release accepted), asset selection (the one
# production APK and its .sha256 sidecar among five assets), URLs and size. It then compiles the
# frozen v2.2.0 AppUpdate.java and checks the download-side rules the tablet applies: checksum
# sidecar/SHA256SUMS parsing, allowed download hosts, the 250 MiB APK cap and the
# versionCode/signer guards.
#
# Usage: bash tests/host/test_v220_updater_compat.sh   (needs cargo, rustc, curl, a JDK 17)
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
W() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }
fx() { if [ -f "$1.exe" ]; then echo "$1.exe"; else echo "$1"; fi; }
JDK="${Z0_JDK_BIN:-}"
if [ -z "$JDK" ]; then
  for d in "$ROOT"/tools/android/ext/jdk-*/bin; do [ -d "$d" ] && JDK="$d" && break; done
fi
OUT="$ROOT/logs/v220-updater-compat"
rm -rf "$OUT"; mkdir -p "$OUT"
PASS=0; FAIL=0
ok() { PASS=$((PASS + 1)); echo "ok   - $1"; }
bad() { FAIL=$((FAIL + 1)); echo "FAIL - $1 :: $2"; }
check() { if [ "$2" = "$1" ]; then ok "$3"; else bad "$3" "expected [$1] got [$2]"; fi; }
contains() { if [[ "$1" == *"$2"* ]]; then ok "$3"; else bad "$3" "missing [$2]"; fi; }
absent() { if [[ "$1" == *"$2"* ]]; then bad "$3" "unexpected [$2]"; else ok "$3"; fi; }

# --- 1. the frozen v2.2.0 snapshots are byte-identical to the published v2.2.0 tag --------------
V220="$ROOT/tests/host/v220"
sha_of() { sha256sum "$1" | cut -d' ' -f1; }
pin() { # file sha256 label
  local got; got="$(sha_of "$ROOT/$1")"
  if [ "$got" = "$2" ]; then ok "frozen v2.2.0 snapshot unchanged: $3"; else bad "frozen v2.2.0 snapshot unchanged: $3" "sha256 $got != $2"; fi
}
pin tests/host/v220/updater/src/main.rs 1015f3a256f2e9fbf8ea7b1da4da608c44955598ae42819e43adc6d0e6be2a5f "z0-updater main.rs (frozen v2.2.0 snapshot)"
pin tests/host/v220/updater/Cargo.toml bee2579ae22d713b95fabaf6ebaf2f96d058c18b1da5977b3c3a89b4d13c8620 "z0-updater Cargo.toml (frozen v2.2.0 snapshot)"
pin tests/host/v220/updater/Cargo.lock fb10565f0ac4892377d6fb3ac990cdbd72ad0bcf8922d0ccdd5ba23cb8a4f0c7 "z0-updater Cargo.lock (frozen v2.2.0 snapshot)"
pin tests/host/v220/AppUpdate.java d621bc97ca4beb9b83796877771a4ad355ec5da24bf93ee3175d9297c395a05c "AppUpdate.java (frozen v2.2.0 snapshot)"
pin tests/host/v220/AppUpdateManager.java 744c0e8d0a35195cb09f07b263ebb2c643132c80fb7843eae8bdda644d8b18ea "AppUpdateManager.java (frozen v2.2.0 snapshot)"
if [ -f "$ROOT/dist/apk/z0node-release.apk" ]; then APK="$ROOT/dist/apk/z0node-release.apk"; elif [ -f "$ROOT/dist/apk/z0node.apk" ]; then APK="$ROOT/dist/apk/z0node.apk"; else APK=""; fi
APK_SIZE=60300000
if [ -n "$APK" ]; then APK_SIZE="$(stat -c %s "$APK" 2>/dev/null || wc -c < "$APK")"; fi

# --- 2. build the v2.2.0 updater from the frozen snapshots and the mock API ---------------------
if ! command -v cargo >/dev/null 2>&1 && [ -d "$HOME/.cargo/bin" ]; then PATH="$HOME/.cargo/bin:$PATH"; export PATH; fi
UPD="$OUT/z0-updater-v220"
TARGET="$OUT/cargo-target"
if ! ( cd "$V220/updater" && cargo build --quiet --locked --release --offline --target-dir "$(W "$TARGET")" 2>/dev/null ); then
  ( cd "$V220/updater" && cargo build --quiet --locked --release --target-dir "$(W "$TARGET")" 2>&1 | tail -3 )
fi
BUILT="$TARGET/release/z0-updater.exe"
[ -f "$BUILT" ] || BUILT="$TARGET/release/z0-updater"
if [ -f "$BUILT" ]; then cp "$BUILT" "$UPD"; ok "v2.2.0 updater built from the frozen v2.2.0 snapshot sources"; else bad "v2.2.0 updater built" "no binary at $BUILT"; fi
MOCK="$OUT/update_mock_server"
rustc --edition 2021 -O "$ROOT/tests/ui/update_mock_server.rs" -o "$MOCK" 2>"$OUT/mock-build.log" && ok "mock releases API built" || bad "mock releases API built" "$(tail -1 "$OUT/mock-build.log")"

# Realistic v3.0.0 GitHub metadata: five assets (one production APK, .sha256, source zip,
# .zip.sha256, SHA256SUMS) plus a newer draft that must be ignored and the old v2.2.0 release.
RELEASES="$OUT/releases.json"
cat > "$RELEASES" <<EOF
[
 {"tag_name":"v3.0.1","name":"Gabara Z0 Android v3.0.1 (draft)","draft":true,"prerelease":false,"published_at":"2026-12-31T00:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v3.0.1","body":"draft","assets":[{"name":"GabaraZ0Node-v3.0.1-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.1/GabaraZ0Node-v3.0.1-release.apk","size":60000000}]},
 {"tag_name":"v3.0.0","name":"Gabara Z0 Android v3.0.0","draft":false,"prerelease":false,"published_at":"2026-12-30T10:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v3.0.0","body":"Z0 core v3.0.0 update.\n\nFirst start replays the stored chain once.","assets":[
   {"name":"GabaraZ0Node-v3.0.0-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.0/GabaraZ0Node-v3.0.0-release.apk","size":$APK_SIZE},
   {"name":"GabaraZ0Node-v3.0.0-release.apk.sha256","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.0/GabaraZ0Node-v3.0.0-release.apk.sha256","size":98},
   {"name":"GabaraZ0Node-v3.0.0-source.zip","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.0/GabaraZ0Node-v3.0.0-source.zip","size":47000000},
   {"name":"GabaraZ0Node-v3.0.0-source.zip.sha256","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.0/GabaraZ0Node-v3.0.0-source.zip.sha256","size":97},
   {"name":"SHA256SUMS","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.0/SHA256SUMS","size":195}
 ]},
 {"tag_name":"v2.2.0","name":"Gabara Z0 Android v2.2.0","draft":false,"prerelease":false,"published_at":"2026-12-30T04:54:55Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v2.2.0","body":"old","assets":[{"name":"GabaraZ0Node-v2.2.0-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v2.2.0/GabaraZ0Node-v2.2.0-release.apk","size":57732018}]}
]
EOF
PORT=18131
"$MOCK" "$PORT" "$(W "$RELEASES")" "$(W "$OUT/requests.log")" >"$OUT/mock.log" 2>&1 &
MPID=$!
trap 'kill $MPID 2>/dev/null; command -v taskkill >/dev/null 2>&1 && taskkill //F //PID $MPID >/dev/null 2>&1' EXIT
for i in $(seq 1 20); do curl -s -o /dev/null -m 2 "http://127.0.0.1:$PORT/ping" && break; sleep 0.2; done

run_app() { # current version-file-content report
  Z0_UPDATER_API_BASE="http://127.0.0.1:$PORT" "$UPD" --app --out "$(W "$OUT/report.json")" --source gabara88/gabara-z0-android --current "$1" >"$OUT/updater-stdout.txt" 2>&1
  tr -d " \n\r\t" < "$OUT/report.json"
}

# --- 3. version selection and asset selection with the v2.2.0 updater -------------------------
R="$(run_app '2.2.0 (29)')"
contains "$R" '"ok":true' "v2.2.0 updater: check ok"
contains "$R" '"latest":"3.0.0"' "v2.2.0 updater: newest published release is 3.0.0 (draft v3.0.1 ignored)"
contains "$R" '"tag":"v3.0.0"' "v2.2.0 updater: tag v3.0.0 selected"
contains "$R" '"update_available":true' "v2.2.0 updater: update offered to a 2.2.0 installation"
contains "$R" '"prerelease":false' "v2.2.0 updater: standard (non-prerelease) release"
contains "$R" '"name":"GabaraZ0Node-v3.0.0-release.apk"' "v2.2.0 updater: the one production APK asset selected"
contains "$R" '"url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.0/GabaraZ0Node-v3.0.0-release.apk"' "v2.2.0 updater: APK download URL"
contains "$R" "\"size\":$APK_SIZE" "v2.2.0 updater: APK size $APK_SIZE"
contains "$R" '"name":"GabaraZ0Node-v3.0.0-release.apk.sha256"' "v2.2.0 updater: the APK .sha256 sidecar selected as checksum"
contains "$R" '"url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.0/GabaraZ0Node-v3.0.0-release.apk.sha256"' "v2.2.0 updater: checksum download URL"
absent "$R" 'v3.0.1' "v2.2.0 updater: draft release not exposed"
contains "$R" '"apk":{"name":"GabaraZ0Node-v3.0.0-release.apk"' "v2.2.0 updater: the apk field names the release APK, not the source archive"
contains "$(cat "$OUT/requests.log" 2>/dev/null)" 'GET /repos/gabara88/gabara-z0-android/releases' "v2.2.0 updater: queried the releases API for the project repository"
R="$(run_app '2.2.0-rc11 (28)')"
contains "$R" '"update_available":true' "v2.2.0 updater: a pre-release RC installation is offered the update"
R="$(run_app '3.0.0 (30)')"
contains "$R" '"latest":"3.0.0"' "v2.2.0 updater: current 3.0.0 sees latest 3.0.0"
contains "$R" '"update_available":false' "v2.2.0 updater: no update offered to a 3.0.0 installation (no downgrade)"

# --- 4. the v2.2.0 AppUpdate download rules against v3.0.0 checksum assets --------------------
JAVAC="$(fx "$JDK/javac")"; JAVA="$(fx "$JDK/java")"
if [ -d "$JDK" ] && [ -x "$JAVAC" ]; then
  mkdir -p "$OUT/java/com/gabara/z0node"
  cp "$V220/AppUpdate.java" "$OUT/java/com/gabara/z0node/AppUpdate.java"
  cat > "$OUT/java/com/gabara/z0node/V220CompatTest.java" <<'JAVA'
package com.gabara.z0node;

import java.util.Arrays;

public class V220CompatTest {
    static int pass = 0, fail = 0;
    static void check(String n, boolean ok) { if (ok) { pass++; System.out.println("ok   - " + n); } else { fail++; System.out.println("FAIL - " + n); } }
    static void eq(String n, Object w, Object g) { check(n + ( (w == null ? g == null : w.equals(g)) ? "" : " (want " + w + ", got " + g + ")"), w == null ? g == null : w.equals(g)); }

    public static void main(String[] args) {
        final String H = "8d9645b83095eff120b0cc6392bc7b2d8bebb1d613108695153ec8b7de33ee3f";
        final String S = "6698e92ee38177350ad0e9f1a0916f358158b425d8744d9813b18e4ed1ad23a7";
        final String APK = "GabaraZ0Node-v3.0.0-release.apk";
        final String ZIP = "GabaraZ0Node-v3.0.0-source.zip";
        eq("v2.2.0 AppUpdate: bare-hash .sha256 sidecar format parsed", H, AppUpdate.parseChecksum(H + "\n", APK));
        eq("v2.2.0 AppUpdate: named sidecar line parsed", H, AppUpdate.parseChecksum(H + "  " + APK + "\n", APK));
        String sums = H + "  " + APK + "\n" + S + "  " + ZIP + "\n";
        eq("v2.2.0 AppUpdate: SHA256SUMS picks the APK hash", H, AppUpdate.parseChecksum(sums, APK));
        eq("v2.2.0 AppUpdate: SHA256SUMS picks the source zip hash", S, AppUpdate.parseChecksum(sums, ZIP));
        eq("v2.2.0 AppUpdate: sidecar for another file is refused", null, AppUpdate.parseChecksum(H + "  other.apk\n", APK));
        eq("v2.2.0 AppUpdate: multi-entry list without the APK is refused", null, AppUpdate.parseChecksum(S + "  " + ZIP + "\n", APK));
        eq("v2.2.0 AppUpdate: the APK file name itself is kept", APK, AppUpdate.safeApkName(APK));
        eq("v2.2.0 AppUpdate: a non-apk file name falls back to update.apk", "update.apk", AppUpdate.safeApkName("GabaraZ0Node-v3.0.0-release.apk.sha256"));
        eq("v2.2.0 AppUpdate: safe APK name strips paths", APK, AppUpdate.safeApkName("../../" + APK));
        check("v2.2.0 AppUpdate: GitHub release download URL allowed", AppUpdate.isAllowedUpdateUrl("https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.0/" + APK));
        check("v2.2.0 AppUpdate: GitHub uploads host allowed", AppUpdate.isAllowedUpdateUrl("https://release-assets.githubusercontent.com/github-production-release-asset/x"));
        check("v2.2.0 AppUpdate: plain http refused", !AppUpdate.isAllowedUpdateUrl("http://github.com/gabara88/gabara-z0-android/releases/download/v3.0.0/" + APK));
        check("v2.2.0 AppUpdate: other host refused", !AppUpdate.isAllowedUpdateUrl("https://evil.example/gabara-z0-android/" + APK));
        check("v2.2.0 AppUpdate: userinfo refused", !AppUpdate.isAllowedUpdateUrl("https://user@github.com/gabara88/x/" + APK));
        check("v2.2.0 AppUpdate: custom port refused", !AppUpdate.isAllowedUpdateUrl("https://github.com:8443/gabara88/x/" + APK));
        eq("v2.2.0 AppUpdate: 250 MiB APK cap", 250L * 1024L * 1024L, AppUpdate.MAX_APK_BYTES);
        check("v2.2.0 AppUpdate: versionCode 30 is newer than 29", AppUpdate.isNewerVersionCode(30, 29));
        check("v2.2.0 AppUpdate: versionCode 30 is not newer than 30", !AppUpdate.isNewerVersionCode(30, 30));
        check("v2.2.0 AppUpdate: the v3.0.0 APK size is under the cap", Long.parseLong(args.length > 0 ? args[0] : "0") < AppUpdate.MAX_APK_BYTES);
        check("v2.2.0 AppUpdate: same single signer accepted", AppUpdate.sameCertSet(Arrays.asList("aa", "bb"), Arrays.asList("bb", "aa")));
        check("v2.2.0 AppUpdate: different signer refused", !AppUpdate.sameCertSet(Arrays.asList("aa"), Arrays.asList("bb")));
        System.out.println("v2.2.0 AppUpdate compat: " + pass + " passed, " + fail + " failed");
        if (fail != 0) System.exit(1);
    }
}
JAVA
  "$JAVAC" -encoding UTF-8 -source 8 -target 8 -Xlint:-options -d "$(W "$OUT/java")" "$(W "$OUT/java/com/gabara/z0node/AppUpdate.java")" "$(W "$OUT/java/com/gabara/z0node/V220CompatTest.java")" 2>"$OUT/javac.log" || { bad "v2.2.0 AppUpdate.java compiles" "$(tail -3 "$OUT/javac.log")"; }
  if "$JAVA" -cp "$(W "$OUT/java")" com.gabara.z0node.V220CompatTest "$APK_SIZE" >"$OUT/java-test.txt" 2>&1; then
    while IFS= read -r line; do case "$line" in ok*) PASS=$((PASS+1));; FAIL*) FAIL=$((FAIL+1)); esac; echo "$line"; done < "$OUT/java-test.txt"
  else
    bad "v2.2.0 AppUpdate compat test" "$(tail -3 "$OUT/java-test.txt")"
  fi
else
  bad "JDK available for the v2.2.0 AppUpdate checks" "set Z0_JDK_BIN"
fi

echo "v2.2.0 updater compatibility: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
