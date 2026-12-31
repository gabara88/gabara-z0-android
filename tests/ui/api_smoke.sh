#!/usr/bin/env bash
# Host smoke test of the real z0-dashboard backend (Windows/Linux/macOS host build).
# Exercises the new security controls and endpoints without a tablet, wallet or node:
# session login, CSRF header, Origin check, logout invalidation, legacy bridge cookie,
# history/logs/addressbook endpoints, reauth/consent refusals, /classic CSRF injection.
# Usage: bash tests/ui/api_smoke.sh     (needs cargo on PATH)
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT/dashboard"
echo "== cargo build (host)"
cargo build --quiet --locked 2>&1 | tail -5
BIN="$ROOT/dashboard/target/debug/z0-dashboard.exe"
[ -x "$BIN" ] || BIN="$ROOT/dashboard/target/debug/z0-dashboard"
[ -x "$BIN" ] || { echo "FAIL: dashboard binary not built"; exit 1; }
(cd "$ROOT/dashboard/updater" && cargo build --quiet --locked --release 2>&1 | tail -3)
UPD="$ROOT/dashboard/updater/target/release/z0-updater.exe"
[ -f "$UPD" ] || UPD="$ROOT/dashboard/updater/target/release/z0-updater"
BASE="$ROOT/logs/api-smoke-$$"
mkdir -p "$BASE/bin"
# The dashboard spawns bin/z0-updater(.exe) for "Check for Updates" — put the real host-built
# updater in the temporary base so the spawn/report path is exercised end to end.
if [ -f "$UPD" ]; then cp "$UPD" "$BASE/bin/z0-updater.exe"; cp "$UPD" "$BASE/bin/z0-updater"; chmod +x "$BASE/bin/z0-updater" "$BASE/bin/z0-updater.exe" 2>/dev/null; fi
WBASE="$(cygpath -m "$BASE" 2>/dev/null || echo "$BASE")"
PORT=18123
URL="http://127.0.0.1:$PORT"
"$BIN" --base "$WBASE" --listen "127.0.0.1:$PORT" >"$BASE/server.log" 2>&1 &
PID=$!
trap 'kill $PID 2>/dev/null; command -v taskkill >/dev/null 2>&1 && taskkill //F //PID $PID >/dev/null 2>&1; rm -rf "$BASE"' EXIT
for i in $(seq 1 40); do curl -s -o /dev/null -m 2 "$URL/api/status" && break; sleep 0.2; done
TOKEN="$(tr -d '\r\n' < "$BASE/run/dashboard-token")"
PASS=0; FAIL=0
ok() { PASS=$((PASS+1)); echo "ok   - $1"; }
bad() { FAIL=$((FAIL+1)); echo "FAIL - $1 :: $2"; }
check() { if [ "$2" = "$1" ]; then ok "$3"; else bad "$3" "expected [$1] got [$2]"; fi; }
contains() { if [[ "$1" == *"$2"* ]]; then ok "$3"; else bad "$3" "missing [$2]"; fi; }
# fresh installation token: 256-bit (64 hex chars), never the legacy 32-char value
if [ ${#TOKEN} -eq 64 ] && printf '%s' "$TOKEN" | grep -qE '^[0-9a-f]{64}$'; then ok "fresh installation token is 256-bit (64 hex chars)"; else bad "fresh token length" "${#TOKEN} chars"; fi
H="$BASE/h"; H2="$BASE/h2"; H3="$BASE/h3"; C="$BASE/cookies"

# 1. unauthenticated API refused, page shows login
code=$(curl -s -o "$BASE/out" -w '%{http_code}' "$URL/api/status"); check 401 "$code" "unauthenticated /api/status is 401"
contains "$(cat "$BASE/out")" '"error":"auth"' "unauthenticated error body"
code=$(curl -s -o "$BASE/loginpage" -w '%{http_code}' "$URL/"); check 200 "$code" "login page 200"
contains "$(cat "$BASE/loginpage")" "Sign in" "login page has the form"
if grep -q 'name="csrf"' "$BASE/loginpage"; then bad "login page CSRF meta" "login page should not carry the app CSRF token"; else ok "login page does not expose the app CSRF token"; fi

# 2. wrong token refused
code=$(curl -s -o /dev/null -w '%{http_code}' --data-urlencode "token=deadbeef" "$URL/login"); check 401 "$code" "wrong token login 401"

# 3. login → session cookie (not the raw token)
code=$(curl -s -D "$H" -o /dev/null -w '%{http_code}' --data-urlencode "token=$TOKEN" "$URL/login"); check 303 "$code" "login redirects 303"
SID=$(grep -i '^set-cookie: z0dash=' "$H" | sed 's/.*z0dash=\([^;]*\).*/\1/' | tr -d '\r')
if [ -n "$SID" ] && [ "$SID" != "$TOKEN" ]; then ok "login issues a session id (not the device token)"; else bad "login session cookie" "sid empty or equals token"; fi
contains "$(cat "$H")" "HttpOnly" "session cookie HttpOnly"
contains "$(cat "$H")" "SameSite=Strict" "session cookie SameSite=Strict"
COOKIE="z0dash=$SID"

# 4. app page: CSRF meta injected, placeholders composed, local assets only
curl -s -H "Cookie: $COOKIE" "$URL/" -o "$BASE/app.html"
contains "$(cat "$BASE/app.html")" 'name="csrf"' "app page has csrf meta"
CSRF=$(grep -o 'name="csrf" content="[^"]*"' "$BASE/app.html" | sed 's/.*content="\([^"]*\)".*/\1/')
if [ ${#CSRF} -ge 16 ]; then ok "csrf token extracted (${#CSRF} chars)"; else bad "csrf token" "$CSRF"; fi
if grep -q '__Z0_' "$BASE/app.html"; then bad "composed app page" "unreplaced placeholder"; else ok "all UI placeholders composed"; fi
contains "$(cat "$BASE/app.html")" "dashboard v7" "serves the v7 interface"
contains "$(cat "$BASE/app.html")" "GabaraWalletEye" "page bundles the local Gabara wallet eye component"
if grep -qE 'Simulate a wallet state|Offline design preview|preview.html' "$BASE/app.html"; then bad "wallet eye demo controls not shipped" "demo markup found in the dashboard page"; else ok "wallet eye demo page and simulated controls are not shipped"; fi
if grep -qE 'https?://(cdn|fonts|unpkg|googleapis)' "$BASE/app.html"; then bad "local assets" "external URL in page"; else ok "no external fonts/CDNs in the page"; fi

# 5. status shape (new fields for v7)
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status.json"
ST="$(cat "$BASE/status.json")"
for f in '"staking_locked":false' '"restore_pending":' '"fresh_secs_left":' '"last_backup_at":' '"restarts_z0d":' '"network_up":' '"storage_est":' '"genesis_time":' '"block_target_seconds":' '"prune_enabled":' '"prune_experimental":' '"prune_checkpoint_only":' '"core_version":' '"core_running_version":' '"core_replay_active":false' '"prune_running_checkpoint_only":' '"statements_cache_enabled":' '"statements_cache_limit_mb":' '"reclaimed_logged_bytes":' '"growth_original_mb_per_day":' '"growth_optimised_mb_per_day":' '"lifespan_days":' '"sync":{"height":' '"synced_unix":' '"last_ok_unix":' '"sync_error":' '"stale_reason":' '"balance_stale":' '"balance_cached":' '"error_active":' '"error_age_secs":' '"node_catching_up":' '"daemon_starting":false' '"prover_pa2_ready":' '"prover_sa2_ready":' '"prover_pa2_detail":' '"prover_sa2_detail":' '"node_pa2_active":' '"node_sa2_active":' '"busy_name":' '"prune_running_known":' '"prune_running_source":' '"prune_running_archive":' '"prune_running_depth":' '"prune_running_explicit":' '"prune_running_without_finality":' '"statements_cache_running_mb":' '"prune_pending_restart":' '"prune_configured_archive":' '"prune_configured_depth":' '"prune_configured_explicit":' '"prune_configured_without_finality":' '"statements_cache_configured_mb":' '"sync_phase":"' '"storage_saver":{"state":"' '"switch_on":' '"profile":{"prune_depth":2880' '"sync_state":"offline","caught_up":false' '"progress_stalled":false' '"tip_age_secs":null' '"height_unchanged_secs":null' '"stalled":null' '"core_replay_kind":null' '"node_sync_state":' '"node_catching_up":true' '"keeper_alive":null' '"keeper_heartbeat_age_secs":null' '"cpu_source":' '"migration_pending":false' '"migration_blocked":false' '"paused":false' '"stopping":false'; do
  contains "$ST" "$f" "status includes $f"
done
contains "$ST" '"sync_phase":"offline"' "status reports storage sync_phase offline without a running node"
# WP2 C1 (D1/F107): the manager.state replay flags are trusted only while fresh (<= 90 s);
# a stale manager.state is ignored (core_replay_active false, core_replay_kind null).
NOWM=$(date +%s)
printf '{"updated":%s,"rpc_ok":false,"height":-1,"replay_active":true,"replay_kind":"first_after_update","replay_percent":37}' "$NOWM" > "$BASE/run/manager.state"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_replay.json"
contains "$(cat "$BASE/status_replay.json")" '"core_replay_active":true,"core_replay_kind":"first_after_update"' "fresh manager.state replay_active is reported with its replay kind"
contains "$(cat "$BASE/status_replay.json")" '"core_replay_percent":37' "fresh manager.state replay_percent is reported"
printf '{"updated":%s,"rpc_ok":false,"height":-1,"replay_active":true,"replay_kind":"first_after_update","replay_percent":37}' "$((NOWM - 600))" > "$BASE/run/manager.state"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_replay_stale.json"
contains "$(cat "$BASE/status_replay_stale.json")" '"core_replay_active":false,"core_replay_kind":null' "a manager.state older than 90 s is ignored for the replay flags"
if [[ "$(cat "$BASE/status_replay_stale.json")" == *'"core_replay_percent":37'* ]]; then bad "stale replay_percent" "a stale manager.state leaked replay_percent 37"; else ok "a stale manager.state does not leak replay_percent"; fi
rm -f "$BASE/run/manager.state"

# 6. CSRF: POST without header → 403; wrong header → 403; bad Origin → 403; correct → 200
code=$(curl -s -H "Cookie: $COOKIE" -H 'Content-Type: application/json' -d '{"action":"restart"}' -o "$BASE/out" -w '%{http_code}' "$URL/api/control"); check 403 "$code" "POST without X-Z0-CSRF is 403"
code=$(curl -s -H "Cookie: $COOKIE" -H 'X-Z0-CSRF: nope' -d '{"action":"restart"}' -o /dev/null -w '%{http_code}' "$URL/api/control"); check 403 "$code" "POST with wrong X-Z0-CSRF is 403"
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Origin: http://evil.example' -d '{"action":"restart"}' -o /dev/null -w '%{http_code}' "$URL/api/control"); check 403 "$code" "POST with foreign Origin is 403"
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Origin: http://127.0.0.1:8080' -d '{"action":"restart"}' -o "$BASE/out" -w '%{http_code}' "$URL/api/control"); check 200 "$code" "POST with CSRF + loopback Origin is 200"
contains "$(cat "$BASE/out")" '"ok":true' "control accepted"
check "restart" "$(tr -d '\r\n' < "$BASE/run/ctl" 2>/dev/null)" "control action written to run/ctl"
# 6b. rc11 Storage Saver: status object + permanent ON/OFF switch (z0d.json profile writes/removes)
contains "$ST" '"state":"disabled"' "storage_saver starts disabled on an existing installation without saved config"
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{}' -o "$BASE/saverbad.json" -w '%{http_code}' "$URL/api/storage/saver"); check 400 "$code" "storage saver switch rejects a body without enabled"
mkdir -p "$BASE/data"
printf '{"p2p_port":9931}' > "$BASE/data/z0d.json"
# Simulate an installation that has already been caught up once (auto state with verified_at set)
NOWS=$(date +%s)
printf '{"v":1,"auto":false,"user":"auto","verified_at":%s,"initialized_at":%s}' "$NOWS" "$NOWS" > "$BASE/run/saver.auto.json"
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"enabled":true}' -o "$BASE/saveron.json" -w '%{http_code}' "$URL/api/storage/saver"); check 200 "$code" "storage saver switch ON returns 200"
contains "$(cat "$BASE/data/z0d.json")" '"prune_depth":20160' "switch ON writes prune_depth 20160 to data/z0d.json"
contains "$(cat "$BASE/data/z0d.json")" '"prune_without_finality":true' "switch ON writes prune_without_finality true"
contains "$(cat "$BASE/data/z0d.json")" '"statements_cache_mb":256' "switch ON writes statements_cache_mb 256"
contains "$(cat "$BASE/data/z0d.json")" '"p2p_port":9931' "switch ON preserves other z0d.json keys"
contains "$(cat "$BASE/run/saver.auto.json")" '"user":"on"' "switch ON persists the user decision"
contains "$(cat "$BASE/run/saver.auto.json")" '"fingerprint":"d20160:finality:cache256"' "switch ON records the storage fingerprint of the profile it wrote"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status2.json"
contains "$(cat "$BASE/status2.json")" '"state":"pending"' "switch ON leaves the saved profile Activation pending until the node applies it"
contains "$(cat "$BASE/status2.json")" '"switch_on":true' "status reports the switch ON"
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"enabled":false}' -o "$BASE/saveroff.json" -w '%{http_code}' "$URL/api/storage/saver"); check 200 "$code" "storage saver switch OFF returns 200"
contains "$(cat "$BASE/data/z0d.json")" '"prune_depth":40320' "switch OFF writes the stock retention profile (prune_depth 40320, z0 2.2.0 stock)"; contains "$(cat "$BASE/data/z0d.json")" '"prune_without_finality":false' "switch OFF writes prune_without_finality false (proofs only below the checkpoint)"; if grep -q '"statements_cache_mb"' "$BASE/data/z0d.json"; then bad "switch OFF removes the statements cache bound" "$(cat "$BASE/data/z0d.json")"; else ok "switch OFF removes the statements cache bound from data/z0d.json"; fi
contains "$(cat "$BASE/data/z0d.json")" '"p2p_port":9931' "switch OFF preserves other z0d.json keys"
contains "$(cat "$BASE/run/saver.auto.json")" '"user":"off"' "switch OFF persists the user decision"
contains "$(cat "$BASE/run/saver.auto.json")" '"fingerprint":"d40320:checkpoint:nocache"' "switch OFF records the storage fingerprint of the stock-retention profile it wrote"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status3.json"
contains "$(cat "$BASE/status3.json")" '"state":"disabled"' "after switch OFF the status is Disabled"
# A fresh install marker with no user override arms Storage Saver by default: Waiting for initial sync
rm -f "$BASE/run/saver.auto.json" "$BASE/data/z0d.json"
printf '{"fresh":true,"at":%s,"version":"2.2.0"}' "$NOWS" > "$BASE/run/install.json"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status4.json"
contains "$(cat "$BASE/status4.json")" '"state":"waiting"' "fresh installation reports Waiting for initial sync"
contains "$(cat "$BASE/status4.json")" '"switch_on":true' "fresh installation reports the switch ON by default"
contains "$(cat "$BASE/status4.json")" '"auto":true' "fresh installation records auto activation armed"
# 6b-bis. D5 restored-installation lock: run/restore.pending.json is reported by /api/status and
# blocks the staking daemon start (the restored keys must not sign until activation).
contains "$(cat "$BASE/status4.json")" '"restore_pending":false' "status reports restore_pending false without a pending restore"
printf '{"v":1,"updated":%s,"previous_device_dir":"run/previous-device/restore-x","activation_required":true}\n' "$NOWS" > "$BASE/run/restore.pending.json"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_pending.json"
contains "$(cat "$BASE/status_pending.json")" '"restore_pending":true' "status reports restore_pending true while run/restore.pending.json exists"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"action":"start","consent":true}' "$URL/api/wallet/daemon" -o "$BASE/r.json"
contains "$(cat "$BASE/r.json")" 'restored from a backup' "staking daemon start is refused on a restored, not-yet-activated installation"
contains "$(cat "$BASE/r.json")" 'Backup & recovery' "restore-pending refusal points to Settings → Backup & recovery"
contains "$(cat "$BASE/r.json")" 'signing is locked' "restore-pending refusal says signing is locked"
rm -f "$BASE/run/restore.pending.json"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_nopending.json"
contains "$(cat "$BASE/status_nopending.json")" '"restore_pending":false' "status reports restore_pending false again after the marker is removed"
# v3.0.0: explicit storage retention profile endpoint (one-day = 2,880 blocks + 256 MiB cache)
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"profile":"bogus"}' -o "$BASE/profbad.json" -w '%{http_code}' "$URL/api/storage/profile"); check 400 "$code" "storage profile endpoint rejects an unknown profile"
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"profile":"one-day"}' -o "$BASE/prof.json" -w '%{http_code}' "$URL/api/storage/profile"); check 200 "$code" "storage profile one-day returns 200"
contains "$(cat "$BASE/prof.json")" '"ok":true' "one-day profile response ok"
contains "$(cat "$BASE/data/z0d.json")" '"prune_depth":2880' "one-day profile writes prune_depth 2880 (upstream z0 3.0.0 default depth)"
contains "$(cat "$BASE/data/z0d.json")" '"prune_without_finality":true' "one-day profile writes prune_without_finality true"
contains "$(cat "$BASE/data/z0d.json")" '"statements_cache_mb":256' "one-day profile keeps the 256 MiB statements cache"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status5.json"
contains "$(cat "$BASE/status5.json")" '"profile_depth":2880' "status reports the chosen one-day profile depth 2880"
contains "$(cat "$BASE/status5.json")" '"state":"pending"' "chosen profile shows Activation pending until the node applies it"
# 6c. Storage Saver ownership (F003/F075): an owner-edited configuration is never overwritten or restarted for.
A2=$(date +%s); rm -f "$BASE/run/ctl"
printf '{"v":2,"auto":false,"user":"on","verified_at":%s,"initialized_at":%s,"profile_depth":20160,"fingerprint":"d20160:finality:cache256"}' "$A2" "$A2" > "$BASE/run/saver.auto.json"
printf '{"archive":true,"p2p_port":9931}' > "$BASE/data/z0d.json"; cp "$BASE/data/z0d.json" "$BASE/z0d.arch.before"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status6.json"
check "$(cat "$BASE/z0d.arch.before")" "$(cat "$BASE/data/z0d.json")" "owner archive config stays byte-identical after status (stand-down, no rewrite)"
if [ -e "$BASE/run/ctl" ]; then bad "stand-down writes no restart request" "$(cat "$BASE/run/ctl")"; else ok "stand-down writes no restart request"; fi
contains "$(cat "$BASE/status6.json")" '"state":"disabled"' "archive config reports Disabled (stood down) even with Storage Saver ON"
contains "$(cat "$BASE/status6.json")" '"sub":"archive"' "archive stand-down reports sub archive"
contains "$(cat "$BASE/status6.json")" '"custom_policy":true' "archive stand-down reports custom_policy true"
contains "$(cat "$BASE/status6.json")" 'Storage Saver stood down' "archive stand-down detail explains the stand-down"
# F075: Storage Saver OFF on a custom configuration reports Disabled/custom and keeps the file unchanged
printf '{"v":2,"auto":false,"user":"off","initialized_at":%s,"fingerprint":"d40320:checkpoint:nocache"}' "$A2" > "$BASE/run/saver.auto.json"
printf '{"prune_depth":40320,"prune_without_finality":true,"statements_cache_mb":512}' > "$BASE/data/z0d.json"; cp "$BASE/data/z0d.json" "$BASE/z0d.cust.before"; rm -f "$BASE/run/ctl"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status7.json"
check "$(cat "$BASE/z0d.cust.before")" "$(cat "$BASE/data/z0d.json")" "custom policy stays byte-identical when Storage Saver is OFF"
if [ -e "$BASE/run/ctl" ]; then bad "OFF on custom writes no restart request" "$(cat "$BASE/run/ctl")"; else ok "OFF on custom writes no restart request"; fi
contains "$(cat "$BASE/status7.json")" '"state":"disabled"' "OFF on a custom policy reports Disabled (never pending-restart)"
contains "$(cat "$BASE/status7.json")" '"sub":"custom"' "OFF on a custom policy reports sub custom"
contains "$(cat "$BASE/status7.json")" '"detail":"Gabara Storage Saver is off. The storage policy in data/z0d.json is a custom configuration' "OFF on a custom policy explains that the custom configuration is kept unchanged"
# 6d. An explicit, confirmed choice replaces an owner-managed configuration once and records the new fingerprint.
printf '{"v":2,"auto":false,"user":"off","verified_at":%s,"initialized_at":%s,"fingerprint":"d40320:checkpoint:nocache"}' "$A2" "$A2" > "$BASE/run/saver.auto.json"
printf '{"prune_depth":40320,"prune_without_finality":true,"statements_cache_mb":512,"p2p_port":9931}' > "$BASE/data/z0d.json"; rm -f "$BASE/run/ctl"
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"enabled":true}' -o "$BASE/saverclaim.json" -w '%{http_code}' "$URL/api/storage/saver"); check 200 "$code" "explicit ON over a custom configuration returns 200"
# The POST handler runs the status evaluation in the same request: the claim recorded from the
# confirmed custom configuration is consumed by the one write at once.
if grep -q '"claim":"' "$BASE/run/saver.auto.json"; then bad "explicit ON claim consumed" "$(cat "$BASE/run/saver.auto.json")"; else ok "explicit ON runs the confirmed replacement and consumes the one-shot claim"; fi
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status8.json"
contains "$(cat "$BASE/data/z0d.json")" '"prune_depth":20160' "the confirmed ON replaces the claimed custom configuration once"
contains "$(cat "$BASE/data/z0d.json")" '"statements_cache_mb":256' "the confirmed ON writes the seven-day profile cache bound"
if grep -q '"statements_cache_mb":512' "$BASE/data/z0d.json"; then bad "claimed custom cache value replaced" "$(cat "$BASE/data/z0d.json")"; else ok "the claimed custom cache value was replaced"; fi
contains "$(cat "$BASE/data/z0d.json")" '"p2p_port":9931' "the confirmed ON keeps unrelated z0d.json keys"
contains "$(cat "$BASE/run/saver.auto.json")" '"fingerprint":"d20160:finality:cache256"' "the confirmed ON records the new fingerprint"
if grep -q '"claim":"' "$BASE/run/saver.auto.json"; then bad "claim consumed" "$(cat "$BASE/run/saver.auto.json")"; else ok "the one-shot claim is consumed by the write"; fi
# Explicit confirmed one-day profile over an owner archive configuration replaces it once.
printf '{"v":2,"auto":false,"user":"on","verified_at":%s,"initialized_at":%s,"profile_depth":2880,"fingerprint":"d20160:finality:cache256"}' "$A2" "$A2" > "$BASE/run/saver.auto.json"
printf '{"archive":true,"p2p_port":9931}' > "$BASE/data/z0d.json"; rm -f "$BASE/run/ctl"
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"profile":"one-day"}' -o "$BASE/profclaim.json" -w '%{http_code}' "$URL/api/storage/profile"); check 200 "$code" "explicit one-day profile over archive returns 200"
if grep -q '"claim":"' "$BASE/run/saver.auto.json"; then bad "explicit one-day claim consumed" "$(cat "$BASE/run/saver.auto.json")"; else ok "explicit one-day profile runs the confirmed replacement and consumes the one-shot claim"; fi
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status9.json"
contains "$(cat "$BASE/data/z0d.json")" '"prune_depth":2880' "the confirmed one-day profile replaced the claimed archive configuration"
if grep -q '"archive"' "$BASE/data/z0d.json"; then bad "archive removed by confirmed profile choice" "$(cat "$BASE/data/z0d.json")"; else ok "archive mode was switched off by the confirmed profile choice"; fi
contains "$(cat "$BASE/run/saver.auto.json")" '"fingerprint":"d2880:finality:cache256"' "the confirmed one-day profile records its fingerprint"

# 6e. WP2 C2 watchdog/keeper status (the draft's "6c"): heartbeat tri-state + age, CPU source,
# pid-matched voter uptime, restarts_z0d, miner guard fields and migration_*.
# The dashboard binary probes /proc only on unix-like hosts (Windows hosts have no /proc for the
# native exe even though Git Bash emulates one), so the positive /proc branches are gated on it.
HOST_PROC=0
case "$(uname -s 2>/dev/null)" in
  MINGW*|MSYS*|CYGWIN*) HOST_PROC=0 ;;
  *) [ -r /proc/stat ] && [ -d "/proc/$$" ] && HOST_PROC=1 || HOST_PROC=0 ;;
esac
NOWK=$(date +%s)
printf '%s 12345\n' "$((NOWK - 2))" > "$BASE/run/keeper.heartbeat"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/c2_fresh.json"
CK="$(cat "$BASE/c2_fresh.json")"
contains "$CK" '"keeper_alive":true' "C2 keeper: a fresh heartbeat (now-2) reports keeper_alive true"
if printf '%s' "$CK" | grep -Eq '"keeper_heartbeat_age_secs":(2|3)'; then ok "C2 keeper: the fresh heartbeat age is reported (2-3 s)"; else bad "C2 keeper: fresh heartbeat age" "$(printf '%s' "$CK" | grep -o '"keeper_heartbeat_age_secs":[^,}]*')"; fi
printf '%s 12345\n' "$((NOWK - 30))" > "$BASE/run/keeper.heartbeat"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/c2_stale.json"
CK="$(cat "$BASE/c2_stale.json")"
contains "$CK" '"keeper_alive":false' "C2 keeper: a stale heartbeat (now-30) reports keeper_alive false"
if printf '%s' "$CK" | grep -Eq '"keeper_heartbeat_age_secs":(30|31|32)'; then ok "C2 keeper: the stale heartbeat age is reported (30-32 s)"; else bad "C2 keeper: stale heartbeat age" "$(printf '%s' "$CK" | grep -o '"keeper_heartbeat_age_secs":[^,}]*')"; fi
rm -f "$BASE/run/keeper.heartbeat"
printf '%s' "$$" > "$BASE/run/keeper.pid"
if [ "$HOST_PROC" = "1" ]; then
  curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/c2_pidlive.json"
  contains "$(cat "$BASE/c2_pidlive.json")" '"keeper_alive":true' "C2 keeper: without a heartbeat a live keeper.pid is the desktop fallback (keeper_alive true)"
else
  ok "C2 keeper: this host has no /proc for the dashboard binary; the positive keeper.pid fallback branch is skipped"
fi
printf '999999' > "$BASE/run/keeper.pid"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/c2_piddead.json"
contains "$(cat "$BASE/c2_piddead.json")" '"keeper_alive":false' "C2 keeper: a dead keeper.pid (999999) reports keeper_alive false"
rm -f "$BASE/run/keeper.pid" "$BASE/run/keeper.heartbeat"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/c2_none.json"
contains "$(cat "$BASE/c2_none.json")" '"keeper_alive":null' "C2 keeper: no heartbeat and no keeper.pid reports keeper_alive null (unknown)"
contains "$(cat "$BASE/c2_none.json")" '"keeper_heartbeat_age_secs":null' "C2 keeper: keeper_heartbeat_age_secs is null without a heartbeat"
NOWM2=$(date +%s)
# WP3 F004 (D2): the guard pause fields in manager.state are reported only while the owner's
# enabled request exists (run/miner.want); create it for this C2 paused-state block.
: > "$BASE/run/miner.want"
printf '{"updated":%s,"cpu_percent":138.4,"voter_pid":1,"voter_uptime_s":900,"voter_uptime_at":%s,"restarts_z0d":0,"miner_state":{"want":true,"paused":true,"reason":"not_charging","detail":"not charging (charging-only mining)","paused_since":%s,"rate_limited":false}}' "$NOWM2" "$NOWM2" "$NOWM2" > "$BASE/run/manager.state"
if [ "$HOST_PROC" = "1" ]; then
  # WP2 C2 review (G9): deterministic on unix. The dashboard produces a device /proc/stat delta
  # only for a request at least 200 ms after its previous successful sample (other requests
  # fall back to the manager.state z0d value). Poll up to ~3 s, one request per 300 ms, until
  # the device sample is returned.
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    sleep 0.3
    curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/c2_mstate.json"
    CM="$(cat "$BASE/c2_mstate.json")"
    [[ "$CM" == *'"cpu_source":"device"'* ]] && break
  done
else
  curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/c2_mstate.json"
  CM="$(cat "$BASE/c2_mstate.json")"
fi
# Both host branches run the same number of checks (2) so the documented total (313) is
# identical on Windows/macOS and unix hosts (WP2 C2 review G9).
if [ "$HOST_PROC" = "1" ]; then
  contains "$CM" '"cpu_source":"device"' "C2 cpu: a readable /proc/stat wins and is labelled device"
  if printf '%s' "$CM" | grep -Eq '"cpu_percent":[0-9]'; then ok "C2 cpu: the device CPU percentage is reported with the device source"; else bad "C2 cpu: device CPU percentage" "$(printf '%s' "$CM" | grep -o '"cpu_percent":[^,}]*')"; fi
else
  contains "$CM" '"cpu_percent":138.4' "C2 cpu: without /proc/stat the z0d CPU value (138.4) is reported"
  contains "$CM" '"cpu_source":"z0d"' "C2 cpu: without /proc/stat the sample is labelled z0d"
fi
contains "$CM" '"voter":{"running":false,"pid":null,"uptime_secs":null' "C2 uptime: a voter uptime sample is ignored when its pid does not match the live voter process"
contains "$CM" '"restarts_z0d":0' "C2 status carries restarts_z0d from manager.state"
contains "$CM" '"paused_reason":"not_charging"' "C2 miner: paused_reason is reported from manager.state.miner_state while run/miner.want exists"
contains "$CM" '"paused_detail":"not charging (charging-only mining)"' "C2 miner: paused_detail is reported from manager.state.miner_state while run/miner.want exists"
contains "$CM" '"rate_limited":false' "C2 miner: rate_limited is reported from manager.state.miner_state"
rm -f "$BASE/run/miner.want"
printf '{"updated":%s,"migration_pending":true,"migration_blocked":true,"migration_reason":"unknown modification of required network file(s) data/genesis.json","migration_note":"note"}' "$NOWM2" > "$BASE/run/manager.state"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/c2_mig.json"
contains "$(cat "$BASE/c2_mig.json")" '"migration_pending":true,"migration_blocked":true,"migration_reason":"unknown modification of required network file(s) data/genesis.json","migration_note":"note"' "C2 migration: pending/blocked/reason/note are echoed from manager.state"
rm -f "$BASE/run/manager.state"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/c2_mig0.json"
contains "$(cat "$BASE/c2_mig0.json")" '"migration_pending":false,"migration_blocked":false,"migration_reason":null,"migration_note":null' "C2 migration: without manager.state the migration fields are false/null"

# 7. new endpoints
curl -s -H "Cookie: $COOKIE" "$URL/api/history?hours=24" -o "$BASE/hist.json"
contains "$(cat "$BASE/hist.json")" '"points":[' "history endpoint returns a series"
contains "$(cat "$BASE/hist.json")" '"interval_secs":60' "history reports the interval"
curl -s -H "Cookie: $COOKIE" "$URL/api/logs?file=z0d&level=all&limit=50" -o "$BASE/logs.json"
contains "$(cat "$BASE/logs.json")" '"files":[' "logs endpoint lists files"
contains "$(cat "$BASE/logs.json")" '"missing":true' "missing log file reported clearly"
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"contacts":[{"label":"Alice","address":"z0123abc"},{"label":"Bob","address":"z01def456"}]}' -o "$BASE/ab.json" -w '%{http_code}' "$URL/api/addressbook"); check 200 "$code" "address book save 200"
contains "$(cat "$BASE/ab.json")" '"label":"Alice"' "address book echoes contacts"
curl -s -H "Cookie: $COOKIE" "$URL/api/addressbook" -o "$BASE/ab2.json"; contains "$(cat "$BASE/ab2.json")" '"label":"Bob"' "address book persists"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"contacts":[{"label":"X","address":"not valid!"}]}' "$URL/api/addressbook" -o "$BASE/ab3.json"; contains "$(cat "$BASE/ab3.json")" '"error"' "address book rejects invalid addresses"
curl -s -H "Cookie: $COOKIE" "$URL/api/wallet/bonds" -o "$BASE/bonds.json"; check "null" "$(cat "$BASE/bonds.json")" "bonds cache empty before any bonds job"
# 7b. F091 (WP1): log tails, /api/logs and /api/status redact tokens and credential patterns.
mkdir -p "$BASE/logs"
FAKE_COOKIE="0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
FAKE_BEARER="AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789AbCdEf0123456789"
FAKE_FP="fedcba9876543210fedcba9876543210"
FAKE_PAIR_SECRET="$(printf 'Q%.0s' $(seq 1 80))"
FAKE_IPV6_PAIR_SECRET="$(printf 'R%.0s' $(seq 1 80))"
FAKE_ZONE_PAIR_SECRET="$(printf 'S%.0s' $(seq 1 80))"
FAKE_PRUNE_BEARER="9f8e7d6c5b4a39281706f5e4d3c2b1a09f8e7d6c5b4a39281706f5e4d3c2b1a0"
PRUNE_REDACTED='z0d: proof pruning skipped: test Bearer [redacted] (token=[redacted]) end'
{
  printf 'z0d: log redaction test line one\n'
  printf 'z0d: open with device token %s\n' "$TOKEN"
  printf 'z0d: cookie z0dash=%s; Path=/\n' "$FAKE_COOKIE"
  printf 'z0d: header Authorization: Bearer %s\n' "$FAKE_BEARER"
  printf 'z0d: form token=%s\n' "$FAKE_FP"
  printf 'z0d: pairing code z0v1:z0addr1test:%s:%s end\n' "$FAKE_FP" "$FAKE_PAIR_SECRET"
  printf 'z0d: pairing code z0v1:[::1]:39771:%s:%s end\n' "$FAKE_FP" "$FAKE_IPV6_PAIR_SECRET"
  printf 'z0d: pairing code z0v1:[fd00::1%%wlan0]:39771:%s:%s end\n' "$FAKE_FP" "$FAKE_ZONE_PAIR_SECRET"
  printf 'z0d: proof pruning skipped: test Bearer %s (token=%s) end\n' "$FAKE_PRUNE_BEARER" "$FAKE_FP"
  printf 'z0d: normal line ten\n'
} > "$BASE/logs/z0d.log"
curl -s -H "Cookie: $COOKIE" "$URL/api/logs?file=z0d&level=all&limit=50" -o "$BASE/logs_red.json"
LR="$(cat "$BASE/logs_red.json")"
if [[ "$LR" == *"$TOKEN"* ]]; then bad "logs redaction: device token in /api/logs" "device token leaked"; else ok "logs redaction: device token is not returned by /api/logs"; fi
for sec in "$FAKE_COOKIE" "$FAKE_BEARER" "$FAKE_FP" "$FAKE_PAIR_SECRET" "$FAKE_IPV6_PAIR_SECRET" "$FAKE_ZONE_PAIR_SECRET" "$FAKE_PRUNE_BEARER"; do
  if [[ "$LR" == *"$sec"* ]]; then bad "logs redaction: pattern secret in /api/logs" "pattern secret leaked"; else ok "logs redaction: a pattern secret is masked in /api/logs"; fi
done
contains "$LR" '[redacted]' "logs redaction: /api/logs returns [redacted]"
contains "$LR" '"total_lines":10' "logs redaction: /api/logs reports the same total_lines (10)"
contains "$LR" '"matched":10' "logs redaction: /api/logs reports the same matched count (10)"
contains "$LR" '"n":1,"text":"z0d: log redaction test line one"' "logs redaction: line numbers start at 1 and normal lines are intact"
contains "$LR" '"n":2,"text":"z0d: open with device token [redacted]"' "logs redaction: the device token is masked in line 2"
contains "$LR" '"n":6,"text":"z0d: pairing code z0v1:[redacted] end"' "logs redaction: the pairing code is masked in line 6"
contains "$LR" '"n":7,"text":"z0d: pairing code z0v1:[redacted] end"' "logs redaction: the bracketed IPv6 pairing code is masked in line 7 (F6/F10/F17)"
contains "$LR" '"n":8,"text":"z0d: pairing code z0v1:[redacted] end"' "logs redaction: the bracketed IPv6 + zone-id pairing code is masked in line 8 (F6/F10/F17)"
contains "$LR" "\"n\":9,\"text\":\"$PRUNE_REDACTED\"" "logs redaction: the prune-keyword line with a secret is masked in line 9 (F8/F11/F18)"
contains "$LR" '"n":10,"text":"z0d: normal line ten"' "logs redaction: line numbers are preserved after masked lines"
if [[ "$LR" == *"z0v1:[::1]"* ]] || [[ "$LR" == *"z0v1:[fd00"* ]] || [[ "$LR" == *"wlan0]:39771"* ]] || [[ "$LR" == *"]:39771:"* ]]; then bad "logs redaction: IPv6 pairing residue" "address/fingerprint residue after z0v1:[redacted]"; else ok "logs redaction: no IPv6 address/fingerprint residue survives the masked pairing codes"; fi
curl -s -H "Cookie: $COOKIE" "$URL/api/logs?file=z0d&q=$TOKEN&level=all&limit=50" -o "$BASE/logs_search.json"
contains "$(cat "$BASE/logs_search.json")" '"matched":0' "logs redaction: searching for the raw device token matches 0 lines (no oracle)"
if [[ "$(cat "$BASE/logs_search.json")" == *'"text"'* ]]; then bad "logs redaction: search result lines" "a line was returned for the raw token search"; else ok "logs redaction: the raw token search returns no lines"; fi
curl -s -H "Cookie: $COOKIE" "$URL/api/logs?file=z0d&q=$FAKE_IPV6_PAIR_SECRET&level=all&limit=50" -o "$BASE/logs_search6.json"
contains "$(cat "$BASE/logs_search6.json")" '"matched":0' "logs redaction: searching for the IPv6 pairing secret matches 0 lines (no oracle)"
if [[ "$(cat "$BASE/logs_search6.json")" == *'"text"'* ]]; then bad "logs redaction: IPv6 secret search result lines" "a line was returned for the IPv6 pairing-secret search"; else ok "logs redaction: the IPv6 pairing-secret search returns no lines"; fi
curl -s -H "Cookie: $COOKIE" "$URL/api/logs?file=z0d&q=$FAKE_PRUNE_BEARER&level=all&limit=50" -o "$BASE/logs_searchp.json"
contains "$(cat "$BASE/logs_searchp.json")" '"matched":0' "logs redaction: searching for the prune-line bearer secret matches 0 lines (no oracle)"
if [[ "$(cat "$BASE/logs_searchp.json")" == *'"text"'* ]]; then bad "logs redaction: prune bearer search result lines" "a line was returned for the prune-line bearer search"; else ok "logs redaction: the prune-line bearer search returns no lines"; fi
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_red.json"
SR="$(cat "$BASE/status_red.json")"
if [[ "$SR" == *"$TOKEN"* ]] || [[ "$SR" == *"$FAKE_COOKIE"* ]] || [[ "$SR" == *"$FAKE_BEARER"* ]] || [[ "$SR" == *"$FAKE_PAIR_SECRET"* ]] || [[ "$SR" == *"$FAKE_IPV6_PAIR_SECRET"* ]] || [[ "$SR" == *"$FAKE_ZONE_PAIR_SECRET"* ]] || [[ "$SR" == *"$FAKE_PRUNE_BEARER"* ]] || [[ "$SR" == *"$FAKE_FP"* ]]; then bad "logs redaction: /api/status log tail" "raw secret in status"; else ok "logs redaction: /api/status tails contain no raw token or pattern secret"; fi
contains "$SR" '[redacted]' "logs redaction: /api/status log tail carries [redacted]"
contains "$SR" 'z0d: log redaction test line one' "logs redaction: /api/status log_tail keeps the normal line"
contains "$SR" "\"last_prune_event\":\"$PRUNE_REDACTED\"" "logs redaction: /api/status last_prune_event is masked (F8/F11/F18)"
contains "$SR" "\"last_prune_error\":\"$PRUNE_REDACTED\"" "logs redaction: /api/status last_prune_error is masked (F8/F11/F18)"
contains "$SR" '"storage_saver":{"state":' "logs redaction: /api/status storage_saver object is present"
if [[ "$SR" == *"z0v1:[::1]"* ]] || [[ "$SR" == *"z0v1:[fd00"* ]] || [[ "$SR" == *"]:39771:"* ]]; then bad "logs redaction: /api/status IPv6 pairing residue" "address/fingerprint residue in status"; else ok "logs redaction: /api/status carries no IPv6 pairing address/fingerprint residue"; fi
if [ ! -f "$BASE/run/storage-saver.json" ]; then bad "logs redaction: storage_saver detail sidecar exists" "run/storage-saver.json missing after /api/status"; elif grep -Eq "$FAKE_PRUNE_BEARER|$FAKE_IPV6_PAIR_SECRET|$FAKE_ZONE_PAIR_SECRET|$FAKE_PAIR_SECRET" "$BASE/run/storage-saver.json"; then bad "logs redaction: storage_saver detail/sidecar file" "raw secret in run/storage-saver.json"; else ok "logs redaction: run/storage-saver.json (storage_saver detail sidecar) carries no raw secret"; fi
if grep -q "$TOKEN" "$BASE/logs/z0d.log"; then ok "logs redaction: the raw log file on disk is left untouched"; else bad "logs redaction: raw log file" "on-disk log was rewritten"; fi

# 8. fresh-auth / consent / wallet-mode refusals (no wallet in this host base)
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"passphrase":"whatever123"}' "$URL/api/auth/fresh" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'wallet is locked' "fresh auth refused when locked"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"action":"start","consent":true}' "$URL/api/wallet/daemon" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'wallet mode full' "daemon start refused in voting-only mode"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"cmd":"bonds","args":{}}' "$URL/api/wallet/cmd" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'voting-only' "wallet CLI refused in voting-only mode"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"mode":"full"}' "$URL/api/wallet/mode" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"ok":true' "switch to full mode"
# 8a. WP1: a create job reserves the busy window atomically and blocks concurrent wallet operations (F065/F073)
WSTUB="$BASE/bin/z0-wallet"
case "$(uname -s 2>/dev/null)" in
  MINGW*|MSYS*|CYGWIN*)
    # Host Windows: cmd cannot run a /bin/sh script; build a tiny sleeper as bin/z0-wallet.exe.
    printf 'fn main() { std::thread::sleep(std::time::Duration::from_secs(4)); }\n' > "$BASE/wallet_stub.rs"
    rustc -O "$BASE/wallet_stub.rs" -o "$WSTUB.exe" 2>/dev/null
    ;;
  *)
    printf '#!/bin/sh\nsleep 4\n' > "$WSTUB"
    chmod 755 "$WSTUB"
    ;;
esac
WCMD="$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"cmd":"create","args":{"passphrase":"smoketest123"}}' "$URL/api/wallet/cmd")"
contains "$WCMD" '"id":' "create job accepted in full mode"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/wbusy.json"
contains "$(cat "$BASE/wbusy.json")" '"busy_name":"create"' "status reports busy_name create while the create CLI runs"
if grep -q '"busy_job":null' "$BASE/wbusy.json"; then bad "create job reports busy_job" "busy_job is null while the stub runs"; else ok "create job reports busy_job while the create CLI runs"; fi
contains "$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"passphrase":"smoketest123"}' "$URL/api/wallet/unlock")" 'a wallet operation is running' "unlock is refused while the create job runs (busy)"
contains "$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"mode":"voting-only"}' "$URL/api/wallet/mode")" 'a wallet operation is running' "mode switch is refused while the create job runs (busy)"
contains "$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{}' "$URL/api/wallet/lock")" 'a wallet operation is running' "lock is refused while the create job runs (busy)"
contains "$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"cmd":"create","args":{"passphrase":"smoketest123"}}' "$URL/api/wallet/cmd")" 'lock the wallet before creating a new wallet file' "a second create is refused while the first runs (busy)"
# If the stub finished early (slow or fast host) the mode-switch refusal above could have switched the
# mode: re-assert full mode so the remaining checks do not cascade (the refusal check already failed).
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"mode":"full"}' "$URL/api/wallet/mode" >/dev/null
for i in $(seq 1 150); do
  curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/wbusy2.json"
  grep -q '"busy_job":null' "$BASE/wbusy2.json" && break
  sleep 0.1
done
contains "$(cat "$BASE/wbusy2.json")" '"busy_job":null' "busy_job is cleared when the create job finishes"
if [ -e "$BASE/data/wallet/z0-wallet.json" ]; then bad "stub create leaves no wallet file" "unexpected data/wallet/z0-wallet.json"; else ok "the stubbed create job leaves no wallet file"; fi
rm -f "$WSTUB" "$WSTUB.exe" "$BASE/wallet_stub.rs"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"action":"start"}' "$URL/api/wallet/daemon" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'explicit consent' "daemon start without consent refused"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"action":"start","consent":true}' "$URL/api/wallet/daemon" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'wallet is locked' "daemon start with consent requires unlock"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"passphrase":"whatever123"}' "$URL/api/auth/fresh" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'wallet is locked' "fresh auth still refused while locked"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"method":"transfer","params":{}}' "$URL/api/wallet/rpc" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'wallet is locked' "wallet RPC refused while locked"

# 8b. F094 (WP1): JSON nesting depth and request body caps.
DEEP="{\"a\":$(printf '[%.0s' $(seq 1 200))1$(printf ']%.0s' $(seq 1 200))}"
code=$(curl -s -H 'Content-Type: application/json' --data-binary "$DEEP" -o "$BASE/login_deep.out" -w '%{http_code}' "$URL/login"); check 400 "$code" "login: 200-level nested JSON body is 400 (not a 401 token attempt)"
# 17 KB '{' + '[' body: pre-fix this overflows the JSON parser stack of the handler thread.
{ printf '{'; printf '[%.0s' $(seq 1 17000); } | curl -s -H 'Content-Type: application/json' --data-binary @- -o "$BASE/login_big.out" -w '%{http_code}' "$URL/login" > "$BASE/login_big.code"
check 413 "$(cat "$BASE/login_big.code")" "login: 17 KB '{'+'[' body is 413 Payload Too Large"
code=$(curl -s -o /dev/null -m 5 -w '%{http_code}' "$URL/api/status"); check 401 "$code" "the dashboard is still alive after the oversized /login body (GET /api/status is 401)"
head -c 2202009 /dev/zero | tr '\0' 'x' | curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' --data-binary @- -o "$BASE/fresh_big.out" -w '%{http_code}' "$URL/api/auth/fresh" > "$BASE/fresh_big.code"
check 413 "$(cat "$BASE/fresh_big.code")" "2.1 MB body to /api/auth/fresh is 413 Payload Too Large"
contains "$(cat "$BASE/fresh_big.out")" 'request body too large' "the 413 body explains that the request body is too large"
code=$(curl -s -H 'Content-Type: application/json' --data-binary '{"token": broken' -o "$BASE/login_badjson.out" -w '%{http_code}' "$URL/login"); check 400 "$code" "login: malformed JSON object body is 400"
code=$(curl -s -D "$BASE/hjson" -o /dev/null -w '%{http_code}' -H 'Content-Type: application/json' --data-binary "{\"token\":\"$TOKEN\"}" "$URL/login"); check 303 "$code" "login: a normal JSON token body still logs in (303)"
SIDJ=$(grep -i '^set-cookie: z0dash=' "$BASE/hjson" | sed 's/.*z0dash=\([^;]*\).*/\1/' | tr -d '\r')
if [ -n "$SIDJ" ]; then curl -s -o /dev/null -H "Cookie: z0dash=$SIDJ" "$URL/logout"; fi  # keep the session count unchanged for section 13

# 9. node proxy whitelist still enforced (no getblockinfo)
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"method":"getblockinfo","params":{"height":1}}' "$URL/api/node/rpc" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'not available through this proxy' "node proxy refuses getblockinfo"
contains "$(cat "$BASE/r.json")" 'not available' "node proxy whitelist message"

# 10. legacy Android WebView cookie (raw device token) still accepted, CSRF still required
code=$(curl -s -o "$BASE/out" -w '%{http_code}' -H "Cookie: z0dash=$TOKEN" "$URL/api/status"); check 200 "$code" "legacy device-token cookie accepted (WebView bridge)"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: z0dash=$TOKEN" -d '{"action":"restart"}' "$URL/api/control"); check 403 "$code" "legacy cookie POST still needs X-Z0-CSRF"

# 11. classic page has the CSRF token injected
curl -s -H "Cookie: $COOKIE" "$URL/classic" -o "$BASE/classic.html"
contains "$(cat "$BASE/classic.html")" "const CSRF=\"$CSRF\"" "classic page gets the CSRF token"

# 11b. Branding logo + performance profiles API
code=$(curl -s -o "$BASE/logo.jpg" -w '%{http_code}' -H "Cookie: $COOKIE" "$URL/brand/logo.jpg"); check 200 "$code" "brand logo served"
ct=$(curl -s -o /dev/null -w '%{content_type}' -H "Cookie: $COOKIE" "$URL/brand/logo.jpg"); contains "$ct" 'image/jpeg' "brand logo content-type"
sz=$(wc -c < "$BASE/logo.jpg"); [ "$sz" -gt 10000 ] && ok "brand logo body non-empty ($sz bytes)" || bad "brand logo body non-empty" "only $sz bytes"
ct0=$(curl -s -o "$BASE/logo0.txt" -w '%{content_type}' "$URL/brand/logo.jpg"); contains "$ct0" 'text/html' "brand logo without auth returns the login page (not the image)"
contains "$(cat "$BASE/logo0.txt")" "Sign in" "login page served instead of the logo"
curl -s -H "Cookie: $COOKIE" "$URL/api/perf" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"profile":"auto"' "GET /api/perf default auto"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: $COOKIE" -d '{"profile":"low"}' "$URL/api/perf"); check 403 "$code" "POST /api/perf without CSRF is 403"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"profile":"low"}' "$URL/api/perf" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"profile":"low"' "POST /api/perf saves low profile"
curl -s -H "Cookie: $COOKIE" "$URL/api/perf" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"profile":"low"' "GET /api/perf returns saved profile"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"profile":"custom","poll_secs":12,"reduce_anim":true,"miner_max_workers":2}' "$URL/api/perf" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"poll_secs":12' "POST /api/perf custom fields saved"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"profile":"turbo"}' "$URL/api/perf" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'profile must be' "POST /api/perf rejects unknown profile"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"profile":"custom","poll_secs":1}' "$URL/api/perf" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'poll_secs must be' "POST /api/perf rejects out-of-range poll_secs"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"perf":{"profile":"custom","poll_secs":12,"reduce_anim":true,"miner_max_workers":2}' "status exposes current perf profile"

# 11c. Token API, device-lock setting, app-update state, stop-all control
code=$(curl -s -o /dev/null -w '%{http_code}' "$URL/api/auth/token"); check 401 "$code" "GET /api/auth/token requires auth"
curl -s -H "Cookie: $COOKIE" "$URL/api/auth/token" -o "$BASE/tok.json"
contains "$(cat "$BASE/tok.json")" "\"token\":\"$TOKEN\"" "GET /api/auth/token returns the device token to an authenticated session"
contains "$(cat "$BASE/tok.json")" '"bits":256' "token strength reported as 256-bit"
contains "$(cat "$BASE/tok.json")" '"chars":64' "token length reported as 64 hex chars"
curl -s -H "Cookie: $COOKIE" "$URL/api/app-lock" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"lock_on_screen_off":true' "GET /api/app-lock defaults to locking on screen off"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: $COOKIE" -d '{"lock_on_screen_off":false}' "$URL/api/app-lock"); check 403 "$code" "POST /api/app-lock without CSRF is 403"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"lock_on_screen_off":false}' "$URL/api/app-lock" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"lock_on_screen_off":false' "POST /api/app-lock saves off"
curl -s -H "Cookie: $COOKIE" "$URL/api/app-lock" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"lock_on_screen_off":false' "GET /api/app-lock returns the saved value"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"lock_on_screen_off":"nope"}' "$URL/api/app-lock" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"error"' "POST /api/app-lock rejects a non-boolean"
curl -s -H "Cookie: $COOKIE" "$URL/api/app-update" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"configured":true,"source":"gabara88/gabara-z0-android"' "GET /api/app-update defaults to the project GitHub repository on a fresh base"
contains "$(cat "$BASE/r.json")" '"auto":true' "automatic update checks are on by default"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: $COOKIE" -d '{"source":"owner/repo"}' "$URL/api/app-update/source"); check 403 "$code" "POST /api/app-update/source without CSRF is 403"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"source":"https://evil.example/owner/repo"}' "$URL/api/app-update/source" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" 'GitHub repository URL' "update source rejects non-GitHub hosts"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"source":"https://github.com/gabara88/gabara-z0-android"}' "$URL/api/app-update/source" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"configured":true' "update source accepts a GitHub repository URL"
contains "$(cat "$BASE/r.json")" '"source":"gabara88/gabara-z0-android"' "update source is normalised to OWNER/REPO"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"auto":false}' "$URL/api/app-update/auto" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"auto":false' "automatic update checks can be turned off"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"auto":true}' "$URL/api/app-update/auto" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"auto":true' "automatic update checks can be turned back on"
if [ -f "$UPD" ]; then
  code=$(curl -s -m 45 -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{}' -o "$BASE/updcheck.json" -w '%{http_code}' "$URL/api/app-update/check"); check 200 "$code" "Check for Updates runs the bundled updater and returns 200"
  contains "$(cat "$BASE/updcheck.json")" '"configured":true' "app-update check reports the configured state"
  contains "$(cat "$BASE/updcheck.json")" '"source":"gabara88/gabara-z0-android"' "app-update report carries the configured source"
  contains "$(cat "$BASE/updcheck.json")" '"report":{' "app-update check wrote a report"
  contains "$(cat "$BASE/run/app-updates.json" 2>/dev/null)" '"current"' "updater report includes the installed version field"
  contains "$(cat "$BASE/run/app-updates.json" 2>/dev/null)" '"ok":' "updater report states whether the check succeeded"
  rm -f "$BASE/run/app-updates.json"
else
  bad "host z0-updater built" "not found at $UPD"
fi
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"source":""}' "$URL/api/app-update/source" -o "$BASE/r.json"; contains "$(cat "$BASE/r.json")" '"configured":false' "clearing the source returns to 'Update source not configured'"
code=$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d '{"action":"stop-all"}' -o "$BASE/r.json" -w '%{http_code}' "$URL/api/control"); check 200 "$code" "stop-all control action accepted"
check "stop-all" "$(tr -d '\r\n' < "$BASE/run/ctl" 2>/dev/null)" "stop-all action written to run/ctl"
rm -f "$BASE/run/ctl"

# 11c. WP2 C3 (F025/F026/F077/F135/F050/F060): latest prune line decides the error, tri-state
# hole-punch probe (bool or null, never a string), running policy unknown without a z0d, saver
# state shape and the cache-failure flag.
mkdir -p "$BASE/logs"
printf 'z0d: boot\nz0d: proof pruning: disk error\nz0d: dropped the proofs of 10 stored blocks (5 MiB reclaimed)\n' > "$BASE/logs/z0d.log"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_c3a.json"
contains "$(cat "$BASE/status_c3a.json")" '"last_prune_error":null' "C3: prune error followed by a successful pass clears last_prune_error"
contains "$(cat "$BASE/status_c3a.json")" '"last_prune_event":"z0d: dropped the proofs of 10 stored blocks (5 MiB reclaimed)"' "C3: last_prune_event is the success line"
printf 'z0d: boot\nz0d: dropped the proofs of 10 stored blocks (5 MiB reclaimed)\nz0d: proof pruning: disk error\n' > "$BASE/logs/z0d.log"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_c3b.json"
contains "$(cat "$BASE/status_c3b.json")" '"last_prune_error":"z0d: proof pruning: disk error"' "C3: a later prune error is reported as last_prune_error"
contains "$(cat "$BASE/status_c3b.json")" '"prune_events_in_log":2' "C3: both prune lines are counted"
printf 'z0d: boot\nz0d: dropped the proofs of 5 stored blocks but the file system released no space\n' > "$BASE/logs/z0d.log"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_c3c.json"
contains "$(cat "$BASE/status_c3c.json")" '"last_prune_error":"z0d: dropped the proofs of 5 stored blocks but the file system released no space"' "C3: 'released no space' is the latest prune error"
# WP2 C3 fix (F026 review): the startup statements fill line is not a proof-pruning success and
# must not clear a standing prune error after a restart.
printf 'z0d: boot\nz0d: proof pruning: disk error\nz0d: statements index: 3 blocks added\n' > "$BASE/logs/z0d.log"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_c3f.json"
contains "$(cat "$BASE/status_c3f.json")" '"last_prune_error":"z0d: proof pruning: disk error"' "C3 fix: the startup statements fill line does not clear a standing prune error"
rm -f "$BASE/logs/z0d.log"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_c3d.json"
ST3="$(cat "$BASE/status_c3d.json")"
if printf '%s' "$ST3" | grep -qE '"punch_supported":(true|false|null)'; then ok "C3: storage.punch_supported is a boolean or null (never a string)"; else bad "C3 punch tri-state" "$(printf '%s' "$ST3" | grep -o '"punch_supported":[^,]*')"; fi
contains "$ST3" '"punch_supported_unknown":' "C3: storage.punch_supported_unknown flag present"
contains "$ST3" '"prune_running_known":false' "C3: prune_running_known false without a running z0d"
contains "$ST3" '"prune_running_source":"unavailable"' "C3: prune_running_source unavailable without a running z0d"
contains "$ST3" '"prune_running_cache_failed":false' "C3: prune_running_cache_failed false by default"
contains "$ST3" '"eligible_height":null' "C3: eligible_height null while the tip is unknown (no z0d)"
contains "$ST3" '"core_replay_active":false' "C3: core_replay_active false without a z0d (the log replay detector needs a z0d pid)"
contains "$ST3" '"last_prune_error":null' "C3: no prune lines -> last_prune_error null"
if printf '%s' "$ST3" | grep -qE '"storage_saver":\{"state":"(active|waiting|pending|disabled|error)"'; then ok "C3: storage_saver.state is one of the five displayed states"; else bad "C3 storage_saver state" "$(printf '%s' "$ST3" | grep -o '"storage_saver":{"state":"[^"]*"')"; fi

# 11d. WP3 (F004/F005/F033/F035/F036/F087/F088/F089): miner config validation (documented z0
# mainnet address format, https-only pool site, 45 °C limit ceiling), the saved-vs-active miner
# fields, the one-shot want flag from run/miner.want, hashrate freshness and the classic page.
VALID_ADDR="$(tr -d '\r\n' < "$ROOT/tests/ui/fixtures/address-valid.txt")"
VALID_ADDR2="$(tr -d '\r\n' < "$ROOT/tests/ui/fixtures/address-valid2.txt")"
BADCHK_ADDR="$(tr -d '\r\n' < "$ROOT/tests/ui/fixtures/address-badcheck.txt")"
post_miner() { curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -d "$1" "$URL/api/miner/config"; }
rm -f "$BASE/run/miner.json"
R="$(post_miner '{"address":"hello","pool_site":"https://pool.z0.network"}')"
contains "$R" '"error"' "F033: POST /api/miner/config rejects the invalid address 'hello'"
contains "$R" 'not a z0 mainnet address' "F033: the invalid-address error is clear (not a z0 mainnet address)"
R="$(post_miner '{"address":"z0t1qqqqqq","pool_site":"https://pool.z0.network"}')"
contains "$R" 'test-network' "F033: a test-network z0t1 address is refused with the test-network message"
R="$(post_miner "{\"address\":\"${VALID_ADDR:0:200}\",\"pool_site\":\"https://pool.z0.network\"}")"
contains "$R" 'not a complete z0 mainnet address' "F033: a truncated z01 address is refused"
R="$(post_miner "{\"address\":\"$BADCHK_ADDR\",\"pool_site\":\"https://pool.z0.network\"}")"
contains "$R" 'checksum' "F033: a z01 address with a wrong checksum is refused"
if [ -f "$BASE/run/miner.json" ]; then bad "F033: rejected saves store nothing" "run/miner.json exists"; else ok "F033: rejected saves store nothing"; fi
R="$(post_miner "{\"address\":\"$VALID_ADDR\",\"pool_site\":\"http://pool.example\"}")"
contains "$R" 'must start with https://' "F087: an http:// pool site is refused (https-only)"
contains "$R" '"error"' "F087: the http:// refusal is an error response"
if [ -f "$BASE/run/miner.json" ]; then bad "F087: a refused http save stores nothing" "run/miner.json exists"; else ok "F087: a refused http save stores nothing"; fi
R="$(post_miner "{\"address\":\"$VALID_ADDR\",\"pool_site\":\"https://\",\"rig\":\"tab-a11\",\"cpu_workers\":8,\"temp_limit_c\":60,\"charging_only\":true}")"
contains "$R" 'must start with https://' "F087: a bare https:// pool site is refused"
R="$(post_miner "{\"address\":\"$VALID_ADDR\",\"pool_site\":\"https://pool.example\",\"rig\":\"tab-a11\",\"cpu_workers\":8,\"temp_limit_c\":60,\"charging_only\":true}")"
contains "$R" '"ok":true' "F033/F087: a valid z01 address (2873 chars, valid checksum) with https:// is accepted"
contains "$R" '"temp_limit_c":45' "F035: temp_limit_c 60 is clamped to the 45 °C hard ceiling"
contains "$(cat "$BASE/run/miner.json")" "\"address\":\"$VALID_ADDR\"" "the valid config is stored in run/miner.json"
# WP3 review fix (F033): mixed case is refused; an all-upper address (the Receive QR form) is
# accepted and stored in canonical lower case — z0-miner's "z01" prefix check is case-sensitive.
UPPER_ADDR="$(printf '%s' "$VALID_ADDR" | tr 'a-z' 'A-Z')"
R="$(post_miner "{\"address\":\"Z01${VALID_ADDR:3}\",\"pool_site\":\"https://pool.z0.network\"}")"
contains "$R" 'mixes upper and lower case' "F033 fix: a mixed-case reward address is refused"
R="$(post_miner "{\"address\":\"$UPPER_ADDR\",\"pool_site\":\"https://pool.example\",\"rig\":\"tab-a11\",\"cpu_workers\":8,\"temp_limit_c\":60,\"charging_only\":true}")"
contains "$R" '"ok":true' "F033 fix: an all-upper reward address (Receive QR form) is accepted"
if grep -Fq "\"address\":\"$VALID_ADDR\"" "$BASE/run/miner.json" && ! grep -Fq "$UPPER_ADDR" "$BASE/run/miner.json"; then ok "F033 fix: the all-upper address is stored in canonical lower case (passes z0-miner's z01 check)"; else bad "F033 fix upper stored lower" "$(head -c 120 "$BASE/run/miner.json" 2>/dev/null)"; fi
# F088: the Performance profile's miner thread cap is reported as the effective workers.
printf '{"profile":"low","poll_secs":null,"reduce_anim":false,"miner_max_workers":null}' > "$BASE/run/perf.json"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_wp3a.json"
SW3="$(cat "$BASE/status_wp3a.json")"
contains "$SW3" '"temp_limit_effective":45' "F035: status reports the effective 45 °C limit"
contains "$SW3" '"effective_workers":1' "F088: status reports the effective CPU workers capped by profile low (8 configured -> 1)"
contains "$SW3" '"perf_cap":1' "F088: status reports the profile cap"
contains "$SW3" '"perf_profile":"low"' "F088: status names the capping profile"
contains "$SW3" '"configured":true' "F089: miner.configured is true once run/miner.json carries a reward address"
contains "$SW3" '"active":null' "F005: miner.active is null while no miner process runs"
contains "$SW3" '"pending_restart":false' "F005: no restart is pending without a running miner"
contains "$SW3" '"miner_config_pending_restart":false' "F005: top-level miner_config_pending_restart false without a running miner"
rm -f "$BASE/run/perf.json"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_wp3b.json"
SW3B="$(cat "$BASE/status_wp3b.json")"
contains "$SW3B" '"effective_workers":8' "F088: without a profile cap the effective workers equal the configured 8"
contains "$SW3B" '"perf_cap":null' "F088: no profile cap -> perf_cap null"
# F004 (D2 one-shot want): run/miner.want is the live source of miner.want; without it a stale
# manager.state pause is not reported as enabled/paused.
NOWW=$(date +%s)
printf '{"updated":%s}' "$NOWW" > "$BASE/run/manager.state"
: > "$BASE/run/miner.want"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_wp3c.json"
contains "$(cat "$BASE/status_wp3c.json")" '"want":true' "F004: status miner.want is true while run/miner.want exists"
rm -f "$BASE/run/miner.want"
printf '{"updated":%s,"miner_state":{"want":true,"paused":true,"reason":"not_charging","detail":"not charging (charging-only mining)","paused_since":%s,"rate_limited":false}}' "$NOWW" "$NOWW" > "$BASE/run/manager.state"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_wp3d.json"
SW3D="$(cat "$BASE/status_wp3d.json")"
contains "$SW3D" '"want":false' "F004: without run/miner.want status miner.want is false even when manager.state still says want"
contains "$SW3D" '"paused":false' "F004: without run/miner.want the stale guard pause is cleared (paused false)"
contains "$SW3D" '"paused_reason":null' "F004: without run/miner.want paused_reason is null"
rm -f "$BASE/run/manager.state"
# WP3 review fix (F035): negative telemetry in manager.state (thermal/battery_temp -1 before the
# first sample) is reported as null ("—" in the UI), never -1 °C.
printf '{"updated":%s,"thermal":-1,"battery_temp":-1.0,"free_mb":-1}' "$NOWW" > "$BASE/run/manager.state"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_wp3f.json"
SW3F="$(cat "$BASE/status_wp3f.json")"
contains "$SW3F" '"thermal_status":null' "F035 fix: manager.state thermal -1 is reported as thermal_status null (not -1)"
contains "$SW3F" '"battery_temp_c":null' "F035 fix: manager.state battery_temp -1.0 is reported as battery_temp_c null (not -1 °C)"
rm -f "$BASE/run/manager.state"
# F036: with the miner not running, an old hashrate in logs/miner.log is never reported (shares
# stay readable as the last run's counters).
printf '[2020-01-01T00:00:00Z INFO  z0_miner::miner::cli] 240.50 KH/s (avg 238.75 KH/s, up 600s) | shares sent 12 ok 12 bad 0 | quantus blocks 0 | z0 blocks 0\n' > "$BASE/logs/miner.log"
curl -s -H "Cookie: $COOKIE" "$URL/api/status" -o "$BASE/status_wp3e.json"
SW3E="$(cat "$BASE/status_wp3e.json")"
contains "$SW3E" '"hashrate_mh":null' "F036: a stopped miner never reports the old hashrate (hashrate_mh null)"
contains "$SW3E" '"shares_sent":12' "F036: the last run's share counters are kept for the 'last run' labels"
contains "$SW3E" '"hashrate_fresh":false' "F036: hashrate_fresh is false for a stopped miner"
rm -f "$BASE/logs/miner.log"
# F089: the classic page names run/miner.json (not the legacy run/miner.args) and formats the
# hashrate with the adaptive H/s-KH/s-MH/s helper.
curl -s -H "Cookie: $COOKIE" "$URL/classic" -o "$BASE/classic.html"
CL="$(cat "$BASE/classic.html")"
contains "$CL" 'yes (run/miner.json)' "F089: classic Configured row names run/miner.json"
if printf '%s' "$CL" | grep -q 'run/miner.args'; then bad "F089: classic no longer labels the config source run/miner.args" "found run/miner.args"; else ok "F089: classic no longer labels the config source run/miner.args"; fi
contains "$CL" 'function fmtHr(' "F089: classic formats hashrate adaptively (fmtHr)"
contains "$CL" 'KH/s' "F089: classic hashrate helper switches to KH/s"
contains "$CL" 'enabled — paused' "F089: classic miner card shows the enabled/paused state"
contains "$CL" 'pending — press Restart on the Mining page to apply' "F089: classic miner card shows pending-restart saved changes"
if [ -e "$BASE/run/miner.args" ]; then bad "F089: no legacy miner.args needed" "run/miner.args exists"; else ok "F089: the configured flag does not depend on a legacy run/miner.args file"; fi
rm -f "$BASE/run/miner.json"

# 11e. WP4 (F141/F144/F145/F147/F148): tiny wallet-busy probe, update-pending marker, stale report
# source, install outcome in /api/app-update.
code=$(curl -s -o /dev/null -w '%{http_code}' "$URL/api/wallet/busy"); check 401 "$code" "WP4 F148: GET /api/wallet/busy requires auth"
curl -s -H "Cookie: $COOKIE" "$URL/api/wallet/busy" -o "$BASE/wbusy0.json"
WB0="$(cat "$BASE/wbusy0.json")"
contains "$WB0" '"busy":false' "WP4 F148: idle wallet probe reports busy false"
contains "$WB0" '"busy_job":null' "WP4 F148: idle wallet probe reports busy_job null"
contains "$WB0" '"busy_name":null' "WP4 F148: idle wallet probe reports busy_name null"
contains "$WB0" '"update_pending":false' "WP4 F148: idle wallet probe reports update_pending false"
contains "$WB0" '"update_pending_id":null' "WP4 F147 review: idle wallet probe reports update_pending_id null"
TT=$(curl -s -o /dev/null -w '%{time_total}' -H "Cookie: $COOKIE" "$URL/api/wallet/busy")
if awk -v t="$TT" 'BEGIN { exit !(t < 2.0) }'; then ok "WP4 F148: busy probe answers from memory (${TT}s < 2s)"; else bad "WP4 F148: busy probe too slow" "${TT}s"; fi
mkdir -p "$BASE/run"; printf '1700000000\n' > "$BASE/run/update.pending"
curl -s -H "Cookie: $COOKIE" "$URL/api/wallet/busy" -o "$BASE/wbusy1.json"; contains "$(cat "$BASE/wbusy1.json")" '"update_pending":true' "WP4 F147: busy probe reports update_pending true with the marker"
contains "$(cat "$BASE/wbusy1.json")" '"update_pending_id":"1700000000"' "WP4 F147 review: busy probe echoes the marker content as update_pending_id"
printf 'nonce-api-smoke\nsecond\n' > "$BASE/run/update.pending"
contains "$(curl -s -H "Cookie: $COOKIE" "$URL/api/wallet/busy")" '"update_pending_id":"nonce-api-smoke"' "WP4 F147 review: update_pending_id is the first trimmed marker line (the install guard's nonce)"
printf '1700000000\n' > "$BASE/run/update.pending"
contains "$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"cmd":"bonds","args":{}}' "$URL/api/wallet/cmd")" 'an app update is pending' "WP4 F147: wallet CLI jobs are refused while an update is pending"
contains "$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"method":"transfer","params":{}}' "$URL/api/wallet/rpc")" 'an app update is pending' "WP4 F147: signing wallet RPC transfers are refused while an update is pending"
contains "$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"action":"start","consent":true}' "$URL/api/wallet/daemon")" 'an app update is pending' "WP4 F147: staking daemon start is refused while an update is pending"
contains "$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"method":"get_balance","params":{}}' "$URL/api/wallet/rpc")" 'wallet is locked' "WP4 F147: read-only wallet RPC is not refused for the pending update (normal lock refusal)"
rm -f "$BASE/run/update.pending"
curl -s -H "Cookie: $COOKIE" "$URL/api/wallet/busy" -o "$BASE/wbusy2.json"; contains "$(cat "$BASE/wbusy2.json")" '"update_pending":false' "WP4 F147: clearing the marker restores update_pending false"
contains "$(cat "$BASE/wbusy2.json")" '"update_pending_id":null' "WP4 F147 review: clearing the marker restores update_pending_id null"
contains "$(curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"cmd":"bonds","args":{}}' "$URL/api/wallet/cmd")" 'wallet is locked' "WP4 F147: after the marker is cleared commands fail on the normal lock check"
contains "$(curl -s -H "Cookie: $COOKIE" "$URL/api/app-update")" '"install":null' "WP4 F144: /api/app-update exposes install null before any install result"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"source":"owner/repo"}' "$URL/api/app-update/source" -o "$BASE/r.json"
printf '{"ok":true,"source":"other/repo","update_available":true}\n' > "$BASE/run/app-updates.json"
printf '{"ok":false,"status":3,"status_name":"cancelled","message":"Installation aborted by user","text":"The update was not installed — cancelled or aborted before completion.","at":1700000000}\n' > "$BASE/run/app-update-install.json"
AP="$(curl -s -H "Cookie: $COOKIE" "$URL/api/app-update")"
contains "$AP" '"report":null' "WP4 F145: a report whose source differs from the configured source is stale (not served)"
contains "$AP" '"install":{' "WP4 F144: the install outcome is served in /api/app-update"
contains "$AP" '"status_name":"cancelled"' "WP4 F144: the install outcome carries the receiver status name"
printf '{"ok":true,"source":"owner/repo","update_available":false}\n' > "$BASE/run/app-updates.json"
contains "$(curl -s -H "Cookie: $COOKIE" "$URL/api/app-update")" '"source":"owner/repo"' "WP4 F145: a report for the current source is served"
rm -f "$BASE/run/app-update-install.json" "$BASE/run/app-updates.json"
curl -s -H "Cookie: $COOKIE" -H "X-Z0-CSRF: $CSRF" -H 'Content-Type: application/json' -d '{"source":""}' "$URL/api/app-update/source" -o "$BASE/r.json"

# 12. logout invalidates the session (the device token cookie keeps working — WebView bridge)
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: $COOKIE" "$URL/logout"); check 303 "$code" "logout redirects"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: $COOKIE" "$URL/api/status"); check 401 "$code" "session invalid after logout"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: z0dash=$TOKEN" "$URL/api/status"); check 200 "$code" "device token cookie still valid after browser logout"

# 13. remembered sessions survive a dashboard restart; token regenerates and invalidates the old one
code=$(curl -s -D "$H2" -o /dev/null -w '%{http_code}' --data-urlencode "token=$TOKEN" "$URL/login"); check 303 "$code" "second login redirects (remembered-session setup)"
SID2=$(grep -i '^set-cookie: z0dash=' "$H2" | sed 's/.*z0dash=\([^;]*\).*/\1/' | tr -d '\r')
if [ -n "$SID2" ] && [ ${#SID2} -eq 64 ]; then ok "session id is 256-bit (64 hex chars)"; else bad "session id strength" "${#SID2} chars"; fi
COOKIE2="z0dash=$SID2"
kill $PID 2>/dev/null; command -v taskkill >/dev/null 2>&1 && taskkill //F //PID $PID >/dev/null 2>&1
wait $PID 2>/dev/null
"$BIN" --base "$WBASE" --listen "127.0.0.1:$PORT" >>"$BASE/server.log" 2>&1 &
PID=$!
for i in $(seq 1 50); do curl -s -o /dev/null -m 2 "$URL/api/status" && break; sleep 0.2; done
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: $COOKIE2" "$URL/api/status"); check 200 "$code" "remembered session survives a dashboard restart"
contains "$(cat "$BASE/server.log")" "restored 1 remembered browser session" "dashboard reports the restored session on start"
contains "$(cat "$BASE/run/dashboard-sessions.json")" "\"h\":" "persisted sessions store hashes, not raw cookies"
if grep -q "$SID2" "$BASE/run/dashboard-sessions.json"; then bad "session file privacy" "raw session id found in dashboard-sessions.json"; else ok "raw session id is not written to disk"; fi
check "$TOKEN" "$(tr -d '\r\n' < "$BASE/run/dashboard-token")" "device token is preserved across the restart"
curl -s -H "Cookie: $COOKIE2" "$URL/" -o "$BASE/app2.html"
CSRF2=$(grep -o 'name="csrf" content="[^"]*"' "$BASE/app2.html" | sed 's/.*content="\([^"]*\)".*/\1/')
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: $COOKIE2" -d '{}' "$URL/api/auth/regenerate"); check 403 "$code" "regenerate without CSRF is 403"
code=$(curl -s -D "$H3" -o "$BASE/regen.json" -w '%{http_code}' -H "Cookie: $COOKIE2" -H "X-Z0-CSRF: $CSRF2" -d '{}' "$URL/api/auth/regenerate"); check 200 "$code" "regenerate with CSRF returns 200"
contains "$(cat "$BASE/regen.json")" '"ok":true' "regenerate reports ok"
contains "$(cat "$BASE/regen.json")" '"token_bits":256' "regenerate reports a 256-bit token"
contains "$(cat "$BASE/regen.json")" '"sessions_invalidated":true' "regenerate reports sessions invalidated"
grep -qi '^set-cookie: z0dash=' "$H3" && ok "regenerate sets a fresh session cookie for the caller" || bad "regenerate cookie" "no Set-Cookie in response"
SID3=$(grep -i '^set-cookie: z0dash=' "$H3" | sed 's/.*z0dash=\([^;]*\).*/\1/' | tr -d '\r')
NEWTOKEN="$(tr -d '\r\n' < "$BASE/run/dashboard-token")"
if [ ${#NEWTOKEN} -eq 64 ] && [ "$NEWTOKEN" != "$TOKEN" ]; then ok "regenerate wrote a new 256-bit token to the token file"; else bad "new token" "len ${#NEWTOKEN}"; fi
if grep -q "$NEWTOKEN" "$BASE/regen.json"; then bad "regenerate response privacy" "new token returned in JSON body"; else ok "regenerate response does not echo the new token"; fi
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: $COOKIE2" "$URL/api/status"); check 401 "$code" "old session is invalid after regenerate"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: $COOKIE" "$URL/api/status"); check 401 "$code" "logged-out session stays invalid after regenerate"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: z0dash=$TOKEN" "$URL/api/status"); check 401 "$code" "old device token is invalid after regenerate"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: z0dash=$NEWTOKEN" "$URL/api/status"); check 200 "$code" "new device token works after regenerate"
code=$(curl -s -o /dev/null -w '%{http_code}' -H "Cookie: z0dash=$SID3" "$URL/api/status"); check 200 "$code" "fresh session from regenerate works"
curl -s -H "Cookie: z0dash=$NEWTOKEN" "$URL/api/auth/token" -o "$BASE/tok2.json"; contains "$(cat "$BASE/tok2.json")" "\"token\":\"$NEWTOKEN\"" "token endpoint returns the regenerated token"

echo
echo "API smoke: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
