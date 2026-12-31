#!/usr/bin/env bash
# Regression test for scripts/update_android.sh health_cmp(): a node that was stopped before
# an in-place update gives no pre-install getinfo, and the healthy candidate must not be rolled
# back for "protocol_version changed (1)" (or chain_id changed) against an empty baseline.
# Runs on the host only; no adb, tablet or network is touched.
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SCRIPT="$ROOT/scripts/update_android.sh"
TMP="$(mktemp -d 2>/dev/null || { mkdir -p "$ROOT/logs/update-health-test"; echo "$ROOT/logs/update-health-test"; })"
pass=0; fail=0
ok() { pass=$((pass + 1)); echo "ok   - $1"; }
bad() { fail=$((fail + 1)); echo "FAIL - $1"; }

if bash -n "$SCRIPT"; then ok "update_android.sh parses (bash -n)"; else bad "update_android.sh has a syntax error"; fi
awk '/^health_cmp\(\) \{/{f=1} f{print} f&&/^\}/{exit}' "$SCRIPT" > "$TMP/health_cmp.sh"
if [ -s "$TMP/health_cmp.sh" ]; then ok "health_cmp() extracted"; else bad "health_cmp() missing from update_android.sh"; fi
# shellcheck disable=SC1091
. "$TMP/health_cmp.sh"
CHAIN="7a302d6d61696e00000000000000000000000000000000000000000000000000"
expect_empty() { # <desc> <args...>
  local d="$1"; shift
  local r; r="$(health_cmp "$@")"
  if [ -z "$r" ]; then ok "$d"; else bad "$d (got: $r)"; fi
}
expect_reason() { # <desc> <substr> <args...>
  local d="$1" want="$2"; shift 2
  local r; r="$(health_cmp "$@")"
  case "$r" in *"$want"*) ok "$d";; *) bad "$d (wanted '$want', got '$r')";; esac
}

# The reported failure: node stopped before deploy (empty baseline), candidate healthy.
expect_empty "stopped node: empty pre-install baseline accepts healthy getinfo (protocol 1)" 0 "" "" 49878 "$CHAIN" 1
expect_empty "stopped node: candidate at height 0 with valid fields accepted" 0 "" "" 0 "$CHAIN" 1
# Normal healthy baseline still enforces every comparison.
expect_empty "healthy baseline: same height/chain/protocol accepted" 49877 "$CHAIN" 1 49878 "$CHAIN" 1
expect_empty "healthy baseline: height up to 30 blocks behind accepted" 50000 "$CHAIN" 1 49970 "$CHAIN" 1
expect_reason "healthy baseline: height regression rejected" "height 49969 < pre-install 50000 - 30" 50000 "$CHAIN" 1 49969 "$CHAIN" 1
expect_reason "healthy baseline: protocol change rejected" "protocol_version changed (2)" 49877 "$CHAIN" 1 49878 "$CHAIN" 2
expect_reason "healthy baseline: chain change rejected" "chain_id changed (other)" 49877 "$CHAIN" 1 49878 "other" 1
# A getinfo missing fields is never treated as healthy.
expect_reason "empty protocol is incomplete" "rpc getinfo incomplete" 0 "" "" 49878 "$CHAIN" ""
expect_reason "empty height is incomplete" "rpc getinfo incomplete" 0 "" "" "" "$CHAIN" 1
expect_reason "empty chain is incomplete" "rpc getinfo incomplete" 0 "" "" 49878 "" 1
expect_reason "non-numeric height rejected" "non-numeric height" 0 "" "" "abc" "$CHAIN" 1
# A malformed baseline height is treated as no baseline (0), never as a shell error.
expect_empty "malformed baseline height treated as stopped/unknown" "oops" "$CHAIN" 1 49878 "$CHAIN" 1
# Baseline present but no protocol recorded: chain/height still compared, protocol not.
expect_empty "partial baseline (no protocol) accepts any protocol" 50000 "$CHAIN" "" 50010 "$CHAIN" 1
expect_reason "partial baseline (no protocol) still rejects height regression" "height 49969 < pre-install 50000 - 30" 50000 "$CHAIN" "" 49969 "$CHAIN" 1

# The deployed script must call health_cmp() from wait_healthy(), not compare against empty
# baseline values inline.
if grep -q 'reason=$(health_cmp "$pre_h" "$pre_chain" "$pre_proto"' "$SCRIPT"; then ok "wait_healthy uses health_cmp()"; else bad "wait_healthy does not call health_cmp()"; fi
if grep -q 'installing without a pre-install baseline' "$SCRIPT"; then ok "deploy records an unknown pre-install baseline"; else bad "deploy unknown-baseline path missing"; fi

# The voter's journal lock is a kernel flock(2) on votes.lock (no votes.lock.owner sidecar any
# more): the health check must not depend on the removed owner file, and must require exactly
# one z0-voter process plus the votes.lock file instead.
if grep -q 'votes.lock.owner' "$SCRIPT"; then bad "update_android.sh still depends on the removed votes.lock.owner file"; else ok "update_android.sh does not read votes.lock.owner"; fi
if grep -q 'files/z0/data/voter/votes.lock' "$SCRIPT" && grep -q 'more than one z0-voter running' "$SCRIPT"; then ok "update_android.sh checks votes.lock and a single voter pid"; else bad "update_android.sh lacks the kernel-lock health check"; fi

echo "update health test: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
