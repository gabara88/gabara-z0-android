#!/usr/bin/env bash
# Builds the Gabara Z0 Node Android app (APK) from app/ with the ARM64 binaries in
# dist/android-arm64/ as assets. Run scripts/build_android.sh first.
#
# Output: dist/apk/z0node.apk (+ dist/apk/z0node.apk.sha256). Version/label come from
# app/AndroidManifest.xml (versionName 3.2.0, versionCode 36, application label
# "Gabara Z0 Node", launcher label "Gabara Z0"). app/res/ holds the adaptive launcher icon
# (black background, turquoise ring, white Gabara G; monochrome layer), the dark AppTheme and
# res/xml/network_security_config.xml (cleartext only to 127.0.0.1/localhost; F092 — the manifest
# must reference it and must not use android:usesCleartextTraffic).
#
# Bundled assets (app/assets/):
#   bin/     9 ARM64 binaries + installed-releases.json   (z0d, z0-voter, z0-dashboard,
#            z0-updater, z0-wallet, z0-wallet-rpc, z0-miner, pa2-prover, sa2-prover)
#   network/ the official mainnet network bundle (genesis.json, payment-suites/, stake-suites/,
#            epoch-roots/). Taken from app/assets/network if present, else copied from
#            $Z0_NETWORK_BUNDLE (a directory with the same layout, e.g. the "network" folder of
#            the official Z0 One release). Needed on a fresh install so z0d can start mainnet.
#
# Needs: JDK 17 (javac, jar, keytool), Android build-tools (aapt2, d8, zipalign, apksigner)
#        and an android.jar (platform 36). Looked up in <repo>/tools/android/ext/* or via:
#   Z0_JDK_BIN          directory holding java/javac/jar/keytool   (default: <repo>/tools/android/ext/jdk-*/bin)
#   Z0_BUILD_TOOLS_DIR  directory holding aapt2/d8/zipalign/apksigner
#   Z0_ANDROID_JAR      path to android.jar
# Reproducible APK: with identical dist/android-arm64 binaries and the same RSA keystore the APK is
# byte-identical on every rebuild, at any time and in any timezone. classes.dex (and every entry
# `jar --update` rewrites) gets a fixed ZIP timestamp from --date (Z0_JAR_DATE, default
# 1980-01-01T00:00:04Z UTC; SOURCE_DATE_EPOCH is honoured inside the jar --date range), signing
# emits v2+v3 only (v1 JAR-signing files are not needed for minSdk 28), and a post-sign guard
# rejects any APK entry whose DOS timestamp is not the canonical date (catches a jar/apksigner
# regression back to wall-clock timestamps). tests/host/check_repro_apk.sh builds twice and compares.
# Signing (NEVER commit a real keystore):
#   default: app/debug.keystore, generated on first use with password "android" (fine for
#            sideloading; every build with a fresh keystore gets a new signing identity)
#   release: Z0_KEYSTORE=/path/to/your.keystore Z0_KS_PASS=... Z0_KEY_PASS=... [Z0_KS_ALIAS=...]
#
# Test-signed (sideload) vs production release build:
#   default        : android:debuggable="true" as in app/AndroidManifest.xml, signed with
#                    Z0_KEYSTORE (the test-signed upgrade key) -> dist/apk/z0node.apk
#   Z0_RELEASE=1   : a non-debuggable manifest is generated (android:debuggable="false") and the
#                    APK is signed with a dedicated release keystore that MUST be supplied
#                    (Z0_KEYSTORE + Z0_KS_PASS + Z0_KEY_PASS; the debug keystore is refused) ->
#                    dist/apk/z0node-release.apk (+ .sha256). A release-signed APK has a new
#                    signing identity: it installs on fresh devices and cannot install over an
#                    app signed with another key (Android refuses; uninstall first = data loss).
#                    Generate a keystore once with keytool -genkeypair (RSA 4096, validity 10000)
#                    and keep it offline; never commit it (see docs/BUILD_GUIDE.md).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP="$ROOT/app"
OUT="$ROOT/dist/apk"
BINS="$ROOT/dist/android-arm64"
W() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }
fx() { if [ -f "$1.exe" ]; then echo "$1.exe"; else echo "$1"; fi; }
JDK="${Z0_JDK_BIN:-}"
if [ -z "$JDK" ]; then
  for d in "$ROOT"/tools/android/ext/jdk-*/bin; do [ -d "$d" ] && JDK="$d" && break; done
fi
if [ -z "$JDK" ] || [ ! -d "$JDK" ]; then
  echo "build_apk.sh: JDK not found (set Z0_JDK_BIN or put JDK 17 under tools/android/ext/jdk-*/bin)" >&2; exit 1
fi
JAVA="$(fx "$JDK/java")"; JAVAC="$(fx "$JDK/javac")"; JAR="$(fx "$JDK/jar")"; KEYTOOL="$(fx "$JDK/keytool")"
for t in "$JAVA" "$JAVAC" "$JAR" "$KEYTOOL"; do [ -f "$t" ] || { echo "build_apk.sh: missing JDK tool $t (Z0_JDK_BIN=$JDK)" >&2; exit 1; }; done
BT="${Z0_BUILD_TOOLS_DIR:-}"
if [ -z "$BT" ]; then
  # Test the files directly: `ls aapt2 aapt2.exe` exits non-zero when either operand is
  # missing, so it never matched a normal single-extension build-tools directory (review fix).
  for d in "$ROOT"/tools/android/ext/android-*; do
    [ -d "$d" ] || continue
    if [ -f "$d/aapt2" ] || [ -f "$d/aapt2.exe" ]; then BT="$d"; break; fi
  done
fi
if [ -z "$BT" ] || [ ! -d "$BT" ]; then
  echo "build_apk.sh: Android build-tools not found (set Z0_BUILD_TOOLS_DIR or put build-tools 37 under tools/android/ext/android-37.0)" >&2; exit 1
fi
AJ="${Z0_ANDROID_JAR:-}"
if [ -z "$AJ" ]; then
  for d in "$ROOT"/tools/android/ext/android-*/android.jar "$ROOT"/tools/android/ext/platform-*/android.jar; do [ -f "$d" ] && AJ="$d" && break; done
fi
if [ -z "$AJ" ] || [ ! -f "$AJ" ]; then
  echo "build_apk.sh: android.jar not found (set Z0_ANDROID_JAR to platform 36 android.jar)" >&2; exit 1
fi
EXE=""
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) EXE=".exe";; esac
AAPT2="$BT/aapt2$EXE"; ZIPALIGN="$BT/zipalign$EXE"; APKSIGNER_JAR="$BT/lib/apksigner.jar"; D8_JAR="$BT/lib/d8.jar"
[ -f "$AAPT2" ] || { echo "build_apk.sh: $AAPT2 not found" >&2; exit 1; }

BUNDLE_BINS="z0d z0-voter z0-dashboard z0-updater z0-wallet z0-wallet-rpc z0-miner pa2-prover sa2-prover"
for b in $BUNDLE_BINS; do
  [ -f "$BINS/$b" ] || { echo "build_apk.sh: $BINS/$b missing — run scripts/build_android.sh first" >&2; exit 1; }
done
# Privacy guard: refuse to package binaries that still carry a personal profile/home path.
# scripts/build_android.sh remaps and strips them; an old/foreign build output fails here.
_pat='[A-Za-z]:[\\/]+[Uu]sers[\\/]|/(home|Users)/[A-Za-z0-9._-]+/|%USERPROFILE%'
_pbad=""
for b in $BUNDLE_BINS; do
  if LC_ALL=C grep -a -q -E "$_pat" "$BINS/$b"; then _pbad="$_pbad $b"; fi
done
if [ -n "$_pbad" ]; then
  echo "build_apk.sh: personal profile/home path strings found in:$_pbad" >&2
  echo "  rebuild the binaries with scripts/build_android.sh (privacy remaps + strip) first." >&2
  exit 1
fi
echo "== privacy guard: bundled binaries contain no personal user-profile/home paths"
# network bundle: app/assets/network, or $Z0_NETWORK_BUNDLE copied in when missing
if [ ! -f "$APP/assets/network/genesis.json" ]; then
  SRC_NET="${Z0_NETWORK_BUNDLE:-}"
  if [ -n "$SRC_NET" ] && [ -f "$SRC_NET/genesis.json" ]; then
    echo "== copying network bundle from $SRC_NET"
    rm -rf "$APP/assets/network"
    mkdir -p "$APP/assets/network"
    cp -R "$SRC_NET"/. "$APP/assets/network/"
  else
    echo "build_apk.sh: network bundle missing (app/assets/network/genesis.json)." >&2
    echo "  Put the official z0 'network' folder (genesis.json, payment-suites/, stake-suites/," >&2
    echo "  epoch-roots/ — shipped in the Z0 One release under bin/network) at app/assets/network," >&2
    echo "  or point Z0_NETWORK_BUNDLE at it." >&2
    exit 1
  fi
fi
for f in genesis.json payment-suites stake-suites epoch-roots; do
  [ -e "$APP/assets/network/$f" ] || { echo "build_apk.sh: app/assets/network/$f missing (incomplete network bundle)" >&2; exit 1; }
done
rm -rf "$APP/assets/bin"
mkdir -p "$APP/assets/bin" "$APP/build" "$APP/gen" "$OUT"
rm -rf "$APP/build"/* "$APP/gen"/*

# bundled binaries + pinned upstream release list + embedded core version + their checksums
# (the v3.0.0 migration stages every file, checks it against bin/SHA256SUMS, then renames it
# into place; a stale file in app/assets/bin would otherwise be packaged).
for b in $BUNDLE_BINS; do cp "$BINS/$b" "$APP/assets/bin/$b"; done
cp "$ROOT/config/installed-releases.json" "$APP/assets/bin/installed-releases.json"
printf '%s\n' "${Z0_CORE_VERSION:-3.0.2 (g634501b)}" > "$APP/assets/bin/core-version.txt"
(cd "$APP/assets/bin" && sha256sum $BUNDLE_BINS installed-releases.json core-version.txt > SHA256SUMS)
# v3.0.0 network manifests: the shipped bundle's checksums (network-manifest.txt) and the 2.2.0
# bundle's checksums (network-legacy.txt, to recognise unmodified legacy app-managed files).
for m in network-manifest.txt network-legacy.txt; do
  [ -f "$APP/assets/$m" ] || { echo "build_apk.sh: app/assets/$m missing" >&2; exit 1; }
done
(cd "$APP/assets/network" && sha256sum -c --quiet ../network-manifest.txt) || { echo "build_apk.sh: app/assets/network does not match network-manifest.txt" >&2; exit 1; }
n_net=$(cd "$APP/assets/network" && find . -type f | wc -l | tr -d ' ')
n_man=$(grep -c . "$APP/assets/network-manifest.txt" | tr -d ' ')
[ "$n_net" = "$n_man" ] || { echo "build_apk.sh: app/assets/network has $n_net files but the manifest lists $n_man" >&2; exit 1; }
genesis_sha=$(sha256sum "$APP/assets/network/genesis.json" | cut -d' ' -f1)
[ "$genesis_sha" = "95d115908a1cda0940fb70a28b786b5a6bf9014ecbb8621c3ce7471e02ee618c" ] || { echo "build_apk.sh: app/assets/network/genesis.json is not the z0-main genesis ($genesis_sha)" >&2; exit 1; }
echo "== network bundle: $n_net files verified against network-manifest.txt (z0-main genesis $genesis_sha)"

cd "$APP"
RELEASE="${Z0_RELEASE:-0}"
MANIFEST="$APP/AndroidManifest.xml"
OUTNAME="z0node.apk"
if [ "$RELEASE" = "1" ]; then
  # non-debuggable manifest for the public release build
  MANIFEST="$APP/build/AndroidManifest.release.xml"
  sed 's/android:debuggable="true"/android:debuggable="false"/' "$APP/AndroidManifest.xml" > "$MANIFEST"
  grep -q 'android:debuggable="false"' "$MANIFEST" || { echo "build_apk.sh: release manifest: could not set android:debuggable=\"false\"" >&2; exit 1; }
  OUTNAME="z0node-release.apk"
  echo "== release build: non-debuggable manifest ($MANIFEST)"
fi
# F092: refuse to build without the loopback-only network security config (and refuse app-wide
# cleartext). Checked on the manifest that will actually be linked (release sed included).
grep -q 'android:networkSecurityConfig="@xml/network_security_config"' "$MANIFEST" || { echo 'build_apk.sh: manifest must reference the loopback-only network security config' >&2; exit 1; }
if grep -q 'android:usesCleartextTraffic="true"' "$MANIFEST"; then echo 'build_apk.sh: manifest must not set android:usesCleartextTraffic="true" (use the network security config)' >&2; exit 1; fi
[ -f "$APP/res/xml/network_security_config.xml" ] || { echo 'build_apk.sh: app/res/xml/network_security_config.xml is missing' >&2; exit 1; }
RES_ARGS=()
if [ -d "$APP/res" ]; then
  echo "== aapt2 compile (resources: launcher icon, theme)"
  "$AAPT2" compile --dir "$(W "$APP/res")" -o "$(W "$APP/build/res.zip")"
  RES_ARGS=("$(W "$APP/build/res.zip")")
fi
echo "== aapt2 link"
"$AAPT2" link -o "$(W "$APP/build/base_raw.apk")" -I "$(W "$AJ")" --manifest "$(W "$MANIFEST")" -A "$(W "$APP/assets")" --java "$(W "$APP/gen")" ${RES_ARGS[@]+"${RES_ARGS[@]}"}
# aapt2 on Windows writes asset entry names with backslashes -> normalize to '/' for Android
"$JAVA" "$(W "$ROOT/scripts/ZipFix.java")" "$(W "$APP/build/base_raw.apk")" "$(W "$APP/build/base.apk")"
# QR-scanning library: ZXing core 3.5.3 (Apache-2.0, pure Java, no runtime deps), pinned in
# app/libs/ with its checksums in app/libs/SHA256SUMS.
ZXING="$APP/libs/zxing-core-3.5.3.jar"
[ -f "$ZXING" ] || { echo "build_apk.sh: $ZXING missing (ZXing core 3.5.3, see app/libs/SHA256SUMS)" >&2; exit 1; }
echo "== javac"
find src gen -name "*.java" > build/sources.txt
SEP=":"; [ -n "$EXE" ] && SEP=";"   # Windows javac wants ';', Linux/macOS ':'
"$JAVAC" -encoding UTF-8 -source 8 -target 8 -Xlint:-options -classpath "$(W "$AJ")$SEP$(W "$ZXING")" -d "$(W "$APP/build/classes")" @"$(W "$APP/build/sources.txt")"
echo "== d8"
mkdir -p build/dex
CLASSES=$(find build/classes -name "*.class" | sed "s|^|$(W "$APP")/|" | tr '\n' ' ')
"$JAVA" -cp "$(W "$D8_JAR")" com.android.tools.r8.D8 --release --lib "$(W "$AJ")" --min-api 28 --output "$(W "$APP/build/dex")" $CLASSES "$(W "$ZXING")"
cp build/base.apk build/app-unaligned.apk
# Deterministic ZIP timestamp: `jar --update` stamps classes.dex with the d8 output's mtime (the
# build wall-clock time) and, when --date is given, rewrites every existing entry with that same
# timestamp. That timestamp ends up in the signed entries and in the v2/v3 digest, so without
# --date every rebuild produced a different APK. jar --date (JDK 17.0.21+) is TZ-independent when
# given a UTC timestamp; its valid range is 1980-01-01T00:00:02Z .. 2099-12-31T23:59:59Z (DOS 2 s
# resolution). Z0_JAR_DATE overrides the default; SOURCE_DATE_EPOCH (Unix seconds) is honoured when
# it falls inside the range.
JAR_DATE="${Z0_JAR_DATE:-1980-01-01T00:00:04Z}"
if [ -n "${SOURCE_DATE_EPOCH:-}" ]; then
  case "$SOURCE_DATE_EPOCH" in
    ''|*[!0-9]*) echo "build_apk.sh: ignoring non-numeric SOURCE_DATE_EPOCH (not a Unix timestamp)" >&2 ;;
    *)
      _jdate=$(date -u -d "@$SOURCE_DATE_EPOCH" +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || true)
      case "$_jdate" in
        [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9]Z)
          if [ "$_jdate" \> "1980-01-01T00:00:01Z" ] && [ "$_jdate" \< "2100-01-01T00:00:00Z" ]; then
            JAR_DATE="$_jdate"
          else
            echo "build_apk.sh: SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH is outside the jar --date range; using $JAR_DATE" >&2
          fi ;;
        *) echo "build_apk.sh: could not convert SOURCE_DATE_EPOCH=$SOURCE_DATE_EPOCH (needs GNU date -d); using $JAR_DATE" >&2 ;;
      esac ;;
  esac
fi
case "$JAR_DATE" in
  [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]T[0-9][0-9]:[0-9][0-9]:[0-9][0-9]Z) ;;
  *) echo "build_apk.sh: bad Z0_JAR_DATE '$JAR_DATE' (expected YYYY-MM-DDTHH:MM:SSZ, e.g. 1980-01-01T00:00:04Z)" >&2; exit 1 ;;
esac
echo "== classes.dex ZIP timestamp: $JAR_DATE (jar --date, UTC; deterministic)"
"$JAR" --update --date="$JAR_DATE" --file "$(W "$APP/build/app-unaligned.apk")" -C "$(W "$APP/build/dex")" classes.dex >/dev/null
echo "== zipalign"
"$ZIPALIGN" -f -p 4 "$(W "$APP/build/app-unaligned.apk")" "$(W "$APP/build/app-aligned.apk")"
# signing
KS="${Z0_KEYSTORE:-$APP/debug.keystore}"; KS_PASS="${Z0_KS_PASS:-android}"; KEY_PASS="${Z0_KEY_PASS:-android}"; KS_ALIAS="${Z0_KS_ALIAS:-}"
if [ "$RELEASE" = "1" ]; then
  # A public release build needs a dedicated release keystore: never the debug key.
  [ -n "${Z0_KEYSTORE:-}" ] || { echo "build_apk.sh: Z0_RELEASE=1 needs Z0_KEYSTORE=<release.keystore> Z0_KS_PASS=... Z0_KEY_PASS=... (see docs/BUILD_GUIDE.md)" >&2; exit 1; }
  [ -f "$Z0_KEYSTORE" ] || { echo "Z0_KEYSTORE=$Z0_KEYSTORE not found" >&2; exit 1; }
  [ "${Z0_KS_PASS:-}" != "" ] && [ "${Z0_KS_PASS:-}" != "android" ] || { echo "build_apk.sh: Z0_RELEASE=1 needs a real Z0_KS_PASS (not the debug password)" >&2; exit 1; }
  [ "${Z0_KEY_PASS:-}" != "" ] && [ "${Z0_KEY_PASS:-}" != "android" ] || { echo "build_apk.sh: Z0_RELEASE=1 needs a real Z0_KEY_PASS (not the debug password)" >&2; exit 1; }
  case "$(W "$Z0_KEYSTORE")" in *debug.keystore*) echo "build_apk.sh: Z0_RELEASE=1 refuses app/debug.keystore" >&2; exit 1;; esac
  echo "== release signing with $Z0_KEYSTORE (non-debuggable build; different signing identity than the test-signed/sideload build)"
elif [ -n "${Z0_KEYSTORE:-}" ]; then
  [ -f "$Z0_KEYSTORE" ] || { echo "Z0_KEYSTORE=$Z0_KEYSTORE not found" >&2; exit 1; }
elif [ ! -f "$KS" ]; then
  echo "== keytool (new debug keystore, password 'android'; do not use for release)"
  "$KEYTOOL" -genkeypair -keystore "$(W "$KS")" -alias z0 -keyalg RSA -keysize 2048 -validity 10000 \
    -storepass "$KS_PASS" -keypass "$KEY_PASS" -dname "CN=Gabara Z0 Node, O=Gabara, C=AU" >/dev/null 2>&1
fi
[ -n "$KS_ALIAS" ] || { [ "$KS" = "$APP/debug.keystore" ] && KS_ALIAS="z0"; }
echo "== apksigner"
# Pass the passwords through environment variables (apksigner env: spec) instead of the command
# line, so they do not appear in the process list or shell history.
export Z0_KS_PASS="$KS_PASS" Z0_KEY_PASS="$KEY_PASS"
# minSdk is 28: Android 9+ verifies v2/v3 signatures, so v1 (JAR) signing is switched off and no
# META-INF/* signature files are generated (apksigner would stamp them with the newest entry's
# timestamp). RSA PKCS#1 v1.5 signatures are deterministic, so the same entries + key give the same
# signing block; apksigner verify reports v3 true and the same signer certificate as before.
SIGN_ARGS=(sign --v1-signing-enabled false --v2-signing-enabled true --v3-signing-enabled true --min-sdk-version 28 --ks "$(W "$KS")" --ks-pass "env:Z0_KS_PASS" --key-pass "env:Z0_KEY_PASS" --out "$(W "$OUT/$OUTNAME")")
[ -n "$KS_ALIAS" ] && SIGN_ARGS+=(--ks-key-alias "$KS_ALIAS")
"$JAVA" -jar "$(W "$APKSIGNER_JAR")" "${SIGN_ARGS[@]}" "$(W "$APP/build/app-aligned.apk")"
unset Z0_KS_PASS Z0_KEY_PASS
"$JAVA" -jar "$(W "$APKSIGNER_JAR")" verify --print-certs "$(W "$OUT/$OUTNAME")" | head -4
# Post-sign ZIP timestamp guard (reproducibility): fail the build if ANY entry of the signed APK
# carries a DOS date other than the canonical JAR_DATE date, or a time later than JAR_DATE — this
# catches a jar/apksigner regression that reintroduces wall-clock timestamps (which would also
# make the APK differ on every rebuild). apksigner copies entry timestamps verbatim, so checking
# the final APK covers classes.dex, the aapt2 entries and (if v1 were ever re-enabled) META-INF.
# `unzip -Z -T -l` prints each entry's raw DOS timestamp as yyyymmdd.hhmmss straight from the ZIP
# headers (Info-ZIP unzip ships with Git Bash and is present on the Linux build hosts).
command -v unzip >/dev/null 2>&1 || { echo "build_apk.sh: unzip (Info-ZIP) is required for the post-sign ZIP timestamp guard" >&2; exit 1; }
DOS_DATE=$(printf '%s' "${JAR_DATE%%T*}" | tr -d '-')
DOS_TIME=$(printf '%s' "${JAR_DATE#*T}" | tr -d ':Z')
ZIP_TS=$(unzip -Z -T -l "$(W "$OUT/$OUTNAME")" 2>/dev/null | awk -v d="$DOS_DATE" -v t="$DOS_TIME" '
  $8 ~ /^[0-9][0-9][0-9][0-9][0-9][0-9][0-9][0-9]\.[0-9][0-9][0-9][0-9][0-9][0-9]$/ {
    n++; split($8, a, ".")
    if (("x" a[1]) != ("x" d) || ("x" a[2]) > ("x" t)) { bad++; if (bad <= 3) why = why " " $9 "=" $8 }
  }
  END { if (n == 0) { print "NOENTRIES"; exit 1 } if (bad > 0) { print "BAD " bad "/" n why; exit 1 } print "OK " n }') || true
case "$ZIP_TS" in
  OK\ [0-9]*) echo "== ZIP timestamp guard: ${ZIP_TS#OK } entries, all at DOS date $DOS_DATE with time <= $DOS_TIME (no wall-clock timestamps)" ;;
  *) echo "build_apk.sh: ZIP timestamp guard failed: ${ZIP_TS:-no entry listing from unzip} (expected every entry at DOS date $DOS_DATE, time <= $DOS_TIME)" >&2; exit 1 ;;
esac
"$AAPT2" dump badging "$(W "$OUT/$OUTNAME")" | head -3
# F117: record the manifest SDK levels of the built APK (minSdkVersion 28 / targetSdkVersion 28,
# decision D3 — the platform android.jar is API 36, the app targets 28 on purpose; see
# docs/ARCHITECTURE.md and docs/COMPATIBILITY_MATRIX.md).
echo "== SDK levels (aapt2 badging):"
"$AAPT2" dump badging "$(W "$OUT/$OUTNAME")" | grep -E '^(minSdkVersion|targetSdkVersion):' || true
# F092: the compiled manifest must carry networkSecurityConfig and no usesCleartextTraffic.
MAN=$("$AAPT2" dump xmltree "$(W "$OUT/$OUTNAME")" --file AndroidManifest.xml)
if ! printf '%s\n' "$MAN" | grep -q 'networkSecurityConfig'; then
  echo 'build_apk.sh: compiled manifest has no networkSecurityConfig — refusing' >&2; exit 1
fi
if printf '%s\n' "$MAN" | grep -q 'usesCleartextTraffic'; then
  echo 'build_apk.sh: compiled manifest still has usesCleartextTraffic — refusing' >&2; exit 1
fi
echo "== manifest verified: networkSecurityConfig present, usesCleartextTraffic absent"
if [ "$RELEASE" = "1" ]; then
  if "$AAPT2" dump badging "$(W "$OUT/$OUTNAME")" | grep -q 'application-debuggable'; then
    echo "build_apk.sh: release APK is marked debuggable — refusing (check the manifest sed step)" >&2; exit 1
  fi
  echo "== release build verified: non-debuggable (application-debuggable absent), signed with a non-debug keystore"
fi
ls -la "$OUT/$OUTNAME"
(cd "$OUT" && rm -f "$OUTNAME.idsig" && sha256sum "$OUTNAME" > "$OUTNAME.sha256" && cat "$OUTNAME.sha256")
