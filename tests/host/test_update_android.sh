#!/usr/bin/env bash
# WP4 host tests for scripts/update_android.sh (F028 F029 F040 F041 F042 F099 + WP4 review fixes:
# staking-daemon exclusion, --graceful restore on a guard refusal, stderr progress, faithful
# busy-probe model with forward/52/56/7/token rules, /api/status fallback on 404, --build with
# Z0_RELEASE=1 refused early, --help range) — no adb device, no tablet, no network. Two approaches:
#   1) the script's functions are extracted into a temp file and sourced with stub device
#      functions (dev / rpc / dev_sha / curl / apk_*, a fake clock `sleep` that advances SECONDS)
#      so deploy(), wait_healthy_running(), wait_healthy_stopped(), replay_state(),
#      wallet_procs(), wallet_busy_probe() and wallet_guard() run for real against a synthetic
#      device state (a text "APK" carries code=/ver=/z0dsha=/debug=);
#   2) the whole script runs in check mode with a fake `curl` on PATH to prove F099 (an
#      unreachable/HTTP-error/non-Atom/empty feed is "check failed for <repo>" + non-zero exit,
#      never "Everything up to date"), and --help / --build refusal runs with no device.
# The F028 replay tests are deterministic: the replay stub only prints valid progress (< 100%)
# and the fake clock advances 1 s per `sleep`, so the simulated wait passes the nominal timeout
# on any host (removing the deadline-extension lines makes them fail; see WP4-fix-notes.txt).
# The simulated clock is also frozen (`unset SECONDS` after the fake sleep): bash's SECONDS is a
# real-time clock, so a live one let host load (e.g. two clean Rust builds) eat a whole timeout
# inside a single poll iteration and fail the rollback health wait intermittently.
# Usage: bash tests/host/test_update_android.sh
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRIPT="$ROOT/scripts/update_android.sh"
TMP="$(mktemp -d 2>/dev/null || { mkdir -p "$ROOT/logs/update-android-test"; echo "$ROOT/logs/update-android-test"; })"
pass=0; fail=0
ok() { pass=$((pass + 1)); echo "ok   - $1"; }
bad() { fail=$((fail + 1)); echo "FAIL - $1"; }
check() { # <desc> <want> <got>
  if [ "$2" = "$3" ]; then ok "$1"; else bad "$1 (want [$2] got [$3])"; fi
}
has() { # <desc> <text> <substr>
  case "$2" in *"$3"*) ok "$1" ;; *) bad "$1 (missing [$3] in: $(printf '%s' "$2" | tr '\n' ' ' | cut -c1-260))" ;; esac
}
lacks() {
  case "$2" in *"$3"*) bad "$1 (unexpected [$3])" ;; *) ok "$1" ;; esac
}

if bash -n "$SCRIPT"; then ok "update_android.sh parses (bash -n)"; else bad "update_android.sh has a syntax error"; fi

# ---------------------------------------------------------------- static contract checks
# Filter comments once and match with a shell pattern. No early-exit consumer sits downstream of
# grep under `set -o pipefail`: a `grep -q` consumer that closes the pipe on its first match can
# make the upstream `grep -v` die with SIGPIPE, which reports present code as missing
# intermittently on CI runners.
NOCOMMENTS="$(grep -v '^[[:space:]]*#' "$SCRIPT")"
code_has() { case "$NOCOMMENTS" in *"$1"*) ok "$2" ;; *) bad "$2 (missing code [$1])" ;; esac; }
code_has 'apk_is_debuggable "$apk"' "F029: deploy refuses a non-debuggable candidate via apk_is_debuggable"
code_has 'run_as_available' "F029: deploy checks adb shell run-as availability up front"
code_has 'needs a debuggable' "F029: refusal message says the verified flow needs a debuggable build"
code_has 'wallet_guard "pre-install"' "F042: wallet-busy guard runs before the install steps"
code_has 'wallet_guard "install"' "F042: wallet-busy guard is re-checked right before pm install"
code_has 'ps -A' "F042: wallet process check reads adb shell ps"
code_has '/api/wallet/busy' "F042/F148: wallet busy guard uses the tiny /api/wallet/busy probe"
case "$NOCOMMENTS" in *'--force'*) ok "F042: --force option exists (overrides only an unreadable busy state)" ;; *) bad "F042: --force option missing" ;; esac
case "$NOCOMMENTS" in *'--apk'*) ok "F040: --apk override exists" ;; *) bad "F040: --apk override missing" ;; esac
code_has 'rm -f "$BUILT" "$BUILT.sha256" "$BUILT.idsig"' "F040: --build removes the stale output of this build type first"
code_has 'apk_mtime' "F040: --build verifies the candidate was produced by this build (mtime)"
code_has 'Z0_RELEASE="$REL" bash "$ROOT/scripts/build_apk.sh"' "F040: --build passes Z0_RELEASE to build_apk.sh"
code_has 'deploy "$APK"' "F040: --build deploys the selected candidate (not a hard-coded z0node.apk)"
lacks "F040: no hard-coded debug APK path in the --build deploy" "$(grep -v '^[[:space:]]*#' "$SCRIPT")" 'deploy "$ROOT/dist/apk/z0node.apk"'
code_has 'check failed for' "F099: check mode reports failed feeds"
code_has 'latest_tag z0-Network/z0' "F099: each feed fetch result is captured"
code_has 'replaying_now' "F028: wait_healthy_running is replay-aware"
code_has 'wait_healthy_stopped' "F041: stopped/low-storage/user-stopped installs verify without RPC"
code_has 'run/low_storage.flag' "F041: low-storage hold flag is detected"
code_has 'run/user-stopped' "F041: user-stopped marker is detected"
# WP4 review fixes
code_has '/proc/$pid/cmdline' "review #1: wallet_procs reads /proc/<pid>/cmdline to tell the staking daemon from a wallet job"
code_has 'NR > 1 && $0 == "staking-daemon"' "review #1: only an exact staking-daemon argument marks a z0-wallet process as the daemon"
code_has 'the node stopped by --graceful before the install was started again' "review #2: an install-stage guard refusal starts a --graceful-stopped node again"
code_has 'log() { echo "[$(date +%H:%M:%S)] $*" >&2; }' "review #5: replay progress is logged to stderr (not swallowed by the verdict capture)"
code_has 'if ! "$ADB" forward "tcp:$port" tcp:8080' "review #6: a failed adb forward is unknown (fail closed)"
code_has '52|56) return 0' "review #6: curl 52/56 through a working adb forward means the dashboard is not listening => idle"
code_has 'dashboard busy probe failed (curl exit 7 through a working adb forward)' "review #6: curl exit 7 with a working forward is unknown, not idle"
code_has 'dashboard token file is empty or unreadable' "review #6: an empty/unreadable token is unknown, not idle"
code_has '/api/status' "review #7: HTTP 404 from a pre-WP4 dashboard falls back to /api/status"
code_has '--build with Z0_RELEASE=1 builds the non-debuggable release APK' "review #8: --build with Z0_RELEASE=1 is refused before building"
code_has "awk 'NR > 1 { if (\$0 !~ /^#/) exit; print }'" "review #9: --help prints the whole leading comment header dynamically (not sed 2,55p)"

# ---------------------------------------------------------------- extract functions
awk '
  /^[A-Za-z_][A-Za-z0-9_]*\(\) \{/ {
    f = 1; depth = 0
  }
  f {
    print
    line = $0
    o = gsub(/\{/, "{", line)
    c = gsub(/\}/, "}", line)
    depth += o - c
    if (depth <= 0 && o + c > 0) { f = 0; print "" }
  }
' "$SCRIPT" > "$TMP/funcs.sh"
if grep -q '^deploy() {' "$TMP/funcs.sh" && grep -q '^wait_healthy_running() {' "$TMP/funcs.sh" && grep -q '^wait_healthy_stopped() {' "$TMP/funcs.sh" && grep -q '^wallet_busy_probe() {' "$TMP/funcs.sh" && grep -q '^wallet_procs() {' "$TMP/funcs.sh"; then
  ok "script functions extracted for behavioural tests"
else
  bad "function extraction incomplete"
fi
# shellcheck disable=SC1090
. "$TMP/funcs.sh"
SCRIPT_LOG_DEF="$(declare -f log)"   # the real log() (stderr progress) for the review #5 test

# ---------------------------------------------------------------- synthetic device
ST="$TMP/dev"
export STUB_DEVICE="$ST"
mkdir -p "$ST/files/z0/run" "$ST/files/z0/logs" "$ST/files/z0/data/voter" "$ST/files/z0/bin" "$ST/tmp" "$TMP/bin" "$TMP/backups"

cat > "$TMP/fake-adb" <<'EOF'
#!/usr/bin/env bash
ST="${STUB_DEVICE:?}"
case "$1" in
  exec-out)
    shift
    if [ "$1" = "cat" ]; then cat "$ST/installed.apk" 2>/dev/null
    elif [ "$1" = "run-as" ]; then f="$ST/${@: -1}"; [ -f "$f" ] && cat "$f"
    fi ;;
  push)
    mkdir -p "$ST/tmp"
    [ -f "$2" ] && cp "$2" "$ST/tmp/$(basename "$3")" ;;
  forward)
    case "$2" in
      --remove) exit 0 ;;
    esac
    [ "${FAKE_FORWARD_FAIL:-0}" = "1" ] && exit 1
    exit 0 ;;
  shell) exit 0 ;;
esac
exit 0
EOF
chmod +x "$TMP/fake-adb"

# apk_version / apk_is_debuggable / apk_asset_sha / apksigner over the text "APK" format
apk_field() { sed -n "s/^$2=//p" "$1" 2>/dev/null | head -1; }
apk_version() { echo "$(apk_field "$1" code) $(apk_field "$1" ver)"; }
apk_is_debuggable() { [ "$(apk_field "$1" debug)" = "1" ]; }
apksigner() { return 0; }
apk_asset_sha() { apk_field "$1" z0dsha; }
unzip() { return 1; }
date() { command date "$@"; }
# Fake clock: no real sleeping; simulated time (bash SECONDS, 1 s granularity) advances by the
# requested number of seconds so the F028 deadline tests are deterministic on any host speed.
sleep() { local d="${1:-1}"; case "$d" in ''|*[!0-9]*) d=1 ;; esac; SECONDS=$((SECONDS + d)); }
# Freeze bash's real-time clock: a live SECONDS also counts real elapsed time, so under host load
# (e.g. two clean Rust builds) one poll iteration can eat the whole timeout and a healthy candidate
# fails its rollback verification (2 s budget = HEALTH_TIMEOUT 3 minus one fake sleep). After
# `unset`, SECONDS loses its special auto-advancing property and is a plain counter advanced ONLY
# by the fake sleep() above; deadlines then depend on iteration counts, not on host speed.
unset SECONDS
SECONDS=0
log() { echo "[log] $*"; }

install_apk_from() {
  local f="$1"
  if [ -n "${INSTALL_RESULT:-}" ] && [ "$INSTALL_RESULT" != "Success" ]; then echo "$INSTALL_RESULT"; return 0; fi
  apk_field "$f" code > "$ST/version_code"
  apk_field "$f" ver > "$ST/version_name"
  apk_field "$f" z0dsha > "$ST/bin_z0d_sha"
  if [ "$(apk_field "$f" fail)" = "1" ]; then
    printf 'service created\nstart z0d failed\n' >> "$ST/files/z0/logs/service.log"
  else
    case "${INSTALL_BEHAVIOR:-none}" in
      service) echo 777 > "$ST/pid_dash"; printf '{"complete":true,"code":%s}\n' "$(cat "$ST/version_code")" > "$ST/files/z0/run/migration-v3.json" ;;
      low) echo 777 > "$ST/pid_dash" ;;
    esac
    printf 'service created\nz0d running pid 55\n' >> "$ST/files/z0/logs/service.log"
  fi
  echo "Success"
}

dev() {
  local a="$*" _p
  case "$a" in
    "pidof z0d") [ -f "$ST/pid_z0d" ] && cat "$ST/pid_z0d"; return 0 ;;
    "pidof z0-voter") [ -f "$ST/pid_voter" ] && cat "$ST/pid_voter"; return 0 ;;
    "pidof z0-dashboard") [ -f "$ST/pid_dash" ] && cat "$ST/pid_dash"; return 0 ;;
    "pm path $PKG") echo "package:/data/app/$PKG/base.apk" ;;
    "dumpsys package $PKG") printf '  Package [%s]:\n    versionCode=%s minSdk=28 targetSdk=28\n    versionName=%s\n' "$PKG" "$(cat "$ST/version_code" 2>/dev/null || echo 33)" "$(cat "$ST/version_name" 2>/dev/null || echo 3.0.3)" ;;
    "pm install -r /data/local/tmp/z0node-update.apk") install_apk_from "$ST/tmp/z0node-update.apk" ;;
    "pm install -r -d /data/local/tmp/z0node-rollback.apk") install_apk_from "$ST/tmp/z0node-rollback.apk" ;;
    "ps -A") cat "$ST/ps" 2>/dev/null ;;
    "ps") cat "$ST/ps" 2>/dev/null ;;
    "date +%s") echo "${FAKE_NOW:-$(command date +%s)}" ;;
    "run-as $PKG sh -c 'echo ok'") [ -f "$ST/no_runas" ] || echo ok ;;
    "run-as $PKG sh -c 'test -f files/z0/run/dashboard-token && echo yes'") [ -f "$ST/files/z0/run/dashboard-token" ] && echo yes ;;
    "run-as $PKG cat /proc/"*"/cmdline")
      _p="${a#run-as $PKG cat /proc/}"; _p="${_p%/cmdline}"
      [ -f "$ST/proc/$_p.cmdline" ] && cat "$ST/proc/$_p.cmdline" ;;
    "run-as $PKG sh -c 'test -f files/z0/run/stopped && echo yes'") [ -f "$ST/files/z0/run/stopped" ] && echo yes ;;
    "run-as $PKG sh -c 'test -f files/z0/run/user-stopped && echo yes'") [ -f "$ST/files/z0/run/user-stopped" ] && echo yes ;;
    "run-as $PKG sh -c 'test -f files/z0/run/low_storage.flag && echo yes'") [ -f "$ST/files/z0/run/low_storage.flag" ] && echo yes ;;
    "run-as $PKG sh -c 'test -f files/z0/data/voter/votes.lock && echo yes'") [ -f "$ST/files/z0/data/voter/votes.lock" ] && echo yes ;;
    "run-as $PKG sh -c 'echo stop > files/z0/run/ctl'")
      echo stop > "$ST/files/z0/run/ctl"
      rm -f "$ST/pid_z0d" "$ST/pid_voter"; touch "$ST/files/z0/run/stopped"
      if [ "${GRACEFUL_BUSY:-0}" = "1" ]; then
        # a wallet CLI job starts in the window between the pre-install guard and the install guard
        printf 'u0_a1 4321 1 0 0 0 0 S z0-wallet\n' >> "$ST/ps"
        printf 'z0-wallet\0--wallet\0/data/user/0/com.gabara.z0node/files/z0/data/wallet\0--passphrase-env\0Z0_WPASS\0send\0' > "$ST/proc/4321.cmdline"
      fi ;;
    "run-as $PKG sh -c 'echo start > files/z0/run/ctl'")
      echo start > "$ST/files/z0/run/ctl"
      rm -f "$ST/files/z0/run/stopped"
      if [ "${GRACEFUL_RESTART:-1}" = "1" ]; then echo 201 > "$ST/pid_z0d"; echo 202 > "$ST/pid_voter"; fi ;;
    "run-as $PKG sh -c 'cat /data/local/tmp/z0-ir.json > files/z0/data/installed-releases.json'") cp "$ST/tmp/z0-ir.json" "$ST/files/z0/data/installed-releases.json" 2>/dev/null ;;
    "run-as $PKG cat files/z0/run/dashboard-token") cat "$ST/files/z0/run/dashboard-token" 2>/dev/null ;;
    "run-as $PKG cat files/z0/run/migration-v3.json") cat "$ST/files/z0/run/migration-v3.json" 2>/dev/null ;;
    "run-as $PKG cat files/z0/data/rpc-token") cat "$ST/files/z0/data/rpc-token" 2>/dev/null ;;
    "run-as $PKG stat -c %s files/z0/logs/service.log") stat -c %s "$ST/files/z0/logs/service.log" 2>/dev/null ;;
    "run-as $PKG tail -c 1600 files/z0/logs/service.log")
      tail -c 1600 "$ST/files/z0/logs/service.log" 2>/dev/null ;;
    "run-as $PKG tail -c 3000 files/z0/logs/z0d.log") tail -c 3000 "$ST/files/z0/logs/z0d.log" 2>/dev/null ;;
  esac
  return 0
}
dev_sha() {
  case "$1" in
    files/z0/bin/z0d) cat "$ST/bin_z0d_sha" 2>/dev/null ;;
    files/z0/data/voter/voter.key) echo "vkey-fixed" ;;
    files/z0/data/voter/votes) echo "vjournal-fixed" ;;
    files/z0/data/voter/voter.json) echo "vjson-fixed" ;;
    files/z0/data/genesis.json) echo "genesis-fixed" ;;
    *) echo "" ;;
  esac
}
z0d_log_tail() {
  local f="$ST/z0dlog_calls"; local n=$(( $(cat "$f" 2>/dev/null || echo 0) + 1 )); echo "$n" > "$f"
  case "${LOG_MODE:-}" in
    replay)
      # valid z0d progress only (real z0d prints N < 100; native node.rs: pct > shown && pct < 100)
      if [ "$n" -lt "${LOG_TOTAL:-6}" ]; then local p=$((n * 3)); [ "$p" -gt 99 ] && p=99; echo "z0d: loading blocks ${p}%"; else echo "z0d: height 49878 (replayed 48328 blocks)"; echo "z0d: RPC on http://127.0.0.1:9930"; fi ;;
    stuck) echo "z0d: loading blocks 10%" ;;
    *) cat "$ST/files/z0/logs/z0d.log" 2>/dev/null ;;
  esac
}
z0d_log_age() { echo "${LOG_AGE:-5}"; }
RPC_CALLS_FILE="$ST/rpc_calls"
rpc() {
  if [ "${RPC_MODE:-healthy}" = "forbidden" ]; then echo called > "$ST/rpc_forbidden"; return 1; fi
  echo x >> "$RPC_CALLS_FILE"
  case "${RPC_MODE:-healthy}" in
    healthy) printf '{"result":{"height":49878,"tip_height":49880,"version":"3.0.1","chain_id":"CHAIN","protocol_version":1,"peers":{"count":3}}}' ;;
    *) return 1 ;;
  esac
}
# curl model through a successful `adb forward`: when the dashboard is not running on the device,
# adb accepts the TCP connection and closes it -> curl exits 52 (empty reply) / 56 (recv failure),
# NOT 7 (connection refused, which only happens when the local forwarded port does not listen).
curl() {
  local url="" a
  for a in "$@"; do case "$a" in http://127.0.0.1:*) url="$a" ;; esac; done
  case "${CURL_MODE:-free}" in
    busy) printf '{"busy":true,"busy_job":7,"busy_name":"send","update_pending":false}\n200' ;;
    pending) printf '{"busy":false,"busy_job":null,"busy_name":null,"update_pending":true}\n200' ;;
    free) printf '{"busy":false,"busy_job":null,"busy_name":null,"update_pending":false}\n200' ;;
    http500) printf '{}\n500' ;;
    dashboard_down) return 52 ;;      # working adb forward, nothing listening on device 127.0.0.1:8080
    recv_fail) return 56 ;;
    curl7) return 7 ;;                # local port not listening although adb forward reported success
    http404) printf '{}\n404' ;;
    old_free) case "$url" in */api/wallet/busy) printf '{}\n404' ;; *) printf '{"wallet":{"busy_job":null,"busy_name":null,"busy_stage":null}}\n200' ;; esac ;;
    old_busy) case "$url" in */api/wallet/busy) printf '{}\n404' ;; *) printf '{"wallet":{"busy_job":12,"busy_name":"send","busy_stage":"signing"}}\n200' ;; esac ;;
    old_nowallet) case "$url" in */api/wallet/busy) printf '{}\n404' ;; *) printf '{"app_version":"3.0.3 (33)","wallet":42}\n200' ;; esac ;;
    old_status_down) case "$url" in */api/wallet/busy) printf '{}\n404' ;; *) return 52 ;; esac ;;
    *) return 7 ;;
  esac
}

# harness globals normally set by the script top
PKG="com.gabara.z0node"
ROOT="$ROOT"
INSTALLED="$ROOT/config/installed-releases.json"
ADB="$TMP/fake-adb"
BACKUPS="$TMP/backups"
HISTORY="$TMP/update-history.log"
HEALTH_TIMEOUT=3
HEALTH_SLEEP=1
REPLAY_MAX_SECS=120
FORCE=0
GRACEFUL=0
STOP_MODE=""
DID_GRACEFUL_STOP=0

# Frozen simulated clock guard (intermittent rollback-flake root cause): real elapsed time must not
# move the fixture clock; SECONDS is a plain counter advanced only by the fake sleep() above.
_sec0=$SECONDS; command sleep 0.2; check "fixture: the simulated clock does not advance with real time" "$_sec0" "$SECONDS"

reset_device() { # <code> <ver> <z0dsha> <debug>
  rm -rf "$ST"; mkdir -p "$ST/files/z0/run" "$ST/files/z0/logs" "$ST/files/z0/data/voter" "$ST/files/z0/bin" "$ST/tmp" "$ST/proc" "$BACKUPS"
  printf 'code=%s\nver=%s\nz0dsha=%s\ndebug=%s\n' "$1" "$2" "$3" "$4" > "$ST/installed.apk"
  cp "$ST/installed.apk" "$ST/installed-orig.apk"
  printf '%s\n' "$1" > "$ST/version_code"; printf '%s\n' "$2" > "$ST/version_name"; printf '%s\n' "$3" > "$ST/bin_z0d_sha"
  printf 'USER PID PPID VSZ RSS WCHAN ADDR S NAME\n' > "$ST/ps"
  printf 'service created\nz0d running pid 11\n' > "$ST/files/z0/logs/service.log"
  : > "$ST/files/z0/logs/z0d.log"
  touch "$ST/files/z0/data/voter/votes.lock"
  rm -f "$ST/rpc_forbidden" "$ST/rpc_calls" "$ST/z0dlog_calls" "$ST/no_runas" "$HISTORY" "$ST/files/z0/run/ctl" "$ST/files/z0/run/stopped"
  RPC_MODE="healthy"; CURL_MODE="free"; LOG_MODE=""; LOG_AGE=999; INSTALL_BEHAVIOR=""; INSTALL_RESULT=""
  FORCE=0; GRACEFUL=0; HEALTH_TIMEOUT=3; HEALTH_SLEEP=1
  export FAKE_FORWARD_FAIL=0
  GRACEFUL_BUSY=0; GRACEFUL_RESTART=1
}
make_apk() { # <path> <code> <ver> <z0dsha> <debug> [fail]
  mkdir -p "$(dirname "$1")"
  printf 'code=%s\nver=%s\nz0dsha=%s\ndebug=%s\n' "$2" "$3" "$4" "$5" > "$1"
  [ -n "${6:-}" ] && echo "fail=$6" >> "$1"
  (cd "$(dirname "$1")" && sha256sum "$(basename "$1")" > "$(basename "$1").sha256")
}
running_node() { echo 101 > "$ST/pid_z0d"; echo 102 > "$ST/pid_voter"; echo 103 > "$ST/pid_dash"; }
add_wallet_proc() { # <pid> <cmdline printf-format>
  printf 'u0_a1 %s 1 0 0 0 0 S z0-wallet\n' "$1" >> "$ST/ps"
  printf "$2" > "$ST/proc/$1.cmdline"
}

# ---------------------------------------------------------------- replay_state unit tests
rs() { printf '%b' "$1" | replay_state; }
check "replay_state: empty log -> starting" "starting" "$(rs '')"
check "replay_state: loading blocks 37% -> replaying 37" "replaying 37" "$(rs 'z0d: loading blocks 37%\n')"
check "replay_state: last loading line wins" "replaying 42" "$(rs 'z0d: loading blocks 10%\nz0d: loading blocks 42%\n')"
check "replay_state: height (replayed N blocks) -> opened" "opened" "$(rs 'z0d: loading blocks 42%\nz0d: height 49878 (replayed 48328 blocks)\n')"
check "replay_state: RPC on http -> ready" "ready" "$(rs 'z0d: height 49878 (replayed 48328 blocks)\nz0d: RPC on http://127.0.0.1:9930\n')"
check "replay_state: a new replay after an earlier ready wins" "replaying 5" "$(rs 'z0d: RPC on http://127.0.0.1:9930\nz0d: loading blocks 5%\n')"
check "replay_state: loading blocks 100% is not a replay state" "starting" "$(rs 'z0d: loading blocks 100%\n')"

# the replay stub emits real z0d progress values only (never 100% or more)
reset_device 33 3.0.3 z0dsha-33 1; LOG_MODE=replay; LOG_TOTAL=12
stub_bad_pct=0
for _n in 1 2 3 4 5 6 7 8 9 10 11; do
  _l=$(z0d_log_tail)
  case "$_l" in *"loading blocks "*) _p="${_l##*loading blocks }"; _p="${_p%%\%*}"; [ "$_p" -lt 100 ] || stub_bad_pct=$((stub_bad_pct + 1)) ;; *) stub_bad_pct=$((stub_bad_pct + 1)) ;; esac
done
check "F028 stub: the replay stub emits valid z0d progress values below 100%" "0" "$stub_bad_pct"
LOG_MODE=""

# ---------------------------------------------------------------- build_apk_path (F040)
Z0_RELEASE=0; check "F040: build_apk_path with Z0_RELEASE=0 -> z0node.apk" "$ROOT/dist/apk/z0node.apk" "$(build_apk_path)"
Z0_RELEASE=1; check "F040: build_apk_path with Z0_RELEASE=1 -> z0node-release.apk" "$ROOT/dist/apk/z0node-release.apk" "$(build_apk_path)"
unset Z0_RELEASE; check "F040: build_apk_path default -> z0node.apk" "$ROOT/dist/apk/z0node.apk" "$(build_apk_path)"

# ---------------------------------------------------------------- full script: check mode (F099), --help, --build refusal
cat > "$TMP/bin/curl" <<'EOF'
#!/usr/bin/env bash
url=""; for a in "$@"; do case "$a" in http://*|https://*) url="$a" ;; esac; done
mode="${FAKE_CURL_MODE:-offline}"
case "$mode" in
  offline) exit 7 ;;
  http500) printf '{}\n500' ;;
  notatom) printf 'hello\n200' ;;
  empty) printf '<feed></feed>\n200' ;;
  partial)
    case "$url" in *z0-Wallet*) exit 7 ;; esac
    printf '<feed><entry><link href="https://github.com/x/releases/tag/v3.0.1"/></entry></feed>\n200' ;;
  uptodate)
    case "$url" in
      *z0-Miner*) tag=v1.0.0 ;;
      *) tag=v3.0.1 ;;
    esac
    printf '<feed><entry><link href="https://github.com/x/releases/tag/%s"/></entry></feed>\n200' "$tag" ;;
  newer) printf '<feed><entry><link href="https://github.com/x/releases/tag/v9.9.9"/></entry></feed>\n200' ;;
  *) exit 7 ;;
esac
EOF
chmod +x "$TMP/bin/curl"
printf '#!/usr/bin/env bash\nexit 0\n' > "$TMP/fake-adb-noop"; chmod +x "$TMP/fake-adb-noop"
mkdir -p "$TMP/jdk" "$TMP/bt"
run_check() { # <mode>
  PATH="$TMP/bin:$PATH" ADB="$TMP/fake-adb-noop" Z0_JDK_BIN="$TMP/jdk" Z0_BUILD_TOOLS_DIR="$TMP/bt" FAKE_CURL_MODE="$1" bash "$SCRIPT" 2>&1
}
out=$(run_check offline); rc=$?
check "F099: offline feed exits non-zero (not 0)" "2" "$rc"
has "F099: offline feed prints check failed for each repo" "$out" "check failed for z0-Network/z0"
has "F099: offline feed names the miner repo" "$out" "check failed for z0-Network/z0-Miner"
has "F099: offline feed names the wallet repo" "$out" "check failed for z0-Network/z0-Wallet"
lacks "F099: offline feed never says Everything up to date" "$out" "Everything up to date"
out=$(run_check http500); rc=$?
check "F099: HTTP 500 feed exits non-zero" "2" "$rc"; has "F099: HTTP 500 reported" "$out" "check failed for z0-Network/z0"
out=$(run_check notatom); rc=$?
check "F099: non-Atom 200 response exits non-zero" "2" "$rc"; has "F099: non-Atom reported" "$out" "check failed for z0-Network/z0"
out=$(run_check empty); rc=$?
check "F099: Atom feed without release tags exits non-zero" "2" "$rc"; has "F099: empty feed reported" "$out" "check failed for z0-Network/z0"
out=$(run_check partial); rc=$?
check "F099: one failed feed of three still exits non-zero" "2" "$rc"
has "F099: partial failure names only the wallet repo" "$out" "check failed for z0-Network/z0-Wallet"
lacks "F099: partial failure does not blame the fetched z0 repo" "$out" "check failed for z0-Network/z0 "
out=$(run_check uptodate); rc=$?
check "F099: all feeds fetched and equal exits 0" "0" "$rc"; has "F099: up to date only when all feeds were fetched" "$out" "Everything up to date"
out=$(run_check newer); rc=$?
check "F099: newer release exits 0 with an update" "0" "$rc"; has "F099: update available reported" "$out" "Update available: z0=1 miner=1 wallet=1"

out=$(PATH="$TMP/bin:$PATH" ADB="$TMP/fake-adb-noop" Z0_JDK_BIN="$TMP/jdk" Z0_BUILD_TOOLS_DIR="$TMP/bt" bash "$SCRIPT" --help 2>&1); rc=$?
check "review #9: --help exits 0" "0" "$rc"
has "review #9: --help prints the Needs line (header is not truncated)" "$out" "Needs: a connected tablet with USB debugging (adb)"
has "review #9: --help prints the tunables section" "$out" "Z0_WALLET_PROBE_PORT"
has "review #9: --help prints the exit codes section" "$out" "Exit codes: 0 ok"
lacks "review #9: --help stops at the end of the comment header" "$out" "set -uo pipefail"
lacks "review #9: --help does not run the script" "$out" "Everything up to date"

# review #8: --build with Z0_RELEASE=1 is refused BEFORE any build starts
out=$(PATH="$TMP/bin:$PATH" ADB="$TMP/fake-adb-noop" Z0_JDK_BIN="$TMP/jdk" Z0_BUILD_TOOLS_DIR="$TMP/bt" Z0_RELEASE=1 bash "$SCRIPT" --build 2>&1); rc=$?
check "review #8: --build with Z0_RELEASE=1 is refused early (exit 1)" "1" "$rc"
has "review #8: refusal explains the release APK cannot go through the verified flow" "$out" "REFUSED: --build with Z0_RELEASE=1 builds the non-debuggable release APK"
has "review #8: refusal points at the release build commands" "$out" "Z0_RELEASE=1 bash scripts/build_apk.sh"
lacks "review #8: nothing is built before the refusal" "$out" "== building ARM64 binaries"
lacks "review #8: no build failure is reported for the refused build" "$out" "APK BUILD FAILED"

# ---------------------------------------------------------------- wait_healthy_running
reset_device 33 3.0.3 z0dsha-33 1; running_node
HEALTH_TIMEOUT=3; LOG_AGE=999; RPC_MODE=healthy
out=$(wait_healthy_running 49877 CHAIN 1 z0dsha-33 3.0.3 3); rc=$?
check "wait_healthy_running: healthy node returns 0" "0" "$rc"; has "wait_healthy_running: healthy line" "$out" "healthy: z0d=101 voter=102 dashboard=103"
# review #3: fake clock + valid <100% progress: 11 replay iterations (~33 s simulated) against a
# 3 s nominal timeout; RPC/voter/ok iterations only succeed because progress extends the deadline.
reset_device 33 3.0.3 z0dsha-33 1; running_node; LOG_MODE=replay; LOG_TOTAL=12; LOG_AGE=5; RPC_MODE=healthy; HEALTH_SLEEP=1
out=$(wait_healthy_running 49877 CHAIN 1 z0dsha-33 3.0.3 3 2>&1); rc=$?
check "F028: replay progress extends the deadline past the nominal timeout and the healthy node passes" "0" "$rc"
has "F028: replay progress logged" "$out" "replaying its saved block store"
has "F028: replay finished logged" "$out" "replay finished"
reset_device 33 3.0.3 z0dsha-33 1; running_node; LOG_MODE=stuck; LOG_AGE=999; RPC_MODE=healthy; HEALTH_SLEEP=1
out=$(wait_healthy_running 49877 CHAIN 1 z0dsha-33 3.0.3 1 2>&1); rc=$?
if [ "$rc" -ne 0 ]; then ok "F028: a replay that makes no progress still fails after the timeout"; else bad "F028: stuck replay should fail"; fi
has "F028: stuck replay reason names the replay" "$out" "unhealthy after 1s"
reset_device 33 3.0.3 z0dsha-33 1; running_node; LOG_MODE=""; LOG_AGE=999; RPC_MODE=down; HEALTH_SLEEP=1
out=$(wait_healthy_running 49877 CHAIN 1 z0dsha-33 3.0.3 1 2>&1); rc=$?
if [ "$rc" -ne 0 ]; then ok "wait_healthy_running: RPC not answering fails after timeout"; else bad "wait_healthy_running: down RPC should fail"; fi
has "wait_healthy_running: down RPC reason" "$out" "rpc getinfo not answering"
reset_device 33 3.0.3 z0dsha-33 1; echo 101 > "$ST/pid_z0d"; echo 103 > "$ST/pid_dash"; LOG_AGE=999; RPC_MODE=healthy; HEALTH_SLEEP=1
out=$(wait_healthy_running 0 "" "" z0dsha-33 3.0.3 1 2>&1); rc=$?
if [ "$rc" -ne 0 ]; then ok "wait_healthy_running: missing voter fails"; else bad "wait_healthy_running: missing voter should fail"; fi
has "wait_healthy_running: missing voter reason" "$out" "process missing"
reset_device 33 3.0.3 z0dsha-33 1; running_node; rm -f "$ST/files/z0/data/voter/votes.lock"; LOG_AGE=999; RPC_MODE=healthy; HEALTH_SLEEP=1
out=$(wait_healthy_running 0 "" "" z0dsha-33 3.0.3 1 2>&1); rc=$?
if [ "$rc" -ne 0 ]; then ok "wait_healthy_running: missing votes.lock fails"; else bad "wait_healthy_running: missing votes.lock should fail"; fi
has "wait_healthy_running: votes.lock reason" "$out" "voter journal lock file missing"
reset_device 33 3.0.3 z0dsha-33 1; running_node; LOG_AGE=999; RPC_MODE=healthy; HEALTH_SLEEP=1
out=$(wait_healthy_running 50000 CHAIN 1 z0dsha-33 3.0.3 1 2>&1); rc=$?
if [ "$rc" -ne 0 ]; then ok "wait_healthy_running: height regression still rejected"; else bad "wait_healthy_running: regression should fail"; fi
has "wait_healthy_running: height regression reason" "$out" "height 49878 < pre-install 50000 - 30"

# deadline edge (A.4.2 hardening): the first fully-healthy sample lands in the last poll interval
# before the deadline (SECONDS == deadline - 1, timeout 1); the loop must still take the second
# confirmation sample after that fake sleep instead of reporting "unhealthy after 1s: " with an
# empty reason. Deterministic with the frozen clock: exactly 1 fake second, no host-speed dependence.
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; LOG_AGE=999; HEALTH_SLEEP=1
out=$(wait_healthy_running 49877 CHAIN 1 z0dsha-33 3.0.3 1 2>&1); rc=$?
check "deadline edge: the confirmation poll after a first healthy sample at the deadline still succeeds" "0" "$rc"

# review #5: progress is written to stderr by the script's own log(); the stdout verdict stays clean
(
  eval "$SCRIPT_LOG_DEF"
  reset_device 33 3.0.3 z0dsha-33 1; running_node; LOG_MODE=replay; LOG_TOTAL=6; LOG_AGE=5; RPC_MODE=healthy; HEALTH_SLEEP=1
  errf="$TMP/log-stderr.txt"; outf="$TMP/log-stdout.txt"
  out=$(wait_healthy_running 49877 CHAIN 1 z0dsha-33 3.0.3 3 2>"$errf"); rc=$?
  printf '%s' "$out" > "$outf"; echo "$rc" > "$TMP/log-rc.txt"
)
check "review #5: wait_healthy_running still returns 0 with the script log()" "0" "$(cat "$TMP/log-rc.txt")"
has "review #5: replay progress is visible on stderr while waiting" "$(cat "$TMP/log-stderr.txt")" "replaying its saved block store"
has "review #5: replay-finished progress is visible on stderr" "$(cat "$TMP/log-stderr.txt")" "replay finished"
lacks "review #5: the stdout verdict carries no progress lines (not swallowed by the capture)" "$(cat "$TMP/log-stdout.txt")" "replaying its saved block store"
has "review #5: the stdout verdict is the healthy line" "$(cat "$TMP/log-stdout.txt")" "healthy: z0d=101"

# ---------------------------------------------------------------- wait_healthy_stopped (F041)
reset_device 34 3.1.0 z0dsha-34 1; echo 777 > "$ST/pid_dash"; printf '{"complete":true,"code":34}\n' > "$ST/files/z0/run/migration-v3.json"
STOP_MODE="node"
out=$(wait_healthy_stopped z0dsha-34 3.1.0 34 3); rc=$?
check "F041: stopped node (run/stopped): version+hash+migration+dashboard verified without RPC" "0" "$rc"
has "F041: stopped node healthy message keeps the node stopped" "$out" "the node stays stopped"
reset_device 34 3.1.0 z0dsha-34 1; echo 777 > "$ST/pid_dash"; printf '{"complete":false,"code":34}\n' > "$ST/files/z0/run/migration-v3.json"
out=$(wait_healthy_stopped z0dsha-34 3.1.0 34 1 2>&1); rc=$?
if [ "$rc" -ne 0 ]; then ok "F041: stopped node waits for the v3 migration marker"; else bad "F041: incomplete migration should not pass"; fi
has "F041: migration reason" "$out" "v3 file migration not complete"
reset_device 34 3.1.0 z0dsha-34 1; echo 777 > "$ST/pid_dash"; printf '{"complete":true,"code":34}\n' > "$ST/files/z0/run/migration-v3.json"
out=$(wait_healthy_stopped z0dsha-34 3.1.0 33 1 2>&1); rc=$?
if [ "$rc" -ne 0 ]; then ok "F041: stopped node rejects a wrong installed versionCode"; else bad "F041: wrong versionCode passed"; fi
has "F041: versionCode reason" "$out" "installed versionCode 34 != expected 33"
out=$(wait_healthy_stopped z0dsha-33 3.1.0 34 1 2>&1); rc=$?
if [ "$rc" -ne 0 ]; then ok "F041: stopped node rejects a wrong bundled z0d hash"; else bad "F041: wrong z0d hash passed"; fi
has "F041: z0d hash reason" "$out" "bin/z0d sha"
reset_device 34 3.1.0 z0dsha-34 1; echo 777 > "$ST/pid_dash"
STOP_MODE="low"
out=$(wait_healthy_stopped z0dsha-34 3.1.0 34 3); rc=$?
check "F041: low-storage hold verifies without RPC and without a completed migration" "0" "$rc"
has "F041: low-storage message" "$out" "low-storage hold"
reset_device 34 3.1.0 z0dsha-34 1
out=$(wait_healthy_stopped z0dsha-34 3.1.0 34 1 2>&1); rc=$?
if [ "$rc" -ne 0 ]; then ok "F041: low-storage hold still requires the dashboard process"; else bad "F041: missing dashboard passed"; fi
has "F041: missing dashboard reason" "$out" "service/dashboard not running"
reset_device 34 3.1.0 z0dsha-34 1
STOP_MODE="user"
out=$(wait_healthy_stopped z0dsha-34 3.1.0 34 3); rc=$?
check "F041: user-stopped (all services stopped) verifies version+hash only, nothing started" "0" "$rc"
has "F041: user-stopped message" "$out" "services stopped on purpose"
STOP_MODE=""

# deadline edge (A.4.2 hardening, stopped-node loop): same boundary for wait_healthy_stopped — a
# first healthy sample at SECONDS == deadline - 1 (timeout 1) must still get its second
# confirmation sample after the fake sleep instead of failing with an empty reason.
reset_device 34 3.1.0 z0dsha-34 1; echo 777 > "$ST/pid_dash"; printf '{"complete":true,"code":34}\n' > "$ST/files/z0/run/migration-v3.json"; STOP_MODE="node"; HEALTH_SLEEP=1
out=$(wait_healthy_stopped z0dsha-34 3.1.0 34 1 2>&1); rc=$?
check "deadline edge: the stopped-node confirmation poll after a first healthy sample at the deadline still succeeds" "0" "$rc"

# ---------------------------------------------------------------- wallet_busy_probe unit tests (review #1 / #6 / #7)
probe() { wallet_busy_probe; local r=$?; PROBE_OUT="$WALLET_BUSY_WHY"; return $r; }
# #1: the staking daemon is a z0-wallet process whose argv contains `staking-daemon` -> idle
reset_device 33 3.0.3 z0dsha-33 1; running_node
add_wallet_proc 4321 'z0-wallet\0--wallet\0/data/user/0/com.gabara.z0node/files/z0/data/wallet\0--passphrase-env\0Z0_WPASS\0staking-daemon\0--node\0http://127.0.0.1:9930\0--token-file\0/data/user/0/com.gabara.z0node/files/z0/data/rpc-token\0'
probe; rc=$?
check "review #1: the staking daemon (z0-wallet ... staking-daemon) does not count as a wallet job (idle)" "0" "$rc"
# a plain z0-wallet CLI job (no staking-daemon argument) is still busy
reset_device 33 3.0.3 z0dsha-33 1; running_node
add_wallet_proc 4321 'z0-wallet\0--wallet\0/data/user/0/com.gabara.z0node/files/z0/data/wallet\0send\0'
probe; rc=$?
check "review #1: a z0-wallet CLI job (argv without staking-daemon) is busy" "1" "$rc"
has "review #1: busy reason names z0-wallet" "$PROBE_OUT" "z0-wallet"
# a path that merely contains the word is not the staking-daemon argument
reset_device 33 3.0.3 z0dsha-33 1; running_node
add_wallet_proc 4321 'z0-wallet\0--wallet\0/data/staking-daemon-notes/wallet\0send\0'
probe; rc=$?
check "review #1: only an exact staking-daemon argument excludes the process (a substring in a path does not)" "1" "$rc"
# unreadable /proc/<pid>/cmdline fails closed (busy)
reset_device 33 3.0.3 z0dsha-33 1; running_node
printf 'u0_a1 4321 1 0 0 0 0 S z0-wallet\n' >> "$ST/ps"
probe; rc=$?
check "review #1: an unreadable z0-wallet cmdline stays busy (fail closed)" "1" "$rc"
# argv[0] basename is not z0-wallet -> not the daemon -> busy
reset_device 33 3.0.3 z0dsha-33 1; running_node
add_wallet_proc 4321 '/data/user/0/com.gabara.z0node/files/z0/bin/z0-wallet-rpc\0--wallet\0staking-daemon\0'
probe; rc=$?
check "review #1: argv[0] basename must be z0-wallet for the staking-daemon exclusion" "1" "$rc"
# the staking daemon does not hide a real prover process
reset_device 33 3.0.3 z0dsha-33 1; running_node
add_wallet_proc 4321 'z0-wallet\0--wallet\0w\0staking-daemon\0'
printf 'u0_a1 99 1 0 0 0 0 S sa2-prover\n' >> "$ST/ps"
probe; rc=$?
check "review #1: a prover next to the staking daemon still blocks" "1" "$rc"
has "review #1: prover busy reason" "$PROBE_OUT" "sa2-prover"
# the temporary cmdline file is removed
n_tmp=$(ls -A "$BACKUPS" 2>/dev/null | grep -c '^\.wallet-cmdline' || true)
check "review #1: the temporary cmdline file is cleaned up" "0" "$n_tmp"

# #6: token / forward / curl rules
# no token file at all -> the dashboard never ran -> idle
reset_device 33 3.0.3 z0dsha-33 1; running_node
probe; rc=$?
check "review #6: no dashboard-token file at all counts as idle (dashboard never ran)" "0" "$rc"
# token file exists but is empty -> unknown
reset_device 33 3.0.3 z0dsha-33 1; running_node; : > "$ST/files/z0/run/dashboard-token"
probe; rc=$?
check "review #6: an existing but empty token file is unknown, not idle" "2" "$rc"
# run-as fails -> unknown even though the token read returns nothing
reset_device 33 3.0.3 z0dsha-33 1; running_node; touch "$ST/no_runas"; echo tokfixture > "$ST/files/z0/run/dashboard-token"
probe; rc=$?
check "review #6: a failed run-as token read is unknown, not idle" "2" "$rc"
has "review #6: failed run-as reason" "$PROBE_OUT" "run-as"
# curl 52 (dashboard not listening through a working adb forward) -> idle
reset_device 33 3.0.3 z0dsha-33 1; running_node; echo tokfixture > "$ST/files/z0/run/dashboard-token"; CURL_MODE=dashboard_down
probe; rc=$?
check "review #6: curl 52 through a working adb forward (dashboard not listening) counts as idle" "0" "$rc"
# curl 56 -> idle
reset_device 33 3.0.3 z0dsha-33 1; running_node; echo tokfixture > "$ST/files/z0/run/dashboard-token"; CURL_MODE=recv_fail
probe; rc=$?
check "review #6: curl 56 through a working adb forward counts as idle" "0" "$rc"
# curl 7 with a working forward -> unknown (fail closed), never idle
reset_device 33 3.0.3 z0dsha-33 1; running_node; echo tokfixture > "$ST/files/z0/run/dashboard-token"; CURL_MODE=curl7
probe; rc=$?
check "review #6: curl exit 7 with a working forward is unknown, not idle" "2" "$rc"
# failed adb forward -> unknown even if curl would have said idle/free
reset_device 33 3.0.3 z0dsha-33 1; running_node; echo tokfixture > "$ST/files/z0/run/dashboard-token"; CURL_MODE=dashboard_down; export FAKE_FORWARD_FAIL=1
probe; rc=$?
check "review #6: a failed adb forward is unknown (fails closed), not idle" "2" "$rc"
has "review #6: failed forward reason" "$PROBE_OUT" "adb forward"
reset_device 33 3.0.3 z0dsha-33 1; running_node; echo tokfixture > "$ST/files/z0/run/dashboard-token"; CURL_MODE=free; export FAKE_FORWARD_FAIL=1
probe; rc=$?
check "review #6: a failed adb forward is unknown even when the busy endpoint would answer" "2" "$rc"
export FAKE_FORWARD_FAIL=0

# #7: HTTP 404 from a pre-WP4 dashboard falls back to GET /api/status wallet.busy_job
reset_device 33 3.0.3 z0dsha-33 1; running_node; echo tokfixture > "$ST/files/z0/run/dashboard-token"; CURL_MODE=old_free
probe; rc=$?
check "review #7: 404 on /api/wallet/busy falls back to /api/status (busy_job null) => idle" "0" "$rc"
reset_device 33 3.0.3 z0dsha-33 1; running_node; echo tokfixture > "$ST/files/z0/run/dashboard-token"; CURL_MODE=old_busy
probe; rc=$?
check "review #7: 404 fallback to /api/status with wallet.busy_job set => busy" "1" "$rc"
has "review #7: status fallback names the job" "$PROBE_OUT" "wallet job in progress (job 12)"
reset_device 33 3.0.3 z0dsha-33 1; running_node; echo tokfixture > "$ST/files/z0/run/dashboard-token"; CURL_MODE=old_nowallet
probe; rc=$?
check "review #7: 404 fallback to an unreadable /api/status stays unknown (fail closed)" "2" "$rc"
reset_device 33 3.0.3 z0dsha-33 1; running_node; echo tokfixture > "$ST/files/z0/run/dashboard-token"; CURL_MODE=old_status_down
probe; rc=$?
check "review #7: 404 then curl 52 on /api/status (dashboard stopped) counts as idle" "0" "$rc"
reset_device 33 3.0.3 z0dsha-33 1; running_node; echo tokfixture > "$ST/files/z0/run/dashboard-token"; CURL_MODE=http404
probe; rc=$?
check "review #7: 404 on /api/wallet/busy and 404 on /api/status stays unknown" "2" "$rc"

# ---------------------------------------------------------------- deploy() scenarios
CAND="$TMP/apks/candidate.apk"; make_apk "$CAND" 34 3.1.0 z0dsha-34 1
NODBG="$TMP/apks/release-nodebug.apk"; make_apk "$NODBG" 34 3.1.0 z0dsha-34 0
CAND_FAIL="$TMP/apks/candidate-fail.apk"; make_apk "$CAND_FAIL" 34 3.1.0 z0dsha-34 1 1

prep_main() { PRE_VKEY="vkey-fixed"; PRE_VJOURNAL="vjournal-fixed"; PRE_VJSON="vjson-fixed"; PRE_GENESIS="genesis-fixed"; }
deploy_with() { # <apk>
  prep_main
  deploy "$1" 2>&1
}

# F029 non-debuggable candidate refused before anything is installed
reset_device 33 3.0.3 z0dsha-33 1; running_node
out=$(deploy_with "$NODBG"); rc=$?
check "F029: non-debuggable (release) candidate is refused (exit 1)" "1" "$rc"
has "F029: refusal explains the verified flow needs a debuggable build" "$out" "needs a debuggable test-signed build"
check "F029: nothing was installed for a refused candidate" "33" "$(cat "$ST/version_code")"

# F029 installed app without run-as
reset_device 33 3.0.3 z0dsha-33 1; running_node; touch "$ST/no_runas"
out=$(deploy_with "$CAND"); rc=$?
check "F029: installed non-debuggable app (run-as unavailable) is refused (exit 1)" "1" "$rc"
has "F029: run-as refusal message" "$out" "run-as"
check "F029: nothing was installed when run-as is unavailable" "33" "$(cat "$ST/version_code")"

# healthy running-node deploy
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; LOG_AGE=999; HEALTH_TIMEOUT=3
out=$(deploy_with "$CAND"); rc=$?
check "deploy: healthy running node updates (exit 0)" "0" "$rc"
has "deploy: UPDATE OK reported" "$out" "UPDATE OK"
check "deploy: installed versionCode is the candidate's" "34" "$(cat "$ST/version_code")"
has "deploy: history records DEPLOY OK" "$(cat "$HISTORY" 2>/dev/null)" "DEPLOY OK v3.0.3 -> v3.1.0"

# F042 wallet process busy (z0-wallet job / prover)
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; LOG_AGE=999
add_wallet_proc 4321 'z0-wallet\0--wallet\0/data/user/0/com.gabara.z0node/files/z0/data/wallet\0send\0'
out=$(deploy_with "$CAND"); rc=$?
check "F042: z0-wallet process running refuses the deploy (exit 5)" "5" "$rc"
has "F042: refusal says wallet operation in progress" "$out" "wallet operation in progress"
has "F042: refusal names the process" "$out" "z0-wallet"
check "F042: nothing was installed while a wallet process runs" "33" "$(cat "$ST/version_code")"

# review #1 (deploy): the long-running staking daemon does NOT block a deploy (F142)
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; LOG_AGE=999
add_wallet_proc 4321 'z0-wallet\0--wallet\0/data/user/0/com.gabara.z0node/files/z0/data/wallet\0--passphrase-env\0Z0_WPASS\0staking-daemon\0--node\0http://127.0.0.1:9930\0--token-file\0/data/user/0/com.gabara.z0node/files/z0/data/rpc-token\0'
out=$(deploy_with "$CAND"); rc=$?
check "review #1: deploy succeeds while the staking daemon is running (exit 0)" "0" "$rc"
has "review #1: UPDATE OK with the staking daemon running" "$out" "UPDATE OK"
check "review #1: installed the candidate with the staking daemon running" "34" "$(cat "$ST/version_code")"

reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy
printf 'USER PID PPID VSZ RSS WCHAN ADDR S NAME\n' > "$ST/ps"; printf 'u0_a1 99 1 0 0 0 0 S pa2-prover\n' >> "$ST/ps"
out=$(deploy_with "$CAND"); rc=$?
check "F042: pa2-prover process running refuses the deploy (exit 5)" "5" "$rc"

# F042 dashboard busy job via /api/wallet/busy
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; echo "tokfixture" > "$ST/files/z0/run/dashboard-token"
CURL_MODE=busy
out=$(deploy_with "$CAND"); rc=$?
check "F042: busy wallet job reported by the dashboard refuses the deploy (exit 5)" "5" "$rc"
has "F042: busy-job refusal names the job" "$out" "wallet job in progress (job 7)"
CURL_MODE=pending
out=$(deploy_with "$CAND"); rc=$?
check "F042/F147: a pending app update refuses the deploy (exit 5)" "5" "$rc"
has "F042/F147: pending update refusal message" "$out" "app update is already pending"
CURL_MODE=dashboard_down
out=$(deploy_with "$CAND"); rc=$?
check "review #6: dashboard not listening (curl 52 through a working adb forward) counts as idle -> deploy proceeds" "0" "$rc"
# review #6: curl 7 / failed forward / empty token fail closed unless --force
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; echo "tokfixture" > "$ST/files/z0/run/dashboard-token"; CURL_MODE=curl7
out=$(deploy_with "$CAND"); rc=$?
check "review #6: curl exit 7 with a working forward refuses the deploy (exit 5)" "5" "$rc"
has "review #6: curl 7 refusal explains the probe failure" "$out" "curl exit 7 through a working adb forward"
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; echo "tokfixture" > "$ST/files/z0/run/dashboard-token"; CURL_MODE=free; export FAKE_FORWARD_FAIL=1
out=$(deploy_with "$CAND"); rc=$?
check "review #6: a failed adb forward refuses the deploy (exit 5)" "5" "$rc"
has "review #6: failed forward refusal reason" "$out" "adb forward"
export FAKE_FORWARD_FAIL=0
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; : > "$ST/files/z0/run/dashboard-token"
out=$(deploy_with "$CAND"); rc=$?
check "review #6: an empty token file refuses the deploy (exit 5)" "5" "$rc"
has "review #6: empty token refusal reason" "$out" "dashboard token file is empty or unreadable"
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; echo "tokfixture" > "$ST/files/z0/run/dashboard-token"; CURL_MODE=curl7; FORCE=1
out=$(deploy_with "$CAND"); rc=$?
check "review #6: --force overrides the unknown probe state (exit 0)" "0" "$rc"
has "review #6: --force warns for the unknown probe state" "$out" "WARNING (--force): wallet-busy state could not be read"

# review #7 (deploy): first WP4 deploy over a pre-WP4 dashboard (404 on /api/wallet/busy)
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; LOG_AGE=999; echo "tokfixture" > "$ST/files/z0/run/dashboard-token"
CURL_MODE=old_free
out=$(deploy_with "$CAND"); rc=$?
check "review #7: 404 on /api/wallet/busy falls back to /api/status and the deploy proceeds (exit 0)" "0" "$rc"
has "review #7: UPDATE OK with the pre-WP4 dashboard fallback" "$out" "UPDATE OK"
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; echo "tokfixture" > "$ST/files/z0/run/dashboard-token"
CURL_MODE=old_busy
out=$(deploy_with "$CAND"); rc=$?
check "review #7: 404 fallback with a busy status refuses the deploy (exit 5)" "5" "$rc"
has "review #7: fallback busy refusal names the job" "$out" "wallet job in progress (job 12)"
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; echo "tokfixture" > "$ST/files/z0/run/dashboard-token"
CURL_MODE=old_nowallet
out=$(deploy_with "$CAND"); rc=$?
check "review #7: 404 fallback to an unreadable status still fails closed (exit 5)" "5" "$rc"

# unreadable busy state fails closed unless --force
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; echo "tokfixture" > "$ST/files/z0/run/dashboard-token"; CURL_MODE=http500
out=$(deploy_with "$CAND"); rc=$?
check "F042: unreadable busy state fails closed (exit 5)" "5" "$rc"
has "F042: unknown state refusal message" "$out" "could not confirm that no wallet operation is running"
check "F042: fail-closed installs nothing" "33" "$(cat "$ST/version_code")"
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; echo "tokfixture" > "$ST/files/z0/run/dashboard-token"; CURL_MODE=http500
FORCE=1
out=$(deploy_with "$CAND"); rc=$?
check "F042: --force overrides only an unreadable busy state -> deploy proceeds" "0" "$rc"
has "F042: --force warns" "$out" "WARNING (--force): wallet-busy state could not be read"
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; : > "$ST/ps"
out=$(deploy_with "$CAND"); rc=$?
check "F042: unreadable process list fails closed (exit 5)" "5" "$rc"
has "F042: unreadable process list reason" "$out" "process list unreadable"
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy
add_wallet_proc 4321 'z0-wallet\0--wallet\0/data/user/0/com.gabara.z0node/files/z0/data/wallet\0send\0'
FORCE=1
CURL_MODE=busy
out=$(deploy_with "$CAND"); rc=$?
check "F042: --force never overrides a positively detected wallet process (exit 5)" "5" "$rc"

# F041 node intentionally stopped (run/stopped), no --graceful
reset_device 33 3.0.3 z0dsha-33 1; touch "$ST/files/z0/run/stopped"; RPC_MODE=forbidden; INSTALL_BEHAVIOR=service; HEALTH_TIMEOUT=3
out=$(deploy_with "$CAND"); rc=$?
check "F041: stopped node (run/stopped) without --graceful updates and is NOT rolled back (exit 0)" "0" "$rc"
has "F041: stopped node UPDATE OK" "$out" "UPDATE OK"
has "F041: status line names the stopped mode" "$out" "node stopped on purpose: run/stopped"
lacks "F041: no RPC call was made for a stopped node" "$( [ -f "$ST/rpc_forbidden" ] && echo CALLED )" "CALLED"
check "F041: installed the candidate" "34" "$(cat "$ST/version_code")"
if [ -e "$ST/ctl" ] || [ -e "$ST/files/z0/run/ctl" ]; then bad "F041: a stopped node is never started (no run/ctl start written)"; else ok "F041: a stopped node is never started (no run/ctl start written)"; fi
# same with --graceful: skipped, still not started
reset_device 33 3.0.3 z0dsha-33 1; touch "$ST/files/z0/run/stopped"; RPC_MODE=forbidden; INSTALL_BEHAVIOR=service; HEALTH_TIMEOUT=3; GRACEFUL=1
out=$(deploy_with "$CAND"); rc=$?
check "F041: stopped node with --graceful also succeeds (exit 0)" "0" "$rc"
has "F041: --graceful is skipped for an already stopped node" "$out" "graceful stop skipped"
if [ -f "$ST/files/z0/run/ctl" ]; then bad "F041: --graceful never writes run/ctl start for a node stopped on purpose"; else ok "F041: --graceful never writes run/ctl start for a node stopped on purpose"; fi

# review #2: --graceful deploy whose install-time wallet guard refuses starts the node again
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; LOG_AGE=999; HEALTH_TIMEOUT=3; GRACEFUL=1; GRACEFUL_BUSY=1
out=$(deploy_with "$CAND"); rc=$?
check "review #2: install-stage wallet guard refusal still returns 5 (exit code preserved)" "5" "$rc"
has "review #2: refusal says wallet operation in progress" "$out" "wallet operation in progress"
has "review #2: the refusal says the --graceful-stopped node was started again" "$out" "the node stopped by --graceful before the install was started again"
check "review #2: run/ctl ends with start (the node stopped by --graceful is restarted)" "start" "$(cat "$ST/files/z0/run/ctl" 2>/dev/null)"
if [ -f "$ST/files/z0/run/stopped" ]; then bad "review #2: run/stopped was cleared by the start"; else ok "review #2: run/stopped was cleared by the start"; fi
check "review #2: nothing was installed when the install guard refused" "33" "$(cat "$ST/version_code")"
check "review #2: the restarted node has a z0d pid again" "201" "$(cat "$ST/pid_z0d" 2>/dev/null)"

# --graceful deploy without a refusal stops the node, installs, starts it again and verifies
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; LOG_AGE=999; HEALTH_TIMEOUT=3; GRACEFUL=1
out=$(deploy_with "$CAND"); rc=$?
check "review #2: --graceful deploy with no busy job stops, installs, restarts and succeeds (exit 0)" "0" "$rc"
has "review #2: graceful stop ran" "$out" "graceful stop OK"
has "review #2: UPDATE OK after graceful stop" "$out" "UPDATE OK"
check "review #2: run/ctl ends with start after a successful graceful deploy" "start" "$(cat "$ST/files/z0/run/ctl" 2>/dev/null)"

# F041 low-storage hold (migration deferred, dashboard up)
reset_device 33 3.0.3 z0dsha-33 1; touch "$ST/files/z0/run/low_storage.flag"; RPC_MODE=forbidden; INSTALL_BEHAVIOR=low; HEALTH_TIMEOUT=3
out=$(deploy_with "$CAND"); rc=$?
check "F041: low-storage hold update succeeds without RPC or completed migration (exit 0)" "0" "$rc"
has "F041: low-storage UPDATE OK" "$out" "UPDATE OK"
has "F041: low-storage status" "$out" "low-storage hold"

# F041 user-stopped (all services stopped; nothing restarts)
reset_device 33 3.0.3 z0dsha-33 1; touch "$ST/files/z0/run/user-stopped"; RPC_MODE=forbidden; INSTALL_BEHAVIOR=""; HEALTH_TIMEOUT=3
out=$(deploy_with "$CAND"); rc=$?
check "F041: user-stopped install succeeds without RPC, process or migration checks (exit 0)" "0" "$rc"
has "F041: user-stopped UPDATE OK" "$out" "UPDATE OK"
has "F041: user-stopped status" "$out" "services stopped on purpose"
check "F041: user-stopped installed the candidate" "34" "$(cat "$ST/version_code")"

# F028 running node with a replay that advances (the 3.0.2->3.0.3 failure case).
# review #3: deterministic — 11 replay steps x 1 s fake sleep against a 3 s nominal timeout;
# without the deadline-extension lines the wait times out after ~3 s simulated.
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; LOG_MODE=replay; LOG_TOTAL=12; LOG_AGE=5; HEALTH_TIMEOUT=3; HEALTH_SLEEP=1
out=$(deploy_with "$CAND"); rc=$?
check "F028: running node replaying its store is waited for and reports UPDATE OK (exit 0)" "0" "$rc"
has "F028: replay progress logged during deploy" "$out" "replaying its saved block store"
has "F028: UPDATE OK after replay" "$out" "UPDATE OK"
lacks "F028: no ROLLBACK happened for a healthy replaying candidate" "$out" "== ROLLBACK"
check "F028: candidate stays installed after the replay" "34" "$(cat "$ST/version_code")"
# the replay wait really exceeded the nominal timeout: count the replay tail reads (11 replay
# calls + the opened/ready call + the healthy calls) — the 3 s nominal timeout alone allows ~4
_replay_calls=$(cat "$ST/z0dlog_calls" 2>/dev/null || echo 0)
if [ "$_replay_calls" -ge 13 ]; then ok "F028: simulated replay wait spanned $_replay_calls tail reads (nominal 3 s timeout would allow only ~4)"; else bad "F028: replay wait did not pass the nominal timeout (tail reads=$_replay_calls)"; fi

# F028/rollback: candidate fails fast (service log 'start z0d failed') -> rollback succeeds
reset_device 33 3.0.3 z0dsha-33 1; running_node; RPC_MODE=healthy; LOG_AGE=999; HEALTH_TIMEOUT=3
out=$(deploy_with "$CAND_FAIL"); rc=$?
check "rollback: a candidate whose z0d cannot start rolls back (exit 3)" "3" "$rc"
has "rollback: start-failed symptom detected" "$out" "start z0d failed"
has "rollback: ROLLBACK OK reported" "$out" "ROLLBACK OK"
check "rollback: previous version restored" "33" "$(cat "$ST/version_code")"
has "rollback: history records the rollback" "$(cat "$HISTORY" 2>/dev/null)" "ROLLED BACK v3.1.0 -> v3.0.3"

# F041: candidate unhealthy while the node was stopped -> rollback also verified without RPC
reset_device 33 3.0.3 z0dsha-33 1; touch "$ST/files/z0/run/stopped"; RPC_MODE=forbidden; INSTALL_BEHAVIOR=service; HEALTH_TIMEOUT=3
out=$(deploy_with "$CAND_FAIL"); rc=$?
check "F041: stopped-node candidate failure rolls back and verifies the rollback without RPC (exit 3)" "3" "$rc"
has "F041: rollback without RPC verified" "$out" "ROLLBACK OK"
check "F041: rollback restored version 33" "33" "$(cat "$ST/version_code")"

echo
echo "update_android.sh tests: $pass passed, $fail failed"
rm -rf "$TMP"
[ "$fail" -eq 0 ]
