#!/usr/bin/env bash
# run_acceptance.sh - v3.2.0 release-checks acceptance runner (local, synthetic-only).
#
# Rebuilds the test-only fixture server (tests/ui/fixture_server.rs + tests/acceptance/acc_adapter.rs)
# in ACC_MODE=1, serves the REAL production dashboard in headless Chrome with
# tests/acceptance/acceptance.js driving every scenario from inputs-approval.json, records the
# evidence under the evidence directory, and (when ACC_CHECK_PY is set) runs the owner's offline
# comparator `check.py --mode approval check observations.json <apk> <commit>` inside WSL Ubuntu.
#
# It never touches a live wallet, tablet, ADB, signing key or the network: only loopback ports
# 18140-18149 (fixture) and 9340-9349 (Chrome DevTools), as assigned.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO="$(cd "$SCRIPT_DIR/../.." && pwd)"
cd "$REPO"

PORT="${ACC_PORT:-18146}"
CDP="${ACC_CDP:-9346}"
APK=""
COMMIT=""
INPUTS="${ACC_INPUTS:-}"
EVIDENCE="${ACC_EVIDENCE_DIR:-tests/acceptance/out}"
RUNDIR="${ACC_RUN_DIR:-tests/acceptance/run}"
TIMEOUT_SEC="${ACC_TIMEOUT_SEC:-900}"
DEFAULT_INPUTS="$(cd "$REPO/.." && pwd)/tofix/Gabara-Z0-v3.2.0-Release-Checks/inputs-approval.json"

usage() {
  cat <<'EOF'
Usage: tests/acceptance/run_acceptance.sh --apk <path> [options]
  --apk <path>        APK file whose SHA-256 is recorded and checked (required)
  --commit <40hex>    full lowercase Git commit (default: git rev-parse HEAD)
  --port <n>          fixture server port, 18140-18149 (default 18146)
  --cdp <n>           Chrome DevTools port, 9340-9349 (default 9346)
  --inputs <path>     inputs JSON (default: ../tofix/Gabara-Z0-v3.2.0-Release-Checks/inputs-approval.json)
  --evidence <dir>    evidence output dir, cleaned first (default tests/acceptance/out)
  --run-dir <dir>     adapter synthetic state dir (default tests/acceptance/run)
  --timeout <secs>    overall driver timeout (default 900)
Environment:
  ACC_CHECK_PY        WSL path to check.py (e.g. /mnt/c/.../check.py); when set the comparator runs
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --port) PORT="$2"; shift 2 ;;
    --cdp) CDP="$2"; shift 2 ;;
    --apk) APK="$2"; shift 2 ;;
    --commit) COMMIT="$2"; shift 2 ;;
    --inputs) INPUTS="$2"; shift 2 ;;
    --evidence) EVIDENCE="$2"; shift 2 ;;
    --run-dir) RUNDIR="$2"; shift 2 ;;
    --timeout) TIMEOUT_SEC="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
done

win_path() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else printf '%s' "$1"; fi
}
abs_dir() {
  mkdir -p "$1"
  (cd "$1" && pwd)
}
abs_file() {
  local d b
  d="$(cd "$(dirname "$1")" && pwd)"
  b="$(basename "$1")"
  printf '%s/%s\n' "$d" "$b"
}
to_wsl_path() {
  local p d b
  d="$(cd "$(dirname "$1")" && pwd)"
  b="$(basename "$1")"
  p="$d/$b"
  case "$p" in
    /mnt/*) printf '%s\n' "$p" ;;
    /[a-zA-Z]/*)
      local drive rest
      drive="$(printf '%s' "${p:1:1}" | tr 'A-Z' 'a-z')"
      rest="${p:3}"
      printf '/mnt/%s/%s\n' "$drive" "$rest"
      ;;
    *) printf '%s\n' "$p" ;;
  esac
}

# ---- argument validation --------------------------------------------------------------------
case "$PORT" in ''|*[!0-9]*) echo "REFUSE: --port must be a number in 18140-18149" >&2; exit 2 ;; esac
case "$CDP" in ''|*[!0-9]*) echo "REFUSE: --cdp must be a number in 9340-9349" >&2; exit 2 ;; esac
if [ "$PORT" -lt 18140 ] || [ "$PORT" -gt 18149 ]; then echo "REFUSE: --port $PORT is outside the assigned range 18140-18149" >&2; exit 2; fi
if [ "$CDP" -lt 9340 ] || [ "$CDP" -gt 9349 ]; then echo "REFUSE: --cdp $CDP is outside the assigned range 9340-9349" >&2; exit 2; fi

if [ -z "$APK" ]; then echo "REFUSE: --apk <path> is required" >&2; usage >&2; exit 2; fi
if [ ! -f "$APK" ]; then echo "REFUSE: APK not found: $APK" >&2; exit 2; fi
APK_ABS="$(abs_file "$APK")"
APK_SHA="$(sha256sum "$APK_ABS" | awk '{print $1}' | tr 'A-F' 'a-f')"
if ! printf '%s' "$APK_SHA" | grep -Eq '^[0-9a-f]{64}$'; then echo "REFUSE: could not compute a valid SHA-256 for $APK_ABS" >&2; exit 2; fi

if [ -z "$COMMIT" ]; then
  COMMIT="$(git -C "$REPO" rev-parse HEAD 2>/dev/null || true)"
fi
COMMIT="$(printf '%s' "$COMMIT" | tr 'A-F' 'a-f')"
if ! printf '%s' "$COMMIT" | grep -Eq '^[0-9a-f]{40}$'; then echo "REFUSE: --commit must be a full 40-hex Git commit (got '$COMMIT')" >&2; exit 2; fi

if [ -z "$INPUTS" ]; then INPUTS="$DEFAULT_INPUTS"; fi
if [ ! -f "$INPUTS" ]; then echo "REFUSE: inputs file not found: $INPUTS" >&2; exit 2; fi
INPUTS_ABS="$(abs_file "$INPUTS")"
if ! grep -q '"storage-fill"' "$INPUTS_ABS"; then echo "REFUSE: inputs file does not look like inputs-approval.json: $INPUTS_ABS" >&2; exit 2; fi
if ! grep -q '"combined-locked-maturity"' "$INPUTS_ABS"; then echo "REFUSE: inputs file does not look like inputs-approval.json: $INPUTS_ABS" >&2; exit 2; fi

if [ -z "$EVIDENCE" ] || [ "$EVIDENCE" = "/" ]; then echo "REFUSE: invalid evidence directory" >&2; exit 2; fi
if [ -z "$RUNDIR" ] || [ "$RUNDIR" = "/" ]; then echo "REFUSE: invalid run directory" >&2; exit 2; fi

# ---- ports must be free ---------------------------------------------------------------------
if curl -s -m 2 -o /dev/null "http://127.0.0.1:$PORT/" 2>/dev/null; then
  echo "REFUSE: fixture port $PORT is already in use" >&2
  exit 3
fi
if curl -s -m 2 -o /dev/null "http://127.0.0.1:$CDP/json/version" 2>/dev/null; then
  echo "REFUSE: Chrome DevTools port $CDP is already in use" >&2
  exit 3
fi

# ---- prepare clean output directories -------------------------------------------------------
rm -rf "$EVIDENCE"
rm -rf "$RUNDIR"
EVIDENCE_ABS="$(abs_dir "$EVIDENCE")"
RUNDIR_ABS="$(abs_dir "$RUNDIR")"
REPORT="$EVIDENCE_ABS/report.json"

# ---- environment for the fixture server (Windows-style paths for the native exe) -----------
export ACC_MODE=1
export ACC_EVIDENCE_DIR="$(win_path "$EVIDENCE_ABS")"
export ACC_RUN_DIR="$(win_path "$RUNDIR_ABS")"
export ACC_INPUTS="$(win_path "$INPUTS_ABS")"
export ACC_APK_SHA256="$APK_SHA"
export ACC_COMMIT="$COMMIT"

echo "== acceptance run =="
echo "repo:       $REPO"
echo "apk:        $APK_ABS"
echo "apk sha256: $APK_SHA"
echo "commit:     $COMMIT"
echo "inputs:     $INPUTS_ABS"
echo "evidence:   $EVIDENCE_ABS"
echo "run dir:    $RUNDIR_ABS"
echo "ports:      fixture=$PORT cdp=$CDP"

# ---- rebuild the fixture server (test-only) -------------------------------------------------
echo "== building tests/ui/fixture_server.exe (rustc --edition 2021 -O) =="
rustc --edition 2021 -O tests/ui/fixture_server.rs -o tests/ui/fixture_server.exe

# ---- start the fixture server from the repo root --------------------------------------------
FIX_PID=""
FIXLOG="$(mktemp 2>/dev/null || echo "$EVIDENCE_ABS/fixture.log")"
cleanup() {
  if [ -n "$FIX_PID" ]; then
    kill "$FIX_PID" 2>/dev/null || true
    sleep 0.3
    kill -9 "$FIX_PID" 2>/dev/null || true
    wait "$FIX_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

./tests/ui/fixture_server.exe "$PORT" >"$FIXLOG" 2>&1 &
FIX_PID=$!

BOUND=0
for _ in $(seq 1 60); do
  if grep -q "fixture server:" "$FIXLOG" 2>/dev/null; then BOUND=1; break; fi
  if curl -s -m 1 -o /dev/null "http://127.0.0.1:$PORT/api/status" 2>/dev/null; then BOUND=1; break; fi
  if ! kill -0 "$FIX_PID" 2>/dev/null; then break; fi
  sleep 0.2
done
if [ "$BOUND" != "1" ]; then
  echo "FAIL: fixture server did not start on port $PORT" >&2
  cat "$FIXLOG" >&2 || true
  exit 4
fi
cat "$FIXLOG"

# ---- verify fixture identity ----------------------------------------------------------------
IDENT="$(curl -s -m 5 "http://127.0.0.1:$PORT/api/status" || true)"
if ! printf '%s' "$IDENT" | grep -q '"app_version":"3.2.0 (36)"'; then
  echo "REFUSE: fixture identity mismatch: app_version is not 3.2.0 (36)" >&2
  exit 4
fi
if ! printf '%s' "$IDENT" | grep -q '"core_version":"3.0.2 (g634501b)"'; then
  echo "REFUSE: fixture identity mismatch: core_version is not 3.0.2 (g634501b)" >&2
  exit 4
fi
echo "fixture identity ok: app 3.2.0 (36), core 3.0.2 (g634501b)"

# ---- drive the real UI in headless Chrome ---------------------------------------------------
echo "== driving the production UI through tests/acceptance/acceptance.js =="
set +e
PS_OUT="$(powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$(win_path "$SCRIPT_DIR/run_acceptance.ps1")" \
  -Url "http://127.0.0.1:$PORT/?acceptance=1" -Port "$CDP" -TimeoutSec "$TIMEOUT_SEC" -OutFile "$(win_path "$REPORT")" 2>&1)"
PS_RC=$?
set -e
printf '%s\n' "$PS_OUT"

cleanup
FIX_PID=""
trap - EXIT

if [ "$PS_RC" != "0" ]; then
  echo "FAIL: the headless UI driver exited with code $PS_RC" >&2
  exit "$PS_RC"
fi

# ---- verify observations --------------------------------------------------------------------
OBS="$EVIDENCE_ABS/observations.json"
if [ ! -s "$OBS" ]; then
  echo "FAIL: observations.json missing or empty at $OBS" >&2
  exit 5
fi
NCASES="$(grep -o '"api_evidence"' "$OBS" | wc -l | tr -d ' ')"
echo "observations: $OBS ($NCASES cases)"
if [ "$NCASES" -ne 62 ]; then
  echo "FAIL: expected 62 cases in observations.json, found $NCASES" >&2
  exit 6
fi
if [ ! -s "$REPORT" ]; then
  echo "FAIL: report.json missing or empty at $REPORT" >&2
  exit 5
fi

# ---- comparator (check.py --mode approval) --------------------------------------------------
OBS_WSL="$(to_wsl_path "$OBS")"
APK_WSL="$(to_wsl_path "$APK_ABS")"
CHECK_DISPLAY="python3 ${ACC_CHECK_PY:-/path/in/wsl/to/check.py} --mode approval check $OBS_WSL $APK_WSL $COMMIT"
if [ -n "${ACC_CHECK_PY:-}" ]; then
  echo "== running the owner's comparator in WSL: $CHECK_DISPLAY =="
  set +e
  MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' wsl -d Ubuntu -- python3 "$ACC_CHECK_PY" --mode approval check "$OBS_WSL" "$APK_WSL" "$COMMIT"
  CHECK_RC=$?
  set -e
  echo "check.py exit code: $CHECK_RC"
  exit "$CHECK_RC"
else
  echo "check.py not run (ACC_CHECK_PY is not set). Run it with:"
  echo "  wsl -d Ubuntu -- $CHECK_DISPLAY"
  exit 0
fi
