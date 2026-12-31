#!/usr/bin/env bash
# Isolated host test of the in-app update flow with a simulated newer release.
#
# Runs the real host-built z0-dashboard and the real host-built z0-updater (--app) against a
# temporary base directory (never the tablet, never real app data) and a loopback mock GitHub
# releases API (Z0_UPDATER_API_BASE, which the updater accepts only for http://127.0.0.1: /
# http://localhost:). The simulated release is switched between checks: newest standard release
# v2.2.1 -> update available; equal v2.2.0 and older v2.1.0 -> no update (no downgrade); next
# releases v2.2.2 and v2.3.0 -> update available. WP2 C4 (F097/F098), section 4b: the highest
# semantic version wins over list order, a stable installation is not offered a pre-release
# (stable-only selection, prerelease_only flag), a release is classified pre-release when GitHub
# marks it prerelease OR its tag carries a pre-release suffix (prerelease:false with tag
# v4.0.0-rc1, and prerelease:true with stable tag v3.1.0), date-like tags (2026-12-31) are not
# versions and never beat semver, an android-vX.Y.Z tag is understood and drafts are ignored, an
# unparsable release tag gives update_available null + version_error (never a false "up to date"),
# and a missing run/app-version gives update_available null with the release still reported. The
# fake wallet, voter key, chain file and Storage Saver settings in the isolated base must stay
# byte-identical. Nothing is downloaded or installed and no real network is used.
# WP4 F145 (section 6): four concurrent z0-updater --app runs writing the same --out path against
# a slow loopback mock always leave complete, parseable JSON with no temp files; a source change
# made while a check for the old source is in flight leaves the late old-source report stale
# (GET /api/app-update serves report:null) until a fresh check writes a report for the new source.
# Usage: bash tests/ui/update_sim_test.sh   (needs cargo + rustc on PATH)
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT/dashboard"
echo "== cargo build dashboard (host debug)"
cargo build --quiet --locked 2>&1 | tail -5
BIN="$ROOT/dashboard/target/debug/z0-dashboard.exe"
[ -x "$BIN" ] || BIN="$ROOT/dashboard/target/debug/z0-dashboard"
[ -x "$BIN" ] || { echo "FAIL: dashboard binary not built"; exit 1; }
echo "== cargo build updater (host release)"
(cd "$ROOT/dashboard/updater" && cargo build --quiet --locked --release 2>&1 | tail -3)
UPD="$ROOT/dashboard/updater/target/release/z0-updater.exe"
[ -f "$UPD" ] || UPD="$ROOT/dashboard/updater/target/release/z0-updater"
[ -f "$UPD" ] || { echo "FAIL: updater binary not built"; exit 1; }
MOCK="$ROOT/tests/ui/update_mock_server.exe"
rustc --edition 2021 -O "$ROOT/tests/ui/update_mock_server.rs" -o "$MOCK" || { echo "FAIL: mock server build"; exit 1; }
W() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }

BASE="$ROOT/logs/update-sim-$$"
PORT=18126
MOCKPORT=18124
URL="http://127.0.0.1:$PORT"
RELEASES="$BASE/releases.json"
REQLOG="$BASE/mock-requests.log"
mkdir -p "$BASE/bin" "$BASE/run" "$BASE/data/wallet" "$BASE/data/voter"
cp "$UPD" "$BASE/bin/z0-updater.exe"
cp "$UPD" "$BASE/bin/z0-updater"
chmod +x "$BASE/bin/z0-updater" "$BASE/bin/z0-updater.exe" 2>/dev/null
# Isolated "installation": app version 2.2.0 (29) plus fake wallet/voter/chain/settings files.
printf '2.2.0 (29)\n' > "$BASE/run/app-version"
printf '{"prune_depth":20160,"prune_without_finality":true,"statements_cache_mb":256}\n' > "$BASE/data/z0d.json"
printf '{"fresh":false,"at":1,"version":"2.2.0"}\n' > "$BASE/run/install.json"
printf '{"v":1,"auto":true,"user":"auto"}\n' > "$BASE/run/saver.auto.json"
printf '{"fixture":"isolated update-sim wallet file - not a real wallet"}\n' > "$BASE/data/wallet/z0-wallet.json"
printf 'fixture voter key - not a real key\n' > "$BASE/data/voter/voter.key"
printf 'fixture chain store - not real chain data\n' > "$BASE/data/blocks.z0"

write_release() { # tag name prerelease notes size
  printf '[{"tag_name":"%s","name":"%s","draft":false,"prerelease":%s,"published_at":"2026-12-30T03:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/%s","body":"%s","assets":[{"name":"GabaraZ0Node-%s-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/%s/GabaraZ0Node-%s-release.apk","size":%s},{"name":"GabaraZ0Node-%s-release.apk.sha256","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/%s/GabaraZ0Node-%s-release.apk.sha256","size":103}]}]' \
    "$1" "$2" "$3" "$1" "$4" "$1" "$1" "$1" "$5" "$1" "$1" "$1" > "$RELEASES"
}
write_release v2.2.1 "Gabara Z0 Android v2.2.1" false "Security fixes and setup improvements." 57733000

snap() { (cd "$BASE" && sha256sum data/wallet/z0-wallet.json data/voter/voter.key data/z0d.json data/blocks.z0 run/install.json run/saver.auto.json | sha256sum | cut -d' ' -f1); }
BEFORE="$(snap)"

"$MOCK" "$MOCKPORT" "$(W "$RELEASES")" "$(W "$REQLOG")" >"$BASE/mock.log" 2>&1 &
MPID=$!
Z0_UPDATER_API_BASE="http://127.0.0.1:$MOCKPORT" "$BIN" --base "$(W "$BASE")" --listen "127.0.0.1:$PORT" >"$BASE/server.log" 2>&1 &
PID=$!
trap 'kill $PID $MPID 2>/dev/null; command -v taskkill >/dev/null 2>&1 && { taskkill //F //PID $PID >/dev/null 2>&1; taskkill //F //PID $MPID >/dev/null 2>&1; }; rm -rf "$BASE"' EXIT
for i in $(seq 1 40); do curl -s -o /dev/null -m 2 "$URL/api/status" && break; sleep 0.2; done
for i in $(seq 1 20); do curl -s -o /dev/null -m 2 "http://127.0.0.1:$MOCKPORT/ping" && break; sleep 0.2; done

for i in $(seq 1 40); do TOKEN="$(tr -d '\r\n' < "$BASE/run/dashboard-token" 2>/dev/null)"; [ -n "$TOKEN" ] && break; sleep 0.2; done
PASS=0; FAIL=0
ok() { PASS=$((PASS+1)); echo "ok   - $1"; }
bad() { FAIL=$((FAIL+1)); echo "FAIL - $1 :: $2"; }
check() { if [ "$2" = "$1" ]; then ok "$3"; else bad "$3" "expected [$1] got [$2]"; fi; }
contains() { if [[ "$1" == *"$2"* ]]; then ok "$3"; else bad "$3" "missing [$2]"; fi; }
absent() { if [[ "$1" == *"$2"* ]]; then bad "$3" "unexpected [$2]"; else ok "$3"; fi; }
set_version() { printf '%s\n' "$1" > "$BASE/run/app-version"; }
write_releases() { cat > "$RELEASES"; }
H="$BASE/h"
code=$(curl -s -D "$H" -o /dev/null -w '%{http_code}' --data-urlencode "token=$TOKEN" "$URL/login")
check 303 "$code" "login redirects 303"
SID=$(grep -i '^set-cookie: z0dash=' "$H" | sed 's/.*z0dash=\([^;]*\).*/\1/' | tr -d '\r')
COOKIE="z0dash=$SID"
curl -s -H "Cookie: $COOKIE" "$URL/" -o "$BASE/app.html"
CSRF=$(grep -o 'name="csrf" content="[^"]*"' "$BASE/app.html" | sed 's/.*content="\([^"]*\)".*/\1/')
if [ ${#CSRF} -ge 16 ]; then ok "csrf token extracted"; else bad "csrf token" "$CSRF"; fi
app_get() { curl -s -H "Cookie: $COOKIE" "$URL/api/app-update" -o "$BASE/state.json"; cat "$BASE/state.json"; }
app_check() {
  local rc
  rc=$(curl -s -m 45 -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{}' -o "$BASE/check.json" -w '%{http_code}' "$URL/api/app-update/check")
  check 200 "$rc" "$1"
  S="$(cat "$BASE/check.json")"
}

# 1. Fresh isolated installation: default repository configured, nothing checked yet.
S="$(app_get)"
contains "$S" '"configured":true,"source":"gabara88/gabara-z0-android"' "fresh isolated installation defaults to gabara88/gabara-z0-android"
contains "$S" '"auto":true' "automatic update checks are enabled by default"
contains "$S" '"report":null' "no update report before the first check"

# 2. Simulated newer standard release v2.2.1: offered with version, notes, size and package.
app_check "Check for Updates runs the bundled updater against the mock release API"
contains "$S" '"configured":true' "update check reports configured"
contains "$S" '"source":"gabara88/gabara-z0-android"' "report carries the default source"
contains "$S" '"current":"2.2.0"' "report carries the installed version 2.2.0"
contains "$S" '"latest":"2.2.1"' "newer release v2.2.1 is offered"
contains "$S" '"tag":"v2.2.1"' "release tag v2.2.1 reported"
contains "$S" '"update_available":true' "update_available is true for v2.2.1"
contains "$S" '"name":"Gabara Z0 Android v2.2.1"' "release name shown"
contains "$S" '"notes":"Security fixes and setup improvements."' "release notes shown"
contains "$S" '"prerelease":false' "standard release is not marked pre-release"
contains "$S" '"apk":{"name":"GabaraZ0Node-v2.2.1-release.apk"' "update package asset picked"
contains "$S" '"size":57733000' "download size available for display"
contains "$S" '"checksum":{"name":"GabaraZ0Node-v2.2.1-release.apk.sha256"' "checksum sidecar asset picked"
contains "$(cat "$BASE/run/app-updates.json" 2>/dev/null)" '"latest": "2.2.1"' "updater report written to run/app-updates.json"
contains "$(cat "$REQLOG" 2>/dev/null)" 'GET /repos/gabara88/gabara-z0-android/releases?per_page=30' "the updater queried the mock API for the default repository"
check "$BEFORE" "$(snap)" "isolated installation data unchanged after the update check"

# 3. Equal version and older release: never offered (no downgrade / no reinstall).
write_release v2.2.0 "Gabara Z0 Android v2.2.0" false "Current release notes." 57732018
app_check "check with latest release equal to the installed v2.2.0"
contains "$S" '"latest":"2.2.0"' "equal release v2.2.0 reported as latest"
contains "$S" '"update_available":false' "equal version is not offered as an update"
write_release v2.1.0 "Gabara Z0 Android v2.1.0" false "Older release notes." 57000000
app_check "check with an older release v2.1.0"
contains "$S" '"latest":"2.1.0"' "older release reported as latest"
contains "$S" '"update_available":false' "older release is not offered (no downgrade)"

# 4. Next standard releases on the progression 2.2.0 -> 2.2.2 -> 2.3.0.
write_release v2.2.2 "Gabara Z0 Android v2.2.2" false "Patch release notes." 57734000
app_check "check with v2.2.2"
contains "$S" '"latest":"2.2.2"' "v2.2.2 is offered"
contains "$S" '"update_available":true' "update_available is true for v2.2.2"
contains "$S" '"name":"GabaraZ0Node-v2.2.2-release.apk"' "v2.2.2 package asset picked"
write_release v2.3.0 "Gabara Z0 Android v2.3.0" false "Minor release notes." 58000000
app_check "check with v2.3.0"
contains "$S" '"latest":"2.3.0"' "v2.3.0 is offered"
contains "$S" '"update_available":true' "update_available is true for v2.3.0"
contains "$S" '"size":58000000' "v2.3.0 download size available"
check "$BEFORE" "$(snap)" "isolated installation data unchanged after all checks"

# 4b. WP2 C4 (F097/F098): highest version, stable-only offers, android- tags, comparison failures.
write_releases <<'EOF'
[{"tag_name":"v3.0.2","name":"Gabara Z0 Android v3.0.2","draft":false,"prerelease":false,"published_at":"2026-12-31T08:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v3.0.2","body":"v3.0.2 notes","assets":[{"name":"GabaraZ0Node-v3.0.2-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.2/GabaraZ0Node-v3.0.2-release.apk","size":48000000}]},
 {"tag_name":"v3.0.3","name":"Gabara Z0 Android v3.0.3","draft":false,"prerelease":false,"published_at":"2026-12-30T21:40:20Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v3.0.3","body":"v3.0.3 notes","assets":[{"name":"GabaraZ0Node-v3.0.3-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.3/GabaraZ0Node-v3.0.3-release.apk","size":48575105}]}]
EOF
set_version '3.0.1 (31)'
app_check "highest semantic version wins over list order (v3.0.2 listed first, v3.0.3 is higher)"
contains "$S" '"latest":"3.0.3"' "highest version v3.0.3 selected, not the first-listed v3.0.2"
contains "$S" '"tag":"v3.0.3"' "tag v3.0.3 reported"
contains "$S" '"update_available":true' "update_available is true for installed 3.0.1"
set_version '3.0.3 (33)'
app_check "installed 3.0.3 with the same release list"
contains "$S" '"update_available":false' "installed 3.0.3 is not offered an update"

write_releases <<'EOF'
[{"tag_name":"v4.0.0-rc1","name":"Gabara Z0 Android v4.0.0-rc1","draft":false,"prerelease":true,"published_at":"2026-12-31T09:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v4.0.0-rc1","body":"rc1 notes","assets":[{"name":"GabaraZ0Node-v4.0.0-rc1-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v4.0.0-rc1/GabaraZ0Node-v4.0.0-rc1-release.apk","size":49000000}]},
 {"tag_name":"v3.0.3","name":"Gabara Z0 Android v3.0.3","draft":false,"prerelease":false,"published_at":"2026-12-30T21:40:20Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v3.0.3","body":"v3.0.3 notes","assets":[{"name":"GabaraZ0Node-v3.0.3-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v3.0.3/GabaraZ0Node-v3.0.3-release.apk","size":48575105}]}]
EOF
set_version '3.0.3 (33)'
app_check "stable installation with a newer pre-release and a stable release both published"
contains "$S" '"latest":"3.0.3"' "stable installation selects stable v3.0.3, not pre-release v4.0.0-rc1"
contains "$S" '"update_available":false' "no update offered from the stable-only selection"

write_releases <<'EOF'
[{"tag_name":"v4.0.0-rc1","name":"Gabara Z0 Android v4.0.0-rc1","draft":false,"prerelease":true,"published_at":"2026-12-31T09:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v4.0.0-rc1","body":"rc1 notes","assets":[{"name":"GabaraZ0Node-v4.0.0-rc1-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v4.0.0-rc1/GabaraZ0Node-v4.0.0-rc1-release.apk","size":49000000}]}]
EOF
set_version '3.0.3 (33)'
app_check "only a newer pre-release is published"
contains "$S" '"latest":"4.0.0-rc1"' "pre-release 4.0.0-rc1 reported as latest"
contains "$S" '"update_available":false' "pre-release is not offered as an update to a stable installation"
contains "$S" '"prerelease_only":true' "report flags prerelease_only"

write_releases <<'EOF'
[{"tag_name":"android-v3.1.0","name":"Gabara Z0 Android v3.1.0","draft":false,"prerelease":false,"published_at":"2026-12-31T00:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/android-v3.1.0","body":"android tag notes","assets":[{"name":"GabaraZ0Node-v3.1.0-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/android-v3.1.0/GabaraZ0Node-v3.1.0-release.apk","size":48600000}]},
 {"tag_name":"v9.0.0","name":"Gabara Z0 Android v9.0.0 (draft)","draft":true,"prerelease":false,"published_at":"2026-12-31T10:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v9.0.0","body":"draft","assets":[{"name":"GabaraZ0Node-v9.0.0-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v9.0.0/GabaraZ0Node-v9.0.0-release.apk","size":49000000}]}]
EOF
set_version '3.0.3 (33)'
app_check "android-v prefixed release tag with a newer draft release"
contains "$S" '"latest":"3.1.0"' "android-v3.1.0 tag understood as version 3.1.0"
contains "$S" '"tag":"android-v3.1.0"' "original tag android-v3.1.0 reported"
contains "$S" '"update_available":true' "update offered for android-v3.1.0"
absent "$S" '9.0.0' "draft release v9.0.0 ignored"

write_releases <<'EOF'
[{"tag_name":"nightly-2026-12-31","name":"Nightly build","draft":false,"prerelease":false,"published_at":"2026-12-31T10:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/nightly-2026-12-31","body":"nightly","assets":[]}]
EOF
set_version '3.0.3 (33)'
app_check "only an unparsable release tag is published"
contains "$S" '"update_available":null' "unparsable release tag makes the comparison unknown (update_available null)"
contains "$S" "release tag 'nightly-2026-12-31' could not be read as a version" "report explains that the release tag could not be read"
contains "$S" '"ignored_tags":["nightly-2026-12-31"]' "unparsable tag listed in ignored_tags"
contains "$S" '"candidates":0' "no parseable release candidates"
contains "$(cat "$BASE/run/app-updates.json" 2>/dev/null)" '"update_available": null' "run/app-updates.json records update_available null"
contains "$(cat "$BASE/run/app-updates.json" 2>/dev/null)" '"version_error": ' "run/app-updates.json records version_error"

# 4b (C4 review fix 1): a pre-release tag is classified as pre-release even when GitHub's
# prerelease flag is false; a stable tag flagged prerelease on GitHub is withheld as well.
write_releases <<'EOF'
[{"tag_name":"v4.0.0-rc1","name":"Gabara Z0 Android v4.0.0-rc1","draft":false,"prerelease":false,"published_at":"2026-12-31T09:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v4.0.0-rc1","body":"rc1 notes","assets":[{"name":"GabaraZ0Node-v4.0.0-rc1-release.apk","browser_download_url":"https://github.com/gabara88/gabara-z0-android/releases/download/v4.0.0-rc1/GabaraZ0Node-v4.0.0-rc1-release.apk","size":49000000}]}]
EOF
set_version '3.0.3 (33)'
app_check "a pre-release tag whose GitHub prerelease flag is false"
contains "$S" '"latest":"4.0.0-rc1"' "the tag suffix still reports v4.0.0-rc1 as latest"
contains "$S" '"update_available":false' "pre-release tag is not offered to a stable installation even with GitHub prerelease false"
contains "$S" '"prerelease":true' "release.prerelease is true from the tag suffix alone"
contains "$S" '"prerelease_only":true' "report flags prerelease_only from the tag suffix alone"

write_releases <<'EOF'
[{"tag_name":"v3.1.0","name":"Gabara Z0 Android v3.1.0","draft":false,"prerelease":true,"published_at":"2026-12-31T09:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v3.1.0","body":"flagged notes","assets":[]}]
EOF
set_version '3.0.3 (33)'
app_check "a plain stable tag whose GitHub prerelease flag is true"
contains "$S" '"latest":"3.1.0"' "the stable-version tag is still reported as latest"
contains "$S" '"update_available":false' "a release flagged prerelease is not offered to a stable installation"
contains "$S" '"prerelease_only":true' "report flags prerelease_only for a flagged stable tag"

# 4b (C4 review fix 2): date-like tags are not versions, are listed as ignored, and never beat
# semver releases.
write_releases <<'EOF'
[{"tag_name":"2026-12-31","name":"Date tag build","draft":false,"prerelease":false,"published_at":"2026-12-31T12:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/2026-12-31","body":"date","assets":[]},
 {"tag_name":"v3.0.3","name":"Gabara Z0 Android v3.0.3","draft":false,"prerelease":false,"published_at":"2026-12-30T21:40:20Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v3.0.3","body":"v3.0.3 notes","assets":[]}]
EOF
set_version '3.0.2 (31)'
app_check "a date-like release tag alongside a valid semver release"
contains "$S" '"latest":"3.0.3"' "date-like tag does not beat semver v3.0.3"
contains "$S" '"update_available":true' "the valid release v3.0.3 is offered to installed 3.0.2"
contains "$S" '"ignored_tags":["2026-12-31"]' "date-like tag listed in ignored_tags"
contains "$S" '"candidates":1' "only the valid semver release is a candidate"

write_releases <<'EOF'
[{"tag_name":"v3.1.0","name":"Gabara Z0 Android v3.1.0","draft":false,"prerelease":false,"published_at":"2026-12-31T00:00:00Z","html_url":"https://github.com/gabara88/gabara-z0-android/releases/tag/v3.1.0","body":"notes","assets":[]}]
EOF
rm -f "$BASE/run/app-version"
app_check "a valid release with a missing run/app-version"
contains "$S" '"update_available":null' "missing installed version makes the comparison unknown (update_available null)"
contains "$S" '"latest":"3.1.0"' "the release is still reported as latest"
contains "$S" 'installed version could not be read' "report explains that the installed version could not be read"
set_version '2.2.0 (29)'

# 5. Custom repository override is honoured; clearing it disables checks without a request.
write_release v2.2.1 "Gabara Z0 Android v2.2.1" false "Security fixes and setup improvements." 57733000
printf 'example-owner/example-repo\n' > "$BASE/run/app-update-source.txt"
app_check "check with a custom repository saved"
contains "$S" '"source":"example-owner/example-repo"' "custom update source is used"
contains "$S" '"latest":"2.2.1"' "custom-source check still reports the simulated release"
contains "$(cat "$REQLOG" 2>/dev/null)" 'GET /repos/example-owner/example-repo/releases?per_page=30' "updater queried the custom repository"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"source":""}' "$URL/api/app-update/source" -o "$BASE/state.json"
contains "$(cat "$BASE/state.json")" '"configured":false' "clearing the source disables update checks"
BEFORE_REQ="$(grep -c . "$REQLOG" 2>/dev/null || true)"
app_check "check while the source is cleared"
contains "$S" '"configured":false' "cleared source stays disabled"
contains "$S" '"report":null' "no report while the source is cleared"
AFTER_REQ="$(grep -c . "$REQLOG" 2>/dev/null || true)"
check "$BEFORE_REQ" "$AFTER_REQ" "cleared source makes no network request"

# 6. WP4 F145: concurrent updater runs to the same --out path and a source change during an
# in-flight check. A slow second mock (delay 500 ms) makes the updater processes overlap.
RACEPORT=18125
"$MOCK" "$RACEPORT" "$(W "$RELEASES")" "$(W "$BASE/race-mock.log")" 500 >"$BASE/race-mock.out" 2>&1 &
RPID=$!
trap 'kill $PID $MPID $RPID 2>/dev/null; command -v taskkill >/dev/null 2>&1 && { taskkill //F //PID $PID >/dev/null 2>&1; taskkill //F //PID $MPID >/dev/null 2>&1; taskkill //F //PID $RPID >/dev/null 2>&1; }; rm -rf "$BASE"' EXIT
for i in $(seq 1 20); do curl -s -o /dev/null -m 2 "http://127.0.0.1:$RACEPORT/ping" && break; sleep 0.2; done
write_release v2.2.1 "Gabara Z0 Android v2.2.1" false "Security fixes and setup improvements." 57733000
json_ok() { perl -MJSON::PP -0777 -ne 'eval { decode_json($_) }; exit($@ ? 1 : 0)' "$1" 2>/dev/null; }
json_field() { perl -MJSON::PP -0777 -ne 'my $j = decode_json($_); my $v = $j->{'"$2"'}; print(defined($v) ? $v : "null")' "$1" 2>/dev/null; }
RACE="$BASE/run/race-app-updates.json"
race_bad=0; race_rounds=4
for round in $(seq 1 $race_rounds); do
  rm -f "$RACE" "$RACE".tmp*
  rpids=""
  for k in 1 2 3 4; do
    Z0_UPDATER_API_BASE="http://127.0.0.1:$RACEPORT" "$UPD" --app --source gabara88/gabara-z0-android --current "2.2.0 (29)" --out "$(W "$RACE")" >/dev/null 2>&1 &
    rpids="$rpids $!"
  done
  for p in $rpids; do wait "$p" 2>/dev/null; done
  if ! json_ok "$RACE"; then race_bad=$((race_bad + 1)); fi
  if [ "$(json_field "$RACE" latest)" != "2.2.1" ]; then race_bad=$((race_bad + 1)); fi
  if ls "$RACE".tmp* >/dev/null 2>&1; then race_bad=$((race_bad + 1)); fi
done
check 0 "$race_bad" "F145: 4 concurrent updater runs x $race_rounds rounds always leave complete, parseable JSON (latest 2.2.1) with no temp files"
# Source change while a check for the old source is in flight: the late report must not be served.
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"source":"example-owner/example-repo"}' "$URL/api/app-update/source" -o "$BASE/state.json"
contains "$(cat "$BASE/state.json")" '"source":"example-owner/example-repo"' "F145: source switched to the old repository before the in-flight check"
Z0_UPDATER_API_BASE="http://127.0.0.1:$RACEPORT" "$UPD" --app --source-file "$(W "$BASE/run/app-update-source.txt")" --version-file "$(W "$BASE/run/app-version")" --out "$(W "$BASE/run/app-updates.json")" >/dev/null 2>&1 &
UPID=$!
for i in $(seq 1 60); do grep -q 'example-owner/example-repo' "$BASE/race-mock.log" 2>/dev/null && break; sleep 0.05; done
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"source":"gabara88/gabara-z0-android"}' "$URL/api/app-update/source" -o "$BASE/state.json"
wait "$UPID" 2>/dev/null
contains "$(cat "$BASE/run/app-updates.json" 2>/dev/null)" '"source": "example-owner/example-repo"' "F145: the in-flight old-source check finished after the source change and wrote its report"
S="$(app_get)"
contains "$S" '"source":"gabara88/gabara-z0-android"' "F145: the dashboard has the new source"
contains "$S" '"report":null' "F145: the late report of the old source is treated as stale and not served"
app_check "F145: a fresh check for the new source writes a report for it"
contains "$S" '"source":"gabara88/gabara-z0-android"' "F145: the new report carries the new source"
contains "$S" '"latest":"2.2.1"' "F145: the new report is served"
contains "$(cat "$BASE/run/app-updates.json")" '"source": "gabara88/gabara-z0-android"' "F145: the report on disk is for the new source"

echo
echo "Update simulation: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
