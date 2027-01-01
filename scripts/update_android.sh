#!/usr/bin/env bash
# update_android.sh — release check, ARM64 rebuild and safe APK deployment for Gabara Z0 Node.
#
#   bash scripts/update_android.sh                        # check only: installed vs latest GitHub releases
#                                                         # (a feed that cannot be fetched is reported as
#                                                         #  "check failed for <repo>" and exits non-zero)
#   bash scripts/update_android.sh --deploy [apk] [--graceful] [--force]
#                                                         # deploy a built APK through the verified flow:
#                                                         #   checksum + signature -> backup current APK
#                                                         #   -> record voter key/journal hashes + height
#                                                         #   -> wallet-busy guard (refused while a wallet
#                                                         #    job or a z0-wallet/pa2-prover/sa2-prover
#                                                         #    process runs; the optional long-running
#                                                         #    staking daemon "z0-wallet ... staking-daemon"
#                                                         #    is NOT a wallet job and does not block)
#                                                         #   -> pm install -r -> post-install checks
#                                                         #   (service up, RPC getinfo, chain_id/version,
#                                                         #   height not regressed, voter journal/key
#                                                         #   unchanged, no corrupt-store errors; a first
#                                                         #   replay of the saved blocks is waited for while
#                                                         #   its percentage advances)
#                                                         #   -> on failure: automatic rollback to the
#                                                         #   backup APK and re-verification.
#                                                         # Default APK: dist/apk/z0node-release.apk when
#                                                         # Z0_RELEASE=1, else dist/apk/z0node.apk (or --apk).
#                                                         # [--graceful] stops a RUNNING node with SIGTERM
#                                                         # (run/ctl stop) and starts it again after the
#                                                         # install (also when the install-time wallet guard
#                                                         # refuses); a node that was already stopped on purpose
#                                                         # (run/stopped, run/user-stopped, low-storage hold) is
#                                                         # never started: its update is verified without RPC
#                                                         # (installed version/versionCode, bundled bin/z0d
#                                                         # hash, migration marker when the service runs,
#                                                         # dashboard).
#                                                         # [--force] only overrides an UNREADABLE wallet-busy
#                                                         # state; it never overrides a detected busy job.
#   bash scripts/update_android.sh --build [--graceful] [--force] [--apk file]
#                                                         # rebuild the ARM64 binaries + debuggable
#                                                         # test-signed APK from this repository's
#                                                         # native/ sources, then --deploy the APK this
#                                                         # build produced: dist/apk/z0node.apk
#                                                         # (Z0_RELEASE=0).
#                                                         # --build with Z0_RELEASE=1 is refused before
#                                                         # building: the release APK is non-debuggable
#                                                         # and cannot go through the verified deploy
#                                                         # flow. Build it with scripts/build_android.sh
#                                                         # then Z0_RELEASE=1 bash scripts/build_apk.sh;
#                                                         # official releases are installed in-app or
#                                                         # with adb install -r.
#
# IMPORTANT (F029): the verified deploy flow reads and writes the device through
# `adb shell run-as com.gabara.z0node`, which Android refuses for a non-debuggable app. It
# therefore needs a debuggable test-signed build (Z0_RELEASE=0, android:debuggable="true").
# A non-debuggable release APK (Z0_RELEASE=1) and a non-debuggable installed app are refused up
# front with a clear message. The verified flow also requires USB debugging on the tablet.
#
# Wallet-busy probe details: the probe reads `adb shell ps -A`; a z0-wallet process is then
# checked through `run-as cat /proc/<pid>/cmdline` and only a z0-wallet process that is NOT the
# staking daemon (`... staking-daemon ...`, the optional long-running attestation daemon) is a
# wallet job (F142: the daemon never blocks an install). pa2-prover/sa2-prover always block.
# A successful adb forward followed by curl 52/56 means nothing listens on the device's
# 127.0.0.1:8080 (dashboard not running) and counts as idle; curl 7, a failed forward, an
# unreadable/empty token or any other failure is unknown (fail closed unless --force). An HTTP
# 404 from a dashboard older than WP4 falls back to GET /api/status wallet.busy_job.
#
# The tablet's z0-updater checks the official GitHub releases every 6 h and shows the result in
# the dashboard "Updates" card. Official releases ship x86_64 binaries only, so a newer upstream
# tag is integrated here on a PC (refresh native/z0, re-check the patches, run --build).
#
# Exit codes: 0 ok / up to date, 1 refused or failed before install, 2 install failed,
# 3 rolled back (candidate rejected), 4 rollback failed/unverified, 5 refused by the
# wallet-busy guard (nothing installed), 2 (check mode) release feed unreachable.
#
# Test tunables (host tests only; defaults are safe for real use): Z0_HEALTH_TIMEOUT (240 s),
# Z0_HEALTH_SLEEP (5 s), Z0_REPLAY_MAX_SECS (7200 s total replay bound), Z0_FEED_BASE
# (loopback-only override for the Atom feed base), Z0_WALLET_PROBE_PORT (19931).
#
# Needs: a connected tablet with USB debugging (adb), JDK 17 + Android build-tools for the APK
# checks (same lookup as build_apk.sh), curl.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INSTALLED="$ROOT/config/installed-releases.json"
PKG="com.gabara.z0node"
export MSYS_NO_PATHCONV=1
ADB="${ADB:-}"
if [ -z "$ADB" ]; then
  if [ -x "$ROOT/tools/platform-tools/adb.exe" ]; then ADB="$ROOT/tools/platform-tools/adb.exe"
  elif [ -x "$ROOT/tools/platform-tools/adb" ]; then ADB="$ROOT/tools/platform-tools/adb"
  elif command -v adb >/dev/null 2>&1; then ADB="$(command -v adb)"
  else echo "update_android.sh: adb not found (set ADB=/path/to/adb or put platform-tools under tools/)" >&2; exit 1; fi
fi
fx() { if [ -f "$1.exe" ]; then echo "$1.exe"; else echo "$1"; fi; }
JDK="${Z0_JDK_BIN:-}"
if [ -z "$JDK" ]; then for d in "$ROOT"/tools/android/ext/jdk-*/bin; do [ -d "$d" ] && JDK="$d" && break; done; fi
BT="${Z0_BUILD_TOOLS_DIR:-}"
if [ -z "$BT" ]; then for d in "$ROOT"/tools/android/ext/android-*; do [ -d "$d" ] && { ls "$d"/aapt2 "$d"/aapt2.exe >/dev/null 2>&1 && BT="$d" && break; }; done; fi
if [ -z "$JDK" ] || [ ! -d "$JDK" ] || [ -z "$BT" ] || [ ! -d "$BT" ]; then
  echo "update_android.sh: JDK 17 and Android build-tools are needed for the APK checks (Z0_JDK_BIN, Z0_BUILD_TOOLS_DIR; see docs/BUILD_GUIDE.md)" >&2; exit 1
fi
JAVA="$(fx "$JDK/java")"
BACKUPS="$ROOT/dist/apk/backups"
HISTORY="$ROOT/dist/apk/update-history.log"
mkdir -p "$BACKUPS"
HEALTH_TIMEOUT="${Z0_HEALTH_TIMEOUT:-240}"
HEALTH_SLEEP="${Z0_HEALTH_SLEEP:-5}"
REPLAY_MAX_SECS="${Z0_REPLAY_MAX_SECS:-7200}"
FEED_BASE="${Z0_FEED_BASE:-https://github.com}"
case "$FEED_BASE" in
  https://github.com|http://127.0.0.1:[0-9]*|http://localhost:[0-9]*) ;;
  *) FEED_BASE="https://github.com" ;;
esac

# build_apk_path: output name of scripts/build_apk.sh for the current Z0_RELEASE (F040).
build_apk_path() {
  if [ "${Z0_RELEASE:-0}" = "1" ]; then echo "$ROOT/dist/apk/z0node-release.apk"; else echo "$ROOT/dist/apk/z0node.apk"; fi
}

MODE="check"; APK=""; GRACEFUL="${Z0_GRACEFUL:-0}"; FORCE="${Z0_FORCE:-0}"
case "${1:-}" in
  --deploy)
    MODE="deploy"; shift
    while [ $# -gt 0 ]; do
      case "$1" in
        --graceful) GRACEFUL=1 ;;
        --force) FORCE=1 ;;
        --apk) shift; APK="${1:-}" ;;
        *) APK="$1" ;;
      esac
      shift
    done
    if [ -z "$APK" ]; then APK="$(build_apk_path)"; fi ;;
  --build)
    MODE="build"; shift
    while [ $# -gt 0 ]; do
      case "$1" in
        --graceful) GRACEFUL=1 ;;
        --force) FORCE=1 ;;
        --apk) shift; APK="${1:-}" ;;
        *) APK="$1" ;;
      esac
      shift
    done ;;
  --help|-h) awk 'NR > 1 { if ($0 !~ /^#/) exit; print }' "$0"; exit 0 ;;
  "")       MODE="check" ;;
  *) echo "usage: update_android.sh [--deploy [apk] [--graceful] [--force] | --build [--graceful] [--force] [--apk file]]"; exit 1 ;;
esac

# latest_tag <repo>: newest release tag from the repository's releases.atom feed. Prints the tag
# and returns 0 only when the feed was fetched (HTTP 200), looks like an Atom feed and carries a
# release tag; curl/network/DNS/HTTP/parse failures return non-zero (F099: never mistaken for
# "up to date").
latest_tag() {
  local repo="$1" out rc code body tag
  out=$(curl -s -m 25 -w '\n%{http_code}' "$FEED_BASE/$repo/releases.atom" 2>/dev/null)
  rc=$?
  [ "$rc" -eq 0 ] || return 1
  code=$(printf '%s' "$out" | tail -n 1 | tr -d '\r')
  [ "$code" = "200" ] || return 1
  body=$(printf '%s' "$out" | sed '$d')
  printf '%s' "$body" | grep -q '<feed' || return 1
  tag=$(printf '%s' "$body" | grep -o 'releases/tag/[^"]*' | head -1 | sed 's|releases/tag/||')
  [ -n "$tag" ] || return 1
  printf '%s\n' "$tag"
}
get_installed() {
  grep -o "\"$1\": *\"[^\"]*\"" "$INSTALLED" | head -1 | sed 's/.*: *"\([^"]*\)"/\1/'
}
ver_gt() { # true if $1 > $2 (version sort, leading v ignored)
  local a b
  a=$(echo "$1" | sed 's/^v//'); b=$(echo "${2:-0}" | sed 's/^v//')
  [ -n "$a" ] && [ "$a" != "$b" ] && [ "$(printf '%s\n%s\n' "$b" "$a" | sort -V | tail -1)" = "$a" ]
}
log() { echo "[$(date +%H:%M:%S)] $*" >&2; }   # progress goes to stderr so $(wait_healthy_running ...) keeps the verdict on stdout and the operator sees progress live
hist() { echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) $*" >> "$HISTORY"; }

# ---------------------------------------------------------------- device helpers
W() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }
dev() { "$ADB" shell "$@" 2>/dev/null | tr -d '\r'; }
jget() { printf '%s' "$1" | grep -o "\"$2\":[^,}]*" | head -1 | sed 's/^"[^"]*"://' | tr -d '"'; }
jpeer() { printf '%s' "$1" | grep -o '"peers":{"count":[0-9]*' | head -1 | grep -o '[0-9]*$'; }
rpc() {
  local tok
  tok=$(dev "run-as $PKG cat files/z0/data/rpc-token" | tr -d '\r\n')
  [ -n "$tok" ] || return 1
  "$ADB" forward tcp:19930 tcp:9930 >/dev/null 2>&1
  curl -s -m 8 -H "Authorization: Bearer $tok" -H "Content-Type: application/json" \
       -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":[]}" http://127.0.0.1:19930/
}
dev_sha() { dev "run-as $PKG sha256sum $1" | awk '{print $1}'; }
apk_version() { "$(fx "$BT/aapt2")" dump badging "$(W "$1")" 2>/dev/null | head -1 | sed -n "s/.*versionCode='\([0-9]*\)' versionName='\([^']*\)'.*/\1 \2/p"; }
# F029: a debuggable APK carries application-debuggable in aapt2 badging; the verified flow
# needs run-as, which Android only allows for a debuggable app.
apk_is_debuggable() { "$(fx "$BT/aapt2")" dump badging "$(W "$1")" 2>/dev/null | grep -q 'application-debuggable'; }
run_as_available() { [ "$(dev "run-as $PKG sh -c 'echo ok'" | tr -d '\r\n')" = "ok" ]; }
apksigner() { "$JAVA" -jar "$(W "$BT/lib/apksigner.jar")" "$@"; }
apk_asset_sha() { unzip -p "$1" "assets/bin/$2" 2>/dev/null | sha256sum | awk '{print $1}'; }

# snapshot of the voter's critical files: voter key, journal, voter.json, genesis.json
snapshot_voter() {
  VKEY=$(dev_sha files/z0/data/voter/voter.key)
  VJOURNAL=$(dev_sha files/z0/data/voter/votes)
  VJSON=$(dev_sha files/z0/data/voter/voter.json)
  GENESIS=$(dev_sha files/z0/data/genesis.json)
}

# graceful_stop: ask the app (run/ctl stop) to stop z0d with SIGTERM (its graceful stop: peers
# dropped, node lock taken, vote journal fsynced) and wait until z0d and z0-voter are gone.
# Only used for a node that is RUNNING (STOP_MODE empty); the caller then starts it again.
graceful_stop() {
  local t0=$SECONDS z v
  dev "run-as $PKG sh -c 'echo stop > files/z0/run/ctl'"
  while [ $((SECONDS - t0)) -lt 120 ]; do
    z=$(dev 'pidof z0d'); v=$(dev 'pidof z0-voter')
    if [ -z "$z" ] && [ -z "$v" ]; then
      echo "   graceful stop OK after $((SECONDS - t0))s (z0d and z0-voter exited; run/stopped set)"
      return 0
    fi
    sleep 2
  done
  echo "   graceful stop TIMED OUT after 120s (z0d=$z voter=$v)"
  return 1
}

# start_if_stopped: called ONLY after this script stopped a running node with --graceful
# (DID_GRACEFUL_STOP=1). A node that was already stopped on purpose before the deploy is never
# started (run/stopped, run/user-stopped and low-storage holds are preserved).
start_if_stopped() {
  local st
  st=$(dev "run-as $PKG sh -c 'test -f files/z0/run/stopped && echo yes'")
  if [ "$st" = "yes" ]; then
    dev "run-as $PKG sh -c 'echo start > files/z0/run/ctl'"
    echo "   wrote run/ctl start (node had been stopped by --graceful before the install)"
  fi
}

# ---------------------------------------------------------------- wallet-busy guard (F042)
# wallet_procs: prints the z0-wallet / pa2-prover / sa2-prover processes that make a wallet job
# active, or returns non-zero when the process list itself is unreadable (the caller fails
# closed). The optional staking daemon is a `z0-wallet` process too, but it is the long-running
# attestation daemon (`z0-wallet ... staking-daemon ...`), not a wallet job: an install stops it
# intentionally (the in-app flow warns that automatic attestations must be restarted) and it
# must never block a deploy (F142). It is identified the same way the app identifies it
# (dashboard/src/wallet.rs): argv[0] basename `z0-wallet` AND an argument exactly equal to
# `staking-daemon`, read from /proc/<pid>/cmdline through run-as. Any other z0-wallet process
# (a wallet CLI job) and pa2-prover/sa2-prover stay busy; an unreadable cmdline stays busy.
wallet_procs() {
  local ps pids pid tmp busy=""
  ps=$(dev 'ps -A' 2>/dev/null)
  [ -n "$ps" ] || ps=$(dev 'ps' 2>/dev/null)
  [ -n "$ps" ] || return 1
  busy=$(printf '%s\n' "$ps" | awk 'NR > 1 { n = $NF; if (n == "pa2-prover" || n == "sa2-prover") print n }')
  pids=$(printf '%s\n' "$ps" | awk 'NR > 1 && $NF == "z0-wallet" { print $2 }')
  tmp="${BACKUPS:-${TMPDIR:-/tmp}}/.wallet-cmdline.$$"
  for pid in $pids; do
    case "$pid" in
      ''|*[!0-9]*) busy="$busy z0-wallet"; continue ;;
    esac
    if : > "$tmp" 2>/dev/null; then
      dev "run-as $PKG cat /proc/$pid/cmdline" > "$tmp" 2>/dev/null
      # argv is NUL-separated in /proc/<pid>/cmdline; 0 = staking daemon (not a job), 1 = busy.
      if ! tr -d '\r' < "$tmp" | tr '\0' '\n' | awk 'NR == 1 { b = $0; sub(/.*\//, "", b); if (b == "z0-wallet") w = 1 } NR > 1 && $0 == "staking-daemon" { d = 1 } END { exit ((w && d) ? 0 : 1) }'; then
        busy="$busy z0-wallet"
      fi
      rm -f "$tmp" 2>/dev/null
    else
      busy="$busy z0-wallet"
    fi
  done
  for n in $busy; do echo "$n"; done | sort -u | tr '\n' ' '
  return 0
}

# wallet_busy_probe: 0 = definitely idle, 1 = busy (wallet/prover process, running wallet job or
# pending app update), 2 = state could not be read. Sets WALLET_BUSY_WHY. Read-only: adb shell
# ps, run-as cat dashboard-token, adb forward + loopback GET /api/wallet/busy (the tiny
# in-memory endpoint — no node RPC, answers in ms). The token is never printed.
# Fail-closed rules (WP4 review): the token read must prove run-as works and the token file is
# absent, or return a non-empty token; an empty/unreadable token is unknown, not idle. A failed
# `adb forward` is unknown. Through a working adb forward the host adb accepts the connection
# and closes it when nothing listens on the device's 127.0.0.1:8080, so "dashboard not
# running" is curl exit 52/56 (empty reply / recv failure), NOT exit 7; curl 7 with a working
# forward is unknown. On HTTP 404 (a dashboard older than WP4 without /api/wallet/busy) the
# probe falls back to GET /api/status and reads wallet.busy_job, like the native guard.
wallet_busy_probe() {
  local procs tok_mode tok resp rc code body bjob busy pupd port="${Z0_WALLET_PROBE_PORT:-19931}"
  WALLET_BUSY_WHY=""
  procs=$(wallet_procs) || { WALLET_BUSY_WHY="process list unreadable (adb shell ps)"; return 2; }
  if [ -n "$procs" ]; then WALLET_BUSY_WHY="wallet/prover process running: ${procs% }"; return 1; fi
  if [ "$(dev "run-as $PKG sh -c 'echo ok'")" != "ok" ]; then
    WALLET_BUSY_WHY="run-as $PKG failed (cannot read the dashboard token)"; return 2
  fi
  if [ "$(dev "run-as $PKG sh -c 'test -f files/z0/run/dashboard-token && echo yes'")" != "yes" ]; then
    return 0   # no token file: the dashboard never ran, so no wallet job exists
  fi
  tok=$(dev "run-as $PKG cat files/z0/run/dashboard-token" | tr -d '\r\n')
  if [ -z "$tok" ]; then WALLET_BUSY_WHY="dashboard token file is empty or unreadable"; return 2; fi
  if ! "$ADB" forward "tcp:$port" tcp:8080 >/dev/null 2>&1; then
    "$ADB" forward --remove "tcp:$port" >/dev/null 2>&1 || true
    WALLET_BUSY_WHY="adb forward tcp:$port -> tcp:8080 failed"; return 2
  fi
  resp=$(curl -s -m 8 -w '\n%{http_code}' -H "Cookie: z0dash=$tok" -H 'Accept: application/json' "http://127.0.0.1:$port/api/wallet/busy" 2>/dev/null)
  rc=$?
  if [ "$rc" -eq 0 ] && [ "$(printf '%s' "$resp" | tail -n 1 | tr -d '\r')" = "404" ]; then
    # Older (pre-WP4) dashboard without /api/wallet/busy: fall back to /api/status.
    resp=$(curl -s -m 8 -w '\n%{http_code}' -H "Cookie: z0dash=$tok" -H 'Accept: application/json' "http://127.0.0.1:$port/api/status" 2>/dev/null)
    rc=$?
    "$ADB" forward --remove "tcp:$port" >/dev/null 2>&1 || true
    if [ "$rc" -ne 0 ]; then
      case "$rc" in 52|56) return 0 ;; esac   # working adb forward, nothing on device :8080 => dashboard not running
      WALLET_BUSY_WHY="dashboard status probe failed (curl exit $rc)"; return 2
    fi
    code=$(printf '%s' "$resp" | tail -n 1 | tr -d '\r')
    case "$code" in 2??) ;; *) WALLET_BUSY_WHY="older dashboard status probe returned HTTP ${code:-none}"; return 2 ;; esac
    body=$(printf '%s' "$resp" | sed '$d')
    printf '%s' "$body" | grep -q '"wallet"' || { WALLET_BUSY_WHY="older dashboard status has no wallet state"; return 2; }
    bjob=$(jget "$body" busy_job)
    if [ -n "$bjob" ] && [ "$bjob" != "null" ]; then WALLET_BUSY_WHY="wallet job in progress (job ${bjob})"; return 1; fi
    if printf '%s' "$body" | grep -Eq '"busy_job": *null'; then return 0; fi
    WALLET_BUSY_WHY="older dashboard status is unreadable"; return 2
  fi
  "$ADB" forward --remove "tcp:$port" >/dev/null 2>&1 || true
  if [ "$rc" -ne 0 ]; then
    case "$rc" in
      52|56) return 0 ;;   # working adb forward, nothing on device :8080 => dashboard not running => no wallet job
      7) WALLET_BUSY_WHY="dashboard busy probe failed (curl exit 7 through a working adb forward)"; return 2 ;;
      *) WALLET_BUSY_WHY="dashboard busy probe failed (curl exit $rc)"; return 2 ;;
    esac
  fi
  code=$(printf '%s' "$resp" | tail -n 1 | tr -d '\r')
  case "$code" in 2??) ;; *) WALLET_BUSY_WHY="dashboard busy probe returned HTTP ${code:-none}"; return 2 ;; esac
  body=$(printf '%s' "$resp" | sed '$d')
  bjob=$(jget "$body" busy_job); busy=$(jget "$body" busy); pupd=$(jget "$body" update_pending)
  if [ "$pupd" = "true" ]; then WALLET_BUSY_WHY="an app update is already pending on the device"; return 1; fi
  if [ "$busy" = "true" ] || { [ -n "$bjob" ] && [ "$bjob" != "null" ]; }; then
    WALLET_BUSY_WHY="wallet job in progress${bjob:+ (job ${bjob})}"
    return 1
  fi
  if [ "$busy" = "false" ] && [ "$bjob" = "null" ]; then return 0; fi
  WALLET_BUSY_WHY="dashboard busy probe unreadable"; return 2
}

# wallet_guard <stage>: refuses (return 5) while a wallet operation is active; when the state
# cannot be read it refuses too unless --force was passed (which only overrides "unknown").
wallet_guard() {
  local stage="$1" st
  wallet_busy_probe; st=$?
  if [ "$st" -eq 0 ]; then return 0; fi
  if [ "$st" -eq 1 ]; then
    echo "REFUSED (${stage}): wallet operation in progress — ${WALLET_BUSY_WHY}. Nothing was installed; wait for it to finish and run the deploy again."
    hist "DEPLOY REFUSED (${stage}): wallet busy — ${WALLET_BUSY_WHY}"
    return 5
  fi
  if [ "$FORCE" = "1" ]; then
    echo "   WARNING (--force): wallet-busy state could not be read (${WALLET_BUSY_WHY}) — proceeding anyway"
    return 0
  fi
  echo "REFUSED (${stage}): could not confirm that no wallet operation is running (${WALLET_BUSY_WHY}). Pass --force to deploy anyway; nothing was installed."
  hist "DEPLOY REFUSED (${stage}): wallet busy state unknown — ${WALLET_BUSY_WHY}"
  return 5
}

# health_cmp <pre_h> <pre_chain> <pre_proto> <height> <chain> <proto>
# Prints why the candidate getinfo is incompatible with the pre-install baseline, or nothing.
# A zero/empty baseline means the node was stopped (or not answering) before the install: the
# candidate must answer with a complete, valid getinfo, but there is nothing to compare against.
# (Before this check existed, a stopped pre-install node recorded pre_proto="" and the healthy
# candidate was rejected with "protocol_version changed (1)" — a false rollback.)
health_cmp() {
  local pre_h="$1" pre_chain="$2" pre_proto="$3" height="$4" chain="$5" proto="$6"
  if [ -z "$height" ] || [ -z "$chain" ] || [ -z "$proto" ]; then
    echo "rpc getinfo incomplete (height='$height' chain='$chain' proto='$proto')"; return
  fi
  case "$height" in *[!0-9]*) echo "rpc getinfo has a non-numeric height ($height)"; return;; esac
  case "$pre_h" in ''|*[!0-9]*) pre_h=0;; esac
  if [ "$pre_h" -gt 0 ] && [ "$height" -lt $((pre_h - 30)) ]; then
    echo "height $height < pre-install $pre_h - 30"; return
  fi
  if [ -n "$pre_chain" ] && [ "$chain" != "$pre_chain" ]; then echo "chain_id changed ($chain)"; return; fi
  if [ -n "$pre_proto" ] && [ "$proto" != "$pre_proto" ]; then echo "protocol_version changed ($proto)"; return; fi
}

# ---------------------------------------------------------------- replay-aware health (F028)
# replay_state < z0d.log tail: mirrors ReplayLog.parse in the app (the last startup line wins).
# Prints "replaying <pct>" (a "z0d: loading blocks N%" line, N < 100), "opened" (the store
# finished opening: "z0d: height H (replayed R blocks)"), "ready" ("z0d: RPC on http") or
# "starting" (no startup line yet).
replay_state() {
  awk '
    /z0d: loading blocks [0-9]+%/ { if (match($0, /loading blocks [0-9]+/)) { p = substr($0, RSTART + 15, RLENGTH - 15); if (p + 0 < 100) st = "replaying " p } }
    /z0d: height [0-9]+ \(replayed [0-9]+ blocks\)/ { st = "opened" }
    /z0d: RPC on http/ { st = "ready" }
    END { if (st == "") print "starting"; else print st }
  '
}
z0d_log_tail() { dev "run-as $PKG tail -c 8000 files/z0/logs/z0d.log"; }
# z0d_log_age: seconds since logs/z0d.log was last written on the device, or empty when unknown.
z0d_log_age() {
  local mt dn
  mt=$(dev "run-as $PKG stat -c %Y files/z0/logs/z0d.log" | tr -d ' \r\n')
  dn=$(dev 'date +%s' | tr -d ' \r\n')
  case "$mt" in ''|*[!0-9]*) return;; esac
  case "$dn" in ''|*[!0-9]*) return;; esac
  echo $((dn - mt))
}

# wait_healthy_running <pre_height> <pre_chain> <pre_proto> <expect_z0d_sha> <expect_versionName> <timeout_s>
# prints the failing reason on stdout and returns non-zero when the node is not healthy.
# F028: z0 3.0.x replays the stored block store when it opens (after a core update, or after an
# unclean stop) before z0-voter and RPC start; the tablet's 3.0.2->3.0.3 update replayed 48,328
# blocks in about 5 minutes, and the replay grows with the chain. While z0d is replaying (or has
# just started and is writing z0d.log) this is NOT a failure: the deadline is extended every
# time the logged percentage advances (or the log stays fresh), up to REPLAY_MAX_SECS total, and
# RPC/voter are not required until the replay has finished.
wait_healthy_running() {
  local pre_h="$1" pre_chain="$2" pre_proto="$3" exp_z0d_sha="$4" exp_ver="$5" timeout="$6"
  local t0=$SECONDS deadline=$((SECONDS + timeout)) hard_deadline=$((SECONDS + REPLAY_MAX_SECS))
  local reason="" ok_streak=0 info height tip version chain proto peers z v d bin_sha cur_ver bad svc_tail svc_size since starts ratel
  local rstate="" rpct="" replaying_now=0 last_pct="" last_note="" log_age
  # Also take the second confirmation sample when the first healthy sample landed in the last poll
  # interval before the deadline (ok_streak == 1): the 2-sample confirmation may finish after the
  # nominal timeout, so a node that recovered at the deadline edge is not falsely declared unhealthy.
  # (Negative cases keep ok_streak == 0 and the same number of iterations.)
  while [ "$SECONDS" -lt "$deadline" ] || [ "$ok_streak" -eq 1 ]; do
    reason=""
    z=$(dev 'pidof z0d'); v=$(dev 'pidof z0-voter'); d=$(dev 'pidof z0-dashboard')
    replaying_now=0
    rstate=""
    if [ -n "$z" ]; then
      rstate=$(z0d_log_tail | replay_state)
      case "$rstate" in
        "replaying "*)
          rpct="${rstate#replaying }"
          replaying_now=1
          if [ "$rpct" != "$last_pct" ]; then
            last_pct="$rpct"
            deadline=$((SECONDS + timeout)); [ "$deadline" -gt "$hard_deadline" ] && deadline=$hard_deadline
            if [ "$last_note" != "replay" ]; then
              log "   z0d is replaying its saved block store (${rpct}%) — the deadline is extended while the replay makes progress"
              last_note="replay"
            fi
          fi
          log_age=$(z0d_log_age)
          case "$log_age" in
            ''|*[!0-9]*) ;;
            *) if [ "$log_age" -le 90 ]; then deadline=$((SECONDS + timeout)); [ "$deadline" -gt "$hard_deadline" ] && deadline=$hard_deadline; fi ;;
          esac
          ;;
        opened|ready)
          if [ "$last_note" = "replay" ] || [ "$last_note" = "replaying" ]; then
            log "   replay finished (${rstate}) — waiting for RPC, voter and journal lock"
            deadline=$((SECONDS + timeout)); [ "$deadline" -gt "$hard_deadline" ] && deadline=$hard_deadline
          fi
          last_note="ready"
          ;;
        *)
          # z0d started but has not printed "loading blocks N%" yet (the first ~1% of a replay,
          # or a normal start): recent z0d.log writes mean it is opening its store — wait.
          log_age=$(z0d_log_age)
          case "$log_age" in
            ''|*[!0-9]*) ;;
            *)
              if [ "$log_age" -le 90 ]; then
                replaying_now=1
                deadline=$((SECONDS + timeout)); [ "$deadline" -gt "$hard_deadline" ] && deadline=$hard_deadline
                if [ "$last_note" != "replay" ]; then
                  log "   z0d is opening its block store (recent z0d.log activity) — waiting; the deadline is extended while the log stays active"
                  last_note="replay"
                fi
              fi
              ;;
          esac
          ;;
      esac
    fi
    # definitive failure signs (checked regardless of the RPC/replay state): a candidate whose
    # z0d cannot exec, or dies immediately over and over, will never become healthy -> fail fast.
    # Only lines written by the newest service instance (after the last "service created") count,
    # so the previous version's log lines cannot trigger a false alarm during rollback; and only
    # once the log has grown past SVC_MARK (the size right before this install started), so the
    # failed candidate's own lines cannot fail the rollback before the restored service starts.
    svc_tail=$(dev "run-as $PKG tail -c 1600 files/z0/logs/service.log")
    svc_size=$(dev "run-as $PKG stat -c %s files/z0/logs/service.log" | tr -d ' ')
    # F028: take the lines after the LAST "service created" (the newest service instance), not
    # the first one in the tail.
    since=$(printf '%s\n' "$svc_tail" | awk '/service created/ { buf = "" } { buf = buf $0 "\n" } END { printf "%s", buf }')
    if [ -n "$since" ] && [ -n "$svc_size" ] && [ -n "${SVC_MARK:-}" ] && [ "$svc_size" -gt "$SVC_MARK" ]; then
      case "$since" in
        *"start z0d failed"*)
          echo "unhealthy: service log shows 'start z0d failed' — the new binary cannot run"
          return 1 ;;
      esac
      if ! printf '%s\n' "$since" | grep -q "z0d running pid"; then
        starts=$(printf '%s\n' "$since" | grep -c "started z0d")
        ratel=$(printf '%s\n' "$since" | grep -c "restart rate limit")
        if [ "$starts" -ge 4 ] || [ "$ratel" -ge 1 ]; then
          echo "unhealthy: z0d restart loop since service start (started z0d x$starts, rate-limit messages $ratel, never stayed up)"
          return 1
        fi
      fi
    fi
    bad=$(dev "run-as $PKG tail -c 3000 files/z0/logs/z0d.log" | grep -aiE "panic|FATAL|corrupt|bad data|database error" | tail -1)
    if [ -n "$bad" ]; then
      echo "unhealthy: z0d.log error: $bad"
      return 1
    fi
    if [ "$replaying_now" = "1" ]; then
      # healthy replay in progress: RPC and z0-voter are not up yet by design; keep waiting.
      reason="z0d is replaying its saved block store (${rstate}) — waiting, not a failure"
      ok_streak=0
      sleep "$HEALTH_SLEEP"
      continue
    fi
    info=$(rpc getinfo 2>/dev/null)
    if [ -z "$info" ] || ! printf '%s' "$info" | grep -q '"result"'; then
      reason="rpc getinfo not answering"
    else
      height=$(jget "$info" height); tip=$(jget "$info" tip_height)
      version=$(printf '%s' "$info" | grep -o '"version":"[^"]*"' | head -1 | sed 's/.*:"//;s/"$//')
      chain=$(jget "$info" chain_id); proto=$(jget "$info" protocol_version); peers=$(jpeer "$info")
      reason=$(health_cmp "$pre_h" "$pre_chain" "$pre_proto" "$height" "$chain" "$proto")
    fi
    if [ -z "$reason" ]; then
      { [ -n "$z" ] && [ -n "$v" ] && [ -n "$d" ]; } || reason="process missing (z0d=$z voter=$v dashboard=$d)"
    fi
    if [ -z "$reason" ]; then
      # Kernel file locks: the running z0-voter holds flock(2) on votes.lock for its whole life
      # (Voter::open fails and the process exits if the journal is locked) and the kernel
      # releases it when the process dies; there is no owner-pid file any more.
      case "$v" in *" "*) reason="more than one z0-voter running ($v)";; esac
      [ -n "$reason" ] || [ "$(dev "run-as $PKG sh -c 'test -f files/z0/data/voter/votes.lock && echo yes'")" = "yes" ] || reason="voter journal lock file missing (voter has not opened the vote journal)"
    fi
    if [ -z "$reason" ] && [ -n "$exp_z0d_sha" ]; then
      bin_sha=$(dev_sha files/z0/bin/z0d)
      [ "$bin_sha" = "$exp_z0d_sha" ] || reason="installed bin/z0d sha $bin_sha != expected $exp_z0d_sha (assets not refreshed)"
    fi
    if [ -z "$reason" ] && [ -n "$exp_ver" ]; then
      cur_ver=$(dev "dumpsys package $PKG" | sed -n 's/.*versionName=\([^ ]*\).*/\1/p' | head -1)
      [ "$cur_ver" = "$exp_ver" ] || reason="installed versionName $cur_ver != expected $exp_ver"
    fi
    if [ -z "$reason" ]; then
      ok_streak=$((ok_streak + 1))
      if [ "$ok_streak" -ge 2 ]; then
        echo "healthy: z0d=$z voter=$v dashboard=$d height=$height tip=$tip peers=$peers version=$version"
        return 0
      fi
    else
      ok_streak=0
    fi
    sleep "$HEALTH_SLEEP"
  done
  echo "unhealthy after ${timeout}s: $reason"
  return 1
}

# wait_healthy_stopped <expect_z0d_sha> <expect_versionName> <expect_versionCode> <timeout_s>
# F041: verifies an update installed while the node was intentionally stopped (STOP_MODE:
# "node" = run/stopped in the dashboard, "low" = low-storage hold run/low_storage.flag,
# "user" = all services stopped run/user-stopped). Never needs RPC and never starts the node.
# Checks the installed versionName/versionCode, the bundled bin/z0d hash, the v3 migration
# marker (when the service restarts and disk space allows it) and the dashboard process.
wait_healthy_stopped() {
  local exp_z0d_sha="$1" exp_ver="$2" exp_code="$3" timeout="$4"
  local t0=$SECONDS deadline=$((SECONDS + timeout)) reason="" ok_streak=0
  local cur_ver cur_code bin_sha d mig mcomp mcode need_service=1 need_mig=1
  case "$STOP_MODE" in
    user) need_service=0; need_mig=0 ;;
    low) need_service=1; need_mig=0 ;;
    *) need_service=1; need_mig=1 ;;
  esac
  # Also take the second confirmation sample when the first healthy sample landed in the last poll
  # interval before the deadline (ok_streak == 1): the 2-sample confirmation may finish after the
  # nominal timeout, so a node that recovered at the deadline edge is not falsely declared unhealthy.
  # (Negative cases keep ok_streak == 0 and the same number of iterations.)
  while [ "$SECONDS" -lt "$deadline" ] || [ "$ok_streak" -eq 1 ]; do
    reason=""
    cur_ver=$(dev "dumpsys package $PKG" | sed -n 's/.*versionName=\([^ ]*\).*/\1/p' | head -1)
    cur_code=$(dev "dumpsys package $PKG" | sed -n 's/.*versionCode=\([0-9]*\).*/\1/p' | head -1)
    [ "$cur_ver" = "$exp_ver" ] || reason="installed versionName '$cur_ver' != expected '$exp_ver'"
    if [ -z "$reason" ] && [ -n "$exp_code" ] && [ -n "$cur_code" ] && [ "$cur_code" != "$exp_code" ]; then
      reason="installed versionCode $cur_code != expected $exp_code"
    fi
    if [ -z "$reason" ] && [ -n "$exp_z0d_sha" ]; then
      bin_sha=$(dev_sha files/z0/bin/z0d)
      [ "$bin_sha" = "$exp_z0d_sha" ] || reason="installed bin/z0d sha $bin_sha != expected $exp_z0d_sha (assets not refreshed)"
    fi
    if [ -z "$reason" ] && [ "$need_service" = "1" ]; then
      d=$(dev 'pidof z0-dashboard')
      [ -n "$d" ] || reason="service/dashboard not running after the update"
    fi
    if [ -z "$reason" ] && [ "$need_mig" = "1" ]; then
      mig=$(dev "run-as $PKG cat files/z0/run/migration-v3.json")
      mcomp=$(printf '%s' "$mig" | grep -o '"complete": *[a-z]*' | head -1 | sed 's/.*: *//')
      mcode=$(printf '%s' "$mig" | grep -o '"code": *[0-9]*' | head -1 | sed 's/.*: *//')
      if [ "$mcomp" != "true" ] || [ "$mcode" != "$exp_code" ]; then
        reason="v3 file migration not complete yet (run/migration-v3.json complete=${mcomp:-missing} code=${mcode:-missing}, expected code ${exp_code})"
      fi
    fi
    if [ -z "$reason" ]; then
      ok_streak=$((ok_streak + 1))
      if [ "$ok_streak" -ge 2 ]; then
        case "$STOP_MODE" in
          user) echo "healthy (services stopped on purpose: run/user-stopped): installed v$exp_ver ($exp_code), bundled bin/z0d verified; nothing was started — open the app to finish the v3 file migration" ;;
          low)  echo "healthy (low-storage hold: run/low_storage.flag): installed v$exp_ver ($exp_code), bundled bin/z0d verified, dashboard pid $d; the v3 file migration completes when free space recovers" ;;
          *)    echo "healthy (node stopped on purpose: run/stopped): installed v$exp_ver ($exp_code), bundled bin/z0d verified, migration complete, dashboard pid $d; the node stays stopped" ;;
        esac
        return 0
      fi
    else
      ok_streak=0
    fi
    sleep "$HEALTH_SLEEP"
  done
  echo "unhealthy after ${timeout}s (node stopped: $STOP_MODE): $reason"
  return 1
}

# ---------------------------------------------------------------- deploy
deploy() {
  local apk="$1" ts cand_name cand_code cand_ver cur_ver cur_code cur_apk backup app_path pre_info pre_h pre_chain pre_proto
  local cand_asset_z0d rc
  ts=$(date +%Y%m%d-%H%M%S)
  STOP_MODE=""
  DID_GRACEFUL_STOP=0
  [ -f "$apk" ] || { echo "candidate APK not found: $apk"; return 1; }
  cand_name=$(basename "$apk")
  read -r cand_code cand_ver <<< "$(apk_version "$apk")"
  [ -n "${cand_code:-}" ] || { echo "cannot read version from $apk (aapt2 badging failed)"; return 1; }
  echo "== candidate: $apk  versionCode=$cand_code versionName=$cand_ver"

  # F029: the verified flow needs a debuggable build on both sides (run-as is refused otherwise).
  if ! apk_is_debuggable "$apk"; then
    echo "REFUSED: $cand_name is a non-debuggable (release) build. The verified deploy flow needs a debuggable test-signed build (Z0_RELEASE=0): every device read/check uses 'adb shell run-as $PKG', which Android refuses for non-debuggable installs."
    echo "         Nothing was installed. Official release APKs are installed through the app's own verified update flow (or the owner-approved release procedure), not this script."
    return 1
  fi

  # 1. checksum
  local cand_sha; cand_sha=$(sha256sum "$apk" | awk '{print $1}')
  if [ -f "$apk.sha256" ]; then
    local want; want=$(awk '{print $1}' "$apk.sha256")
    if [ "$want" != "$cand_sha" ]; then echo "CHECKSUM MISMATCH: $cand_sha != $want — refusing to deploy"; return 1; fi
    echo "   checksum OK (sha256 $cand_sha, matches sidecar)"
  else
    echo "   checksum: no sidecar file; computed sha256 $cand_sha"
  fi
  # 2. signature
  apksigner verify "$(W "$apk")" >/dev/null 2>&1 || { echo "SIGNATURE VERIFY FAILED — refusing to deploy"; return 1; }
  echo "   signature OK"

  cand_asset_z0d=$(apk_asset_sha "$apk" z0d)

  # 3. backup the currently installed APK
  app_path=$(dev "pm path $PKG" | sed 's/^package://')
  [ -n "$app_path" ] || { echo "app $PKG is not installed on the tablet"; return 1; }
  if ! run_as_available; then
    echo "REFUSED: 'adb shell run-as $PKG' is not available — the installed app is not debuggable (or USB debugging / run-as is refused on this device). The verified deploy flow needs a debuggable test-signed build; nothing was installed."
    return 1
  fi
  cur_ver=$(dev "dumpsys package $PKG" | sed -n 's/.*versionName=\([^ ]*\).*/\1/p' | head -1)
  cur_code=$(dev "dumpsys package $PKG" | sed -n 's/.*versionCode=\([0-9]*\).*/\1/p' | head -1)
  backup="$BACKUPS/z0node-prev-v${cur_ver}-c${cur_code}-${ts}.apk"
  "$ADB" exec-out cat "$app_path" > "$backup" || true
  local bk_sha; bk_sha=$(sha256sum "$backup" | awk '{print $1}')
  if [ ! -s "$backup" ] || ! apksigner verify "$(W "$backup")" >/dev/null 2>&1; then
    echo "BACKUP FAILED (could not pull a valid copy of the installed APK) — refusing to deploy"; return 1
  fi
  echo "   backup OK: $backup (sha256 $bk_sha)"
  if [ "$cand_sha" = "$bk_sha" ]; then
    echo "candidate is identical to the installed APK — nothing to do"; return 0
  fi
  if [ "$cand_code" -lt "$cur_code" ]; then
    echo "candidate versionCode $cand_code < installed $cur_code (downgrade) — refusing"; return 1
  fi

  # 4. pre-install state. A node stopped on purpose (run/stopped), held by low storage
  # (low_storage.flag) or with all services stopped (run/user-stopped) has no RPC answer and is
  # not expected to come up after the install: STOP_MODE records why, the install proceeds
  # without an RPC baseline and post-install verification requires no running node (F041).
  local pre_user="" pre_stopped="" pre_low=""
  [ "$(dev "run-as $PKG sh -c 'test -f files/z0/run/user-stopped && echo yes'")" = "yes" ] && pre_user=1
  [ "$(dev "run-as $PKG sh -c 'test -f files/z0/run/stopped && echo yes'")" = "yes" ] && pre_stopped=1
  [ "$(dev "run-as $PKG sh -c 'test -f files/z0/run/low_storage.flag && echo yes'")" = "yes" ] && pre_low=1
  if [ -n "$pre_user" ]; then STOP_MODE="user"
  elif [ -n "$pre_low" ]; then STOP_MODE="low"
  elif [ -n "$pre_stopped" ]; then STOP_MODE="node"
  fi
  pre_h=""; pre_chain=""; pre_proto=""
  if [ -n "$STOP_MODE" ]; then
    case "$STOP_MODE" in
      user) echo "   pre-install: all services are stopped on purpose (run/user-stopped) — the update is verified without RPC; open the app afterwards to finish the v3 file migration" ;;
      low)  echo "   pre-install: low-storage hold (run/low_storage.flag) — the node is down by design; the update is verified without RPC (the node is not started)" ;;
      node) echo "   pre-install: node stopped on purpose in the dashboard (run/stopped) — the update is verified without RPC and the node stays stopped" ;;
    esac
    echo "         --graceful is only for a running node; it never starts a node that was stopped on purpose."
  else
    pre_info=$(rpc getinfo 2>/dev/null)
    pre_h=$(jget "$pre_info" height); pre_chain=$(jget "$pre_info" chain_id); pre_proto=$(jget "$pre_info" protocol_version)
    if [ -z "$pre_h" ] || [ "$pre_h" -lt 0 ] || [ -z "$pre_chain" ] || [ -z "$pre_proto" ]; then
      for _ in 1 2 3 4 5 6 7 8 9 10 11 12; do
        sleep 5
        pre_info=$(rpc getinfo 2>/dev/null)
        pre_h=$(jget "$pre_info" height); pre_chain=$(jget "$pre_info" chain_id); pre_proto=$(jget "$pre_info" protocol_version)
        if [ -n "$pre_h" ] && [ "$pre_h" -ge 0 ] && [ -n "$pre_chain" ] && [ -n "$pre_proto" ]; then break; fi
      done
    fi
    if [ -z "$pre_h" ] || [ "$pre_h" -lt 0 ] || [ -z "$pre_chain" ] || [ -z "$pre_proto" ]; then
      echo "WARNING: node RPC not healthy before deploy (height='${pre_h:-}', chain='${pre_chain:-}', proto='${pre_proto:-}')"
      echo "         installing without a pre-install baseline; post-install checks still require a healthy RPC, processes, voter journal lock and bundled binaries, but do not compare unknown values"
      pre_h=0; pre_chain=""; pre_proto=""
    fi
  fi
  snapshot_voter
  echo "   pre-install: height=${pre_h:-0} chain=$pre_chain proto=$pre_proto voter.key=${VKEY:0:12}… journal=${VJOURNAL:0:12}…"
  "$ADB" exec-out run-as "$PKG" cat files/z0/data/installed-releases.json > "$BACKUPS/installed-releases.prev.json" 2>/dev/null || true

  # 4b. wallet-busy guard (F042): refuse while a wallet job or a wallet/prover process is
  # active, so an in-flight send/stake/claim/prover work is never killed by pm install -r.
  wallet_guard "pre-install" || return $?

  if [ "$GRACEFUL" = "1" ]; then
    if [ -n "$STOP_MODE" ]; then
      echo "== graceful stop skipped: the node is already stopped ($STOP_MODE); --graceful never starts a node stopped on purpose"
    else
      echo "== graceful stop of the running node (run/ctl stop -> SIGTERM)"
      if ! graceful_stop; then
        echo "GRACEFUL STOP FAILED — nothing installed; the node is still running"
        return 1
      fi
      DID_GRACEFUL_STOP=1
    fi
  fi

  # 5. install candidate
  echo "== installing $cand_name (pm install -r)"
  SVC_MARK=$(dev "run-as $PKG stat -c %s files/z0/logs/service.log" | tr -d ' ')
  "$ADB" push "$(W "$apk")" /data/local/tmp/z0node-update.apk >/dev/null 2>&1
  # F042: re-check right before pm install (a wallet job may have started during backup/stop).
  # A refusal here must not leave a node that --graceful stopped down (WP4 review): start it
  # again before returning the guard's exit status.
  local wg_st
  wallet_guard "install"; wg_st=$?
  if [ "$wg_st" -ne 0 ]; then
    if [ "$DID_GRACEFUL_STOP" = "1" ]; then
      start_if_stopped
      echo "   the node stopped by --graceful before the install was started again (run/ctl start); nothing was installed"
    fi
    return $wg_st
  fi
  local out; out=$(dev "pm install -r /data/local/tmp/z0node-update.apk")
  echo "   $out"
  if ! printf '%s' "$out" | grep -q "Success"; then
    echo "INSTALL FAILED — the previous version is still installed"
    if [ "$DID_GRACEFUL_STOP" = "1" ]; then start_if_stopped; sleep 3; fi
    hist "DEPLOY FAILED(install) from v$cur_ver to $cand_name v$cand_ver: $out"
    return 2
  fi
  if [ "$DID_GRACEFUL_STOP" = "1" ]; then start_if_stopped; fi

  # 6. post-install compatibility + data-integrity checks
  local verdict post_h
  if [ -n "$STOP_MODE" ]; then
    echo "== post-install verification (node intentionally stopped: $STOP_MODE — installed version, bundled z0d hash, migration marker and service/dashboard without RPC)"
    verdict=$(wait_healthy_stopped "$cand_asset_z0d" "$cand_ver" "$cand_code" "$HEALTH_TIMEOUT"); rc=$?
  else
    echo "== post-install verification (waiting for service restart, RPC, voter, journal lock; a replay extends the wait while it makes progress)"
    verdict=$(wait_healthy_running "$pre_h" "$pre_chain" "$pre_proto" "$cand_asset_z0d" "$cand_ver" "$HEALTH_TIMEOUT"); rc=$?
  fi
  echo "   $verdict"
  if [ $rc -eq 0 ]; then
    snapshot_voter
    local post_bad=""
    # compare against the pre-install snapshot captured in PRE_* globals
    if [ -n "$PRE_VKEY" ] && [ "$VKEY" != "$PRE_VKEY" ]; then post_bad="voter.key changed"; fi
    if [ -n "$PRE_VJOURNAL" ] && [ "$VJOURNAL" != "$PRE_VJOURNAL" ]; then post_bad="vote journal changed"; fi
    if [ -n "$PRE_VJSON" ] && [ "$VJSON" != "$PRE_VJSON" ]; then post_bad="voter.json changed"; fi
    if [ -n "$PRE_GENESIS" ] && [ "$GENESIS" != "$PRE_GENESIS" ]; then post_bad="genesis.json changed"; fi
    if [ -n "$post_bad" ]; then
      echo "   data integrity check FAILED: $post_bad"
    else
      # update the on-device installed-releases.json to the candidate's bundled copy
      unzip -p "$apk" assets/bin/installed-releases.json > "$BACKUPS/installed-releases.cand.json" 2>/dev/null
      if [ -s "$BACKUPS/installed-releases.cand.json" ]; then
        "$ADB" push "$(W "$BACKUPS/installed-releases.cand.json")" /data/local/tmp/z0-ir.json >/dev/null 2>&1
        dev "run-as $PKG sh -c 'cat /data/local/tmp/z0-ir.json > files/z0/data/installed-releases.json'"
      fi
      echo "UPDATE OK: $PKG now v$cand_ver (versionCode $cand_code); voter key + journal preserved"
      if [ -n "$STOP_MODE" ]; then post_h="stopped:$STOP_MODE"; else post_h=$(jget "$(rpc getinfo 2>/dev/null)" height); fi
      hist "DEPLOY OK v$cur_ver -> v$cand_ver (sha256 $cand_sha) height=${pre_h:-0}->$post_h"
      return 0
    fi
  fi

  # 7. rollback
  echo "== ROLLBACK: reinstalling previous APK v$cur_ver"
  "$ADB" push "$(W "$backup")" /data/local/tmp/z0node-rollback.apk >/dev/null 2>&1
  SVC_MARK=$(dev "run-as $PKG stat -c %s files/z0/logs/service.log" | tr -d ' ')
  out=$(dev "pm install -r -d /data/local/tmp/z0node-rollback.apk")
  echo "   $out"
  if ! printf '%s' "$out" | grep -q "Success"; then
    echo "ROLLBACK FAILED: pm install of backup returned: $out"
    hist "ROLLBACK FAILED to v$cur_ver from $cand_name"
    return 4
  fi
  if [ "$DID_GRACEFUL_STOP" = "1" ]; then start_if_stopped; fi
  local rb_asset_z0d; rb_asset_z0d=$(apk_asset_sha "$backup" z0d)
  if [ -n "$STOP_MODE" ]; then
    verdict=$(wait_healthy_stopped "$rb_asset_z0d" "$cur_ver" "$cur_code" "$HEALTH_TIMEOUT"); rc=$?
  else
    verdict=$(wait_healthy_running "$pre_h" "$pre_chain" "$pre_proto" "$rb_asset_z0d" "$cur_ver" "$HEALTH_TIMEOUT"); rc=$?
  fi
  echo "   $verdict"
  if [ $rc -ne 0 ]; then
    echo "ROLLBACK VERIFICATION FAILED — node not healthy after restoring v$cur_ver"
    hist "ROLLBACK VERIFY FAILED to v$cur_ver"
    return 4
  fi
  snapshot_voter
  local post_bad=""
  if [ -n "$PRE_VKEY" ] && [ "$VKEY" != "$PRE_VKEY" ]; then post_bad="voter.key changed"; fi
  if [ -n "$PRE_VJOURNAL" ] && [ "$VJOURNAL" != "$PRE_VJOURNAL" ]; then post_bad="vote journal changed"; fi
  if [ -n "$PRE_GENESIS" ] && [ "$GENESIS" != "$PRE_GENESIS" ]; then post_bad="genesis.json changed"; fi
  if [ -s "$BACKUPS/installed-releases.prev.json" ]; then
    "$ADB" push "$(W "$BACKUPS/installed-releases.prev.json")" /data/local/tmp/z0-ir.json >/dev/null 2>&1
    dev "run-as $PKG sh -c 'cat /data/local/tmp/z0-ir.json > files/z0/data/installed-releases.json'"
  fi
  if [ -n "$post_bad" ]; then
    echo "ROLLBACK DATA CHECK FAILED: $post_bad"; hist "ROLLBACK DATA CHECK FAILED: $post_bad"; return 4
  fi
  echo "ROLLBACK OK: previous version v$cur_ver restored and healthy; voter key + journal intact"
  hist "ROLLED BACK v$cand_ver -> v$cur_ver (candidate rejected)"
  return 3
}
# ---------------------------------------------------------------- main
if [ "$MODE" = "deploy" ]; then
  export PRE_VKEY PRE_VJOURNAL PRE_VJSON PRE_GENESIS
  # deploy() calls snapshot_voter which sets globals; capture the "before" values by wrapping
  snapshot_voter; PRE_VKEY="$VKEY"; PRE_VJOURNAL="$VJOURNAL"; PRE_VJSON="$VJSON"; PRE_GENESIS="$GENESIS"
  deploy "$APK"; exit $?
fi

if [ "$MODE" = "build" ]; then
  REL="${Z0_RELEASE:-0}"
  # F029/F040 + WP4 review: --build rebuilds and deploys a debuggable test-signed APK only.
  # Z0_RELEASE=1 would produce the non-debuggable release APK, which deploy() always refuses
  # (run-as is unavailable) — refuse up front instead of building for nothing.
  if [ "$REL" = "1" ]; then
    echo "REFUSED: --build with Z0_RELEASE=1 builds the non-debuggable release APK (dist/apk/z0node-release.apk), which the verified deploy flow cannot install: it needs a debuggable test-signed build (Z0_RELEASE=0) for 'adb shell run-as $PKG'. Nothing was built or installed."
    echo "         Build only the release APK with: bash scripts/build_android.sh && Z0_RELEASE=1 bash scripts/build_apk.sh"
    echo "         Official release APKs are installed in-app (Updates card) or with 'adb install -r'; they never go through this script."
    exit 1
  fi
  BUILT="$(build_apk_path)"
  if [ -z "$APK" ]; then APK="$BUILT"; fi
  mkdir -p "$ROOT/dist/apk"
  # F040: remove the stale output of this build type first, so a failed build (or a build that
  # produces a different name) can never leave an older APK to deploy.
  rm -f "$BUILT" "$BUILT.sha256" "$BUILT.idsig"
  build_start=$(date +%s)
  echo "== building ARM64 binaries (scripts/build_android.sh) …"
  bash "$ROOT/scripts/build_android.sh" || { echo "BUILD FAILED — tablet untouched"; exit 1; }
  echo "== building APK (scripts/build_apk.sh) … Z0_RELEASE=$REL -> $(basename "$BUILT")"
  Z0_RELEASE="$REL" bash "$ROOT/scripts/build_apk.sh" || { echo "APK BUILD FAILED — tablet untouched"; exit 1; }
  if [ ! -f "$APK" ]; then
    echo "BUILD FAILED: candidate APK not found: $APK (this build's output is $BUILT; check Z0_RELEASE / --apk)"
    exit 1
  fi
  apk_mtime=$(stat -c %Y "$APK" 2>/dev/null || echo 0)
  if [ "$apk_mtime" -lt $((build_start - 2)) ]; then
    echo "REFUSED: $APK was not produced by this build (older than the build start); this build wrote $BUILT"
    exit 1
  fi
  echo "== candidate from this build: $APK (Z0_RELEASE=$REL)"
  snapshot_voter; PRE_VKEY="$VKEY"; PRE_VJOURNAL="$VJOURNAL"; PRE_VJSON="$VJSON"; PRE_GENESIS="$GENESIS"
  deploy "$APK"; exit $?
fi

FEED_FAILED=""
Z0_LATEST=$(latest_tag z0-Network/z0) || { Z0_LATEST=""; FEED_FAILED="$FEED_FAILED z0-Network/z0"; }
MINER_LATEST=$(latest_tag z0-Network/z0-Miner) || { MINER_LATEST=""; FEED_FAILED="$FEED_FAILED z0-Network/z0-Miner"; }
WALLET_LATEST=$(latest_tag z0-Network/z0-Wallet) || { WALLET_LATEST=""; FEED_FAILED="$FEED_FAILED z0-Network/z0-Wallet"; }
if [ -n "$FEED_FAILED" ]; then
  for r in $FEED_FAILED; do echo "check failed for $r"; done
  echo "Update check failed: the GitHub release feed could not be fetched or parsed for:$FEED_FAILED (network, DNS or HTTP error) — the upstream status is unknown, NOT 'up to date'."
  exit 2
fi
Z0_HAVE=$(get_installed "z0-Network/z0")
MINER_HAVE=$(get_installed "z0-Network/z0-Miner")
WALLET_HAVE=$(get_installed "z0-Network/z0-Wallet")

NEED_Z0=0; NEED_MINER=0; NEED_WALLET=0
ver_gt "$Z0_LATEST" "$Z0_HAVE" && NEED_Z0=1
ver_gt "$MINER_LATEST" "$MINER_HAVE" && NEED_MINER=1
ver_gt "$WALLET_LATEST" "$WALLET_HAVE" && NEED_WALLET=1

echo "repo                  installed   latest"
printf "%-22s %-11s %s\n" "z0-Network/z0"       "$Z0_HAVE"     "$Z0_LATEST"
printf "%-22s %-11s %s\n" "z0-Network/z0-Miner" "$MINER_HAVE"  "$MINER_LATEST"
printf "%-22s %-11s %s\n" "z0-Network/z0-Wallet" "$WALLET_HAVE" "$WALLET_LATEST"
echo
if [ "$NEED_Z0" = 0 ] && [ "$NEED_MINER" = 0 ] && [ "$NEED_WALLET" = 0 ]; then
  echo "Everything up to date — nothing to do."
  exit 0
fi
echo "Update available: z0=$NEED_Z0 miner=$NEED_MINER wallet=$NEED_WALLET"
echo "To integrate a newer upstream release, refresh native/z0 (or native/z0-Miner) from the"
echo "new tag, re-check patches/, then run: bash scripts/update_android.sh --build"
