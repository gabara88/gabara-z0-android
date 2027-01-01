#!/usr/bin/env bash
# Builds the Gabara Z0 Node Android app (APK) from app/ with the ARM64 binaries in
# dist/android-arm64/ as assets. Run scripts/build_android.sh first.
#
# Output: dist/apk/z0node.apk (+ dist/apk/z0node.apk.sha256). Version/label come from
# app/AndroidManifest.xml (versionName 3.1.0, versionCode 34, application label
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
  for d in "$ROOT"/tools/android/ext/android-*; do
    [ -d "$d" ] && { ls "$d"/aapt2 "$d"/aapt2.exe >/dev/null 2>&1 && BT="$d" && break; }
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
"$JAR" --update --file "$(W "$APP/build/app-unaligned.apk")" -C "$(W "$APP/build/dex")" classes.dex >/dev/null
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
SIGN_ARGS=(sign --ks "$(W "$KS")" --ks-pass "env:Z0_KS_PASS" --key-pass "env:Z0_KEY_PASS" --out "$(W "$OUT/$OUTNAME")")
[ -n "$KS_ALIAS" ] && SIGN_ARGS+=(--ks-key-alias "$KS_ALIAS")
"$JAVA" -jar "$(W "$APKSIGNER_JAR")" "${SIGN_ARGS[@]}" "$(W "$APP/build/app-aligned.apk")"
unset Z0_KS_PASS Z0_KEY_PASS
"$JAVA" -jar "$(W "$APKSIGNER_JAR")" verify --print-certs "$(W "$OUT/$OUTNAME")" | head -4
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
