#!/usr/bin/env bash
# update_android.sh — release check, ARM64 rebuild and safe APK deployment for Gabara Z0 Node.
#
#   bash scripts/update_android.sh                        # check only: installed vs latest GitHub releases
#   bash scripts/update_android.sh --deploy [apk] [--graceful]
#                                                         # deploy a built APK (default dist/apk/z0node.apk)
#                                                         # through the verified flow:
#                                                         #   checksum + signature -> backup current APK
#                                                         #   -> record voter key/journal hashes + height
#                                                         #   [--graceful: run/ctl stop -> SIGTERM the node
#                                                         #    first and start it again after the install]
#                                                         #   -> pm install -r -> post-install checks
#                                                         #   (service up, RPC getinfo, chain_id/version,
#                                                         #   height not regressed, voter journal/key
#                                                         #   unchanged, no corrupt-store errors)
#                                                         #   -> on failure: automatic rollback to the
#                                                         #   backup APK and re-verification.
#   bash scripts/update_android.sh --build                # rebuild the ARM64 binaries + APK from this
#                                                         # repository's native/ sources, then --deploy.
#
# The tablet's z0-updater checks the official GitHub releases every 6 h and shows the result in
# the dashboard "Updates" card. Official releases ship x86_64 binaries only, so a newer upstream
# tag is integrated here on a PC (refresh native/z0, re-check the patches, run --build).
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

MODE="check"; APK=""; GRACEFUL="${Z0_GRACEFUL:-0}"
case "${1:-}" in
  --deploy)
    MODE="deploy"; shift
    while [ $# -gt 0 ]; do
      case "$1" in
        --graceful) GRACEFUL=1 ;;
        *) APK="$1" ;;
      esac
      shift
    done
    APK="${APK:-$ROOT/dist/apk/z0node.apk}" ;;
  --build)  MODE="build" ;;
  "")       MODE="check" ;;
  *) echo "usage: update_android.sh [--deploy [apk] [--graceful] | --build]"; exit 1 ;;
esac

latest_tag() {
  curl -s --max-time 25 "https://github.com/$1/releases.atom" \
    | grep -o 'releases/tag/[^"]*' | head -1 | sed 's|releases/tag/||'
}
get_installed() {
  grep -o "\"$1\": *\"[^\"]*\"" "$INSTALLED" | head -1 | sed 's/.*: *"\([^"]*\)"/\1/'
}
ver_gt() { # true if $1 > $2 (version sort, leading v ignored)
  local a b
  a=$(echo "$1" | sed 's/^v//'); b=$(echo "${2:-0}" | sed 's/^v//')
  [ -n "$a" ] && [ "$a" != "$b" ] && [ "$(printf '%s\n%s\n' "$b" "$a" | sort -V | tail -1)" = "$a" ]
}
log() { echo "[$(date +%H:%M:%S)] $*"; }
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

# start_if_stopped: if run/stopped is present (a graceful pre-install stop), tell the service
# to start the node again through run/ctl.
start_if_stopped() {
  local st
  st=$(dev "run-as $PKG sh -c 'test -f files/z0/run/stopped && echo yes'")
  if [ "$st" = "yes" ]; then
    dev "run-as $PKG sh -c 'echo start > files/z0/run/ctl'"
    echo "   wrote run/ctl start (node had been stopped before the install)"
  fi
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

# wait_healthy <pre_height> <pre_chain> <pre_proto> <expect_z0d_sha> <expect_versionName> <timeout_s>
# prints the failing reason on stdout and returns non-zero when the node is not healthy.
wait_healthy() {
  local pre_h="$1" pre_chain="$2" pre_proto="$3" exp_z0d_sha="$4" exp_ver="$5" timeout="$6"
  local t0=$SECONDS reason="" ok_streak=0 info height tip version chain proto peers pids z v d bin_sha cur_ver bad svc_tail svc_size since starts ratel
  while [ $((SECONDS - t0)) -lt "$timeout" ]; do
    reason=""
    info=$(rpc getinfo 2>/dev/null)
    if [ -z "$info" ] || ! printf '%s' "$info" | grep -q '"result"'; then
      reason="rpc getinfo not answering"
    else
      height=$(jget "$info" height); tip=$(jget "$info" tip_height)
      version=$(printf '%s' "$info" | grep -o '"version":"[^"]*"' | head -1 | sed 's/.*:"//;s/"$//')
      chain=$(jget "$info" chain_id); proto=$(jget "$info" protocol_version); peers=$(jpeer "$info")
      reason=$(health_cmp "$pre_h" "$pre_chain" "$pre_proto" "$height" "$chain" "$proto")
    fi
    z=$(dev 'pidof z0d'); v=$(dev 'pidof z0-voter'); d=$(dev 'pidof z0-dashboard')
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
      bad=$(dev "run-as $PKG tail -c 3000 files/z0/logs/z0d.log" | grep -aiE "panic|FATAL|corrupt|bad data|database error" | tail -1)
      [ -z "$bad" ] || reason="z0d.log error: $bad"
    fi
    # definitive failure signs (checked regardless of the RPC state): a candidate whose z0d
    # cannot exec, or dies immediately over and over, will never become healthy -> fail fast.
    # Only lines written by the newest service instance (after the last "service created") count,
    # so the previous version's log lines cannot trigger a false alarm during rollback; and only
    # once the log has grown past SVC_MARK (the size right before this install started), so the
    # failed candidate's own lines cannot fail the rollback before the restored service starts.
    svc_tail=$(dev "run-as $PKG tail -c 1600 files/z0/logs/service.log")
    svc_size=$(dev "run-as $PKG stat -c %s files/z0/logs/service.log" | tr -d ' ')
    since=$(printf '%s\n' "$svc_tail" | sed -n '/service created/,$p')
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
    if [ -z "$reason" ]; then
      ok_streak=$((ok_streak + 1))
      if [ "$ok_streak" -ge 2 ]; then
        echo "healthy: z0d=$z voter=$v dashboard=$d height=$height tip=$tip peers=$peers version=$version"
        return 0
      fi
    else
      ok_streak=0
    fi
    sleep 5
  done
  echo "unhealthy after ${timeout}s: $reason"
  return 1
}

# ---------------------------------------------------------------- deploy
deploy() {
  local apk="$1" ts cand_name cand_code cand_ver cur_ver cur_code cur_apk backup app_path pre_info pre_h pre_chain pre_proto
  local cand_asset_z0d rc
  ts=$(date +%Y%m%d-%H%M%S)
  [ -f "$apk" ] || { echo "candidate APK not found: $apk"; return 1; }
  cand_name=$(basename "$apk")
  read -r cand_code cand_ver <<< "$(apk_version "$apk")"
  [ -n "${cand_code:-}" ] || { echo "cannot read version from $apk (aapt2 badging failed)"; return 1; }
  echo "== candidate: $apk  versionCode=$cand_code versionName=$cand_ver"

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

  # 4. pre-install state. A node stopped on purpose (run/stopped) or one that is still
  # starting has no RPC answer: wait briefly unless it was stopped on purpose, and if it is
  # still down install without a baseline (wait_healthy then requires a valid RPC answer but
  # does not compare chain/protocol/height against empty pre-install values).
  pre_info=$(rpc getinfo 2>/dev/null)
  pre_h=$(jget "$pre_info" height); pre_chain=$(jget "$pre_info" chain_id); pre_proto=$(jget "$pre_info" protocol_version)
  local pre_stopped=""
  [ "$(dev "run-as $PKG sh -c 'test -f files/z0/run/stopped && echo yes'")" = "yes" ] && pre_stopped=1
  if [ -z "$pre_stopped" ] && { [ -z "$pre_h" ] || [ "$pre_h" -lt 0 ] || [ -z "$pre_chain" ] || [ -z "$pre_proto" ]; }; then
    for _ in 1 2 3 4 5 6 7 8 9 10 11 12; do
      sleep 5
      pre_info=$(rpc getinfo 2>/dev/null)
      pre_h=$(jget "$pre_info" height); pre_chain=$(jget "$pre_info" chain_id); pre_proto=$(jget "$pre_info" protocol_version)
      if [ -n "$pre_h" ] && [ "$pre_h" -ge 0 ] && [ -n "$pre_chain" ] && [ -n "$pre_proto" ]; then break; fi
    done
  fi
  if [ -z "$pre_h" ] || [ "$pre_h" -lt 0 ] || [ -z "$pre_chain" ] || [ -z "$pre_proto" ]; then
    echo "WARNING: node RPC not healthy before deploy (height='${pre_h:-}', chain='${pre_chain:-}', proto='${pre_proto:-}', stopped=${pre_stopped:-no})"
    echo "         installing without a pre-install baseline; post-install checks still require a healthy RPC, processes, voter journal lock and bundled binaries, but do not compare unknown values"
    pre_h=0; pre_chain=""; pre_proto=""
  fi
  snapshot_voter
  echo "   pre-install: height=$pre_h chain=$pre_chain proto=$pre_proto voter.key=${VKEY:0:12}… journal=${VJOURNAL:0:12}…"
  "$ADB" exec-out run-as "$PKG" cat files/z0/data/installed-releases.json > "$BACKUPS/installed-releases.prev.json" 2>/dev/null || true
  if [ "$GRACEFUL" = "1" ]; then
    echo "== graceful stop of the running node (run/ctl stop -> SIGTERM)"
    if ! graceful_stop; then
      echo "GRACEFUL STOP FAILED — nothing installed; the node is still running"
      return 1
    fi
  fi

  # 5. install candidate
  echo "== installing $cand_name (pm install -r)"
  SVC_MARK=$(dev "run-as $PKG stat -c %s files/z0/logs/service.log" | tr -d ' ')
  "$ADB" push "$(W "$apk")" /data/local/tmp/z0node-update.apk >/dev/null 2>&1
  local out; out=$(dev "pm install -r /data/local/tmp/z0node-update.apk")
  echo "   $out"
  if ! printf '%s' "$out" | grep -q "Success"; then
    echo "INSTALL FAILED — the previous version is still installed"
    if [ "$GRACEFUL" = "1" ]; then start_if_stopped; sleep 3; fi
    hist "DEPLOY FAILED(install) from v$cur_ver to $cand_name v$cand_ver: $out"
    return 2
  fi
  if [ "$GRACEFUL" = "1" ]; then start_if_stopped; fi

  # 6. post-install compatibility + data-integrity checks
  echo "== post-install verification (waiting for service restart, RPC, voter, journal lock)"
  local verdict
  verdict=$(wait_healthy "$pre_h" "$pre_chain" "$pre_proto" "$cand_asset_z0d" "$cand_ver" 240)
  rc=$?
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
      hist "DEPLOY OK v$cur_ver -> v$cand_ver (sha256 $cand_sha) height=$pre_h->$(jget "$(rpc getinfo 2>/dev/null)" height)"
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
  if [ "$GRACEFUL" = "1" ]; then start_if_stopped; fi
  local rb_asset_z0d; rb_asset_z0d=$(apk_asset_sha "$backup" z0d)
  verdict=$(wait_healthy "$pre_h" "$pre_chain" "$pre_proto" "$rb_asset_z0d" "$cur_ver" 240)
  rc=$?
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
  echo "== building ARM64 binaries (scripts/build_android.sh) …"
  bash "$ROOT/scripts/build_android.sh" || { echo "BUILD FAILED — tablet untouched"; exit 1; }
  echo "== building APK (scripts/build_apk.sh) …"
  bash "$ROOT/scripts/build_apk.sh" || { echo "APK BUILD FAILED — tablet untouched"; exit 1; }
  snapshot_voter; PRE_VKEY="$VKEY"; PRE_VJOURNAL="$VJOURNAL"; PRE_VJSON="$VJSON"; PRE_GENESIS="$GENESIS"
  deploy "$ROOT/dist/apk/z0node.apk"; exit $?
fi

Z0_LATEST=$(latest_tag z0-Network/z0)
MINER_LATEST=$(latest_tag z0-Network/z0-Miner)
WALLET_LATEST=$(latest_tag z0-Network/z0-Wallet)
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
