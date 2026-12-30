#!/usr/bin/env bash
# Isolated host test of the in-app update flow with a simulated newer release.
#
# Runs the real host-built z0-dashboard and the real host-built z0-updater (--app) against a
# temporary base directory (never the tablet, never real app data) and a loopback mock GitHub
# releases API (Z0_UPDATER_API_BASE, which the updater accepts only for http://127.0.0.1: /
# http://localhost:). The simulated release is switched between checks: newest standard release
# v2.2.1 -> update available; equal v2.2.0 and older v2.1.0 -> no update (no downgrade); next
# releases v2.2.2 and v2.3.0 -> update available. The fake wallet, voter key, chain file and
# Storage Saver settings in the isolated base must stay byte-identical. Nothing is downloaded or
# installed and no real network is used.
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

echo
echo "Update simulation: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
