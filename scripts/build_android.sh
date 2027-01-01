#!/usr/bin/env bash
# Reproducible Android ARM64 build of every native binary the app bundles or ships with:
#   z0d            official z0 node (z0 v3.0.2, commit 634501b) + patches/android-v3-storage.patch
#                  (Android fallocate hole punching on whole file-system blocks, hole-punch
#                  probe gate, actually-released byte counting, legacy z0d.json keys
#                  prune_without_finality / statements_cache_mb and --prune-checkpoint-only)
#                  + patches/android-statements-cache.patch (bounded statements cache,
#                  --statements-cache-mb N; off by default)
#                  + patches/android-v3-storage-tests.patch (punching-gate regression test)
#                  + patches/android-log-privacy.patch (the --voter start line keeps the pairing
#                  code out of z0d's stderr / logs/z0d.log when NodeService sets
#                  Z0_NO_PAIRING_CODE_LOG=1; only the voter fingerprint is printed)
#   z0-voter       finality voter (from the z0 repo, with patches/android-lock-fallbacks.patch
#                  + patches/android-journal-safety.patch: Z0_MACHINE_ID host binding for the vote
#                  journal, never-aged ever_issued marker in voter.json)
#   z0-wallet, z0-wallet-rpc   official wallet CLI + hot-wallet JSON-RPC (bundled, app v2.1+;
#                  same z0-wallet crate with patches/android-lock-fallbacks.patch
#                  + patches/android-journal-safety.patch: atomic create_new_with_barrier staking
#                  journal, barrier added on reopening a barrier-less journal)
#                  + patches/upstream-wallet-rpc-owner-binder.patch (RC10: attach the d2 owner
#                  binder when the RPC opens a hot wallet, so incoming payments alongside
#                  staking claim notes are received; upstream-compatible, separate patch)
#                  + patches/upstream-wallet-dry-run-safety.patch (stake --denomination
#                  --dry-run is a true preview and never creates/submits a bond; send dry runs do
#                  not wait on the prover slot; fixed-term unstake dry run is a true preview;
#                  every --dry-run preview is read-only on disk (no wallet/keystore/address-book
#                  save, no submit; a pre-v3 wallet file is upgraded once on first open as by
#                  any command); stake --resume, a new --amount or single --denomination over a
#                  non-empty stake queue is refused unless --resume, `bonds` prints the pending
#                  queue, recovered registry bonds drop matching queued entries, and a queued
#                  entry matching a live bond already in the wallet is refused unless
#                  --reconcile-existing / --resume-existing (recover-bonds: --reconcile-existing))
#                  + patches/upstream-wallet-rpc-flush-save.patch (an explicit `refresh` RPC
#                  saves the wallet file unconditionally; background sync keeps the 300 s save
#                  throttle; + tests/rpc_refresh_save.rs)
#                  + patches/upstream-wallet-claim-binding-pairing.patch (WP3 F022: the
#                  staking daemon loads the paired voter's keys at start, refreshes them at the
#                  top of step_until and lazily in claim_binding, so the first attestation
#                  already binds the claim to the paired voter's weekly key; no consensus
#                  change)
#                  + patches/upstream-wallet-stake-json.patch (v3.2.0 Phase 3: `stake
#                  --plan-json`, `--result-json`, `--max-fee-atoms`; shared planner/executor,
#                  exact-note/prep/merge fee preview, runtime fee cap before every proof,
#                  lost-submitbond expected stake id; wallet-only; applied 11th/last)
#   z0-miner       CPU miner (bundled as an optional binary, off by default; pool mode only;
#                  upstream z0-Miner v1.0.0 + patches/miner-parent-watch.patch: with
#                  Z0_MINER_PARENT_WATCH=1 (set by NodeService only for z0-miner) the miner
#                  records its parent pid at startup and stops itself (exit code 0,
#                  logs/miner.log "parent process exited; miner stopping") within ~1-2 s after
#                  the app process that started it dies (crash / OOM), so a crashed service
#                  cannot leave the miner hashing unsupervised; without the variable (manual /
#                  host runs) the miner behaves as before; it is a pool client, the pool sets
#                  the parent reward split)
#   z0-dashboard   this project's dashboard + stability-test logger
#   z0-updater     this project's release checker (dashboard Updates card)
#   sa2-prover, pa2-prover     proving backends from the z0 repo
#
# Inputs:  native/z0, native/z0-Miner (pristine upstream sources), dashboard/, patches/
# Output:  dist/android-arm64/<binary> + SHA256SUMS
# Env:     Z0_BUILD_VERSION (embedded in the dashboard, default 3.2.0), ANDROID_NDK_HOME, RUSTUP_TOOLCHAIN
# Privacy: scripts/android_env.sh remaps the builder's home/profile paths out of every binary
#          (--remap-path-prefix + clang -ffile-prefix-map); this script also strips symbols,
#          debug sections and .comment, then refuses to finish if any personal path string
#          remains in a built binary.
# Needs:   bash, tar, Rust toolchain with target aarch64-linux-android (rustup target add), Android NDK r28c
#
# Patch-stack note (WP1 follow-up): patches/android-journal-safety.patch was regenerated (520 ->
# 1049 lines: moved-aside vote-journal carry-over), and again for v3.2.0 (1049 -> 3723 lines:
# the vote-journal-status probe and the guided vote-journal-migrate helper). A native/z0 tree
# that was already patched by an earlier build still carries the old journal-safety hunks, which
# the regenerated patch cannot reverse; restore native/z0 once (`git checkout -- native/z0`)
# before running this script on such a tree. Fresh checkouts are unaffected.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=android_env.sh
. "$ROOT/scripts/android_env.sh"
export CARGO_NET_GIT_FETCH_WITH_CLI=true CARGO_NET_RETRY=10 CARGO_HTTP_MULTIPLEXING=false
Z0_BUILD_VERSION="${Z0_BUILD_VERSION:-3.2.0}"
# Embedded core version: the upstream commit this snapshot came from (z0 v3.0.2, commit
# 634501b). Without this, z0-node/build.rs would run `git describe` in this checkout and print
# an unrelated tag of this repository in `z0d version` / getinfo.
export Z0D_GIT_DESCRIBE="${Z0D_GIT_DESCRIBE:-g634501b}"
export Z0_BUILD_VERSION
# Privacy hardening: no personal build paths in binaries; strip symbols, debug info and compiler
# comments from every output binary. CARGO_PROFILE_RELEASE_DEBUG=0 also overrides the upstream
# circuits' [profile.release] debug = 1 so no DWARF is generated for the provers.
echo "== privacy: ${Z0_PRIVACY_REMAP_COUNT:-0} path remaps active; stripping symbols, debug info and .comment"
export CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_STRIP=symbols
T=aarch64-linux-android
OUT="$ROOT/dist/android-arm64"
mkdir -p "$ROOT/logs" "$OUT"

# Apply our patches to the pristine upstream tree if they are not already in (idempotent).
apply_patch() { # apply_patch <dir> <patch-file>
  local d="$1" p="$2"
  local top rel
  top="$(git -C "$d" rev-parse --show-toplevel 2>/dev/null || true)"
  rel=""
  if [ -n "$top" ]; then rel="$(git -C "$d" rev-parse --show-prefix 2>/dev/null || true)"; fi
  # Inside a larger git repository `git apply` run from a subdirectory silently skips every
  # path in the patch (prints "Skipped patch") and still exits 0. In that case apply from the
  # repository root with --directory so the patch really reaches <dir>.
  if [ -n "$rel" ]; then
    local gr=(git -C "$top" apply --directory="${rel%/}")
    if "${gr[@]}" --check --reverse "$p" >/dev/null 2>&1; then
      echo "   already applied: $(basename "$p")"
    elif "${gr[@]}" --check "$p" >/dev/null 2>&1; then
      "${gr[@]}" "$p"
      echo "   applied: $(basename "$p")"
    elif command -v patch >/dev/null 2>&1 && (cd "$d" && patch -p1 -N --dry-run -s < "$p" >/dev/null 2>&1); then
      (cd "$d" && patch -p1 -N -s < "$p")
      echo "   applied (patch): $(basename "$p")"
    else
      echo "ERROR: $(basename "$p") does not apply to $d (different upstream version?)" >&2
      return 1
    fi
  elif (cd "$d" && git apply --check --reverse "$p" >/dev/null 2>&1); then
    echo "   already applied: $(basename "$p")"
  elif (cd "$d" && git apply --check "$p" >/dev/null 2>&1); then
    (cd "$d" && git apply "$p")
    echo "   applied: $(basename "$p")"
  elif command -v patch >/dev/null 2>&1 && (cd "$d" && patch -p1 -N --dry-run -s < "$p" >/dev/null 2>&1); then
    (cd "$d" && patch -p1 -N -s < "$p")
    echo "   applied (patch): $(basename "$p")"
  else
    echo "ERROR: $(basename "$p") does not apply to $d (different upstream version?)" >&2
    return 1
  fi
}
echo "== patches"
# Wallet fixes (upstream-compatible, independent of the storage stack below): make
# z0-wallet-rpc attach the payment suite's d2 owner binder after opening a hot wallet, make
# every wallet dry-run preview a true read-only no-submit path (stake --denomination/--amount/
# --resume, send/send_many, consolidate, unstake: no wallet file, staking keystore, address
# book or stake queue write; no prover slot wait for sends), add `stake --resume` with a
# refusal of a new --amount or single --denomination over an unfinished stake queue (the queue
# is listed by `bonds` and reconciled with bonds recovered from the registry; a queued entry
# matching a live bond already in the wallet is refused unless --reconcile-existing or
# --resume-existing), and make the explicit `refresh` RPC save
# the wallet file unconditionally (the background sync keeps its 300 s save throttle; the
# dashboard's stop_rpc waits for that answer before stopping the server).
apply_patch "$ROOT/native/z0" "$ROOT/patches/upstream-wallet-rpc-owner-binder.patch"
apply_patch "$ROOT/native/z0" "$ROOT/patches/upstream-wallet-dry-run-safety.patch"
apply_patch "$ROOT/native/z0" "$ROOT/patches/upstream-wallet-rpc-flush-save.patch"
# Android storage stack, rebased on z0 v3.0.0 (commit 0647314), re-checked on z0 v3.0.1
# (commit db20455) and on z0 v3.0.2 (commit 634501b), applied unchanged: the v2.0.0 prune-punch and
# prune-hardening patches are superseded by upstream's v3 proof pruning plus
# android-v3-storage.patch (Android hole punching, probe gate, released-byte counting, legacy
# z0d.json keys), android-statements-cache.patch and the punching-gate regression test.
# After the full stack is applied an earlier patch may no longer reverse-apply on its own: the
# stack is recognised by the reverse of the last patch, and only a tree without it goes through
# the per-patch path.
LAST_PATCH="$ROOT/patches/android-v3-storage-tests.patch"
STACK_PATCHES=(android-lock-fallbacks.patch android-v3-storage.patch android-statements-cache.patch android-v3-storage-tests.patch)
STACK_APPLIED=0
PTOP="$(git -C "$ROOT/native/z0" rev-parse --show-toplevel 2>/dev/null || true)"
PREL=""
[ -n "$PTOP" ] && PREL="$(git -C "$ROOT/native/z0" rev-parse --show-prefix 2>/dev/null || true)"
if [ -n "$PREL" ]; then
  git -C "$PTOP" apply --directory="${PREL%/}" --check --reverse "$LAST_PATCH" >/dev/null 2>&1 && STACK_APPLIED=1
elif (cd "$ROOT/native/z0" && git apply --check --reverse "$LAST_PATCH" >/dev/null 2>&1); then
  STACK_APPLIED=1
fi
if [ "$STACK_APPLIED" = "1" ]; then
  for p in "${STACK_PATCHES[@]}"; do echo "   already applied: $p"; done
else
  for p in "${STACK_PATCHES[@]}"; do apply_patch "$ROOT/native/z0" "$ROOT/patches/$p"; done
fi
# Journal safety (Android host id for the vote journal, never-aged voter ever_issued marker,
# staking journal created with its restore barrier in one fsynced write, barrier on reopen).
# Applied AFTER the stack and OUTSIDE the STACK_PATCHES/STACK_APPLIED shortcut (which is keyed
# on the last stack patch) so it also reaches trees that already carry the old stack;
# apply_patch is idempotent (reverse-check).
apply_patch "$ROOT/native/z0" "$ROOT/patches/android-journal-safety.patch"
# Log privacy (R4): z0d's --voter start line keeps the pairing code (its 80-hex pairing secret)
# out of its stderr, which the app appends to logs/z0d.log, when NodeService sets
# Z0_NO_PAIRING_CODE_LOG=1; only the voter fingerprint is printed. Applied after
# journal-safety (ninth of ten; the claim-binding pairing patch follows); apply_patch is
# idempotent (reverse-check).
apply_patch "$ROOT/native/z0" "$ROOT/patches/android-log-privacy.patch"
# WP3 F022 (claim binding): the staking daemon loads the paired voter's keys at start and
# refreshes them at the top of every step (and inside claim_binding when none is loaded yet), so
# the first step after a (re)start already chooses the claim-binding key with the paired voter's
# weekly key instead of treating "not loaded yet" as "no voter key". Applied last, after
# android-log-privacy; apply_patch is idempotent (reverse-check). No consensus change.
apply_patch "$ROOT/native/z0" "$ROOT/patches/upstream-wallet-claim-binding-pairing.patch"
# Phase 3 (v3.2.0): machine-readable stake plan/result JSON and the enforced fee cap for the
# automatic-staking approval flow (`stake --plan-json --result-json --max-fee-atoms`). Applied
# 11th/last, after upstream-wallet-claim-binding-pairing; apply_patch is idempotent
# (reverse-check). Wallet-only; no consensus change. Companion:
# patches/upstream-wallet-stake-json.md.
apply_patch "$ROOT/native/z0" "$ROOT/patches/upstream-wallet-stake-json.patch"
# WP2 F090 follow-up (Phase 1): parent-process watch for the bundled z0-miner. Applied to
# native/z0-Miner (upstream z0-Miner v1.0.0) in the same idempotent style (reverse-check then
# apply): with Z0_MINER_PARENT_WATCH=1 (NodeService sets it for z0-miner only; the argv is
# unchanged) the miner records its parent pid at startup and exits with code 0, logging
# "parent process exited; miner stopping" to logs/miner.log, within ~1-2 s of the app process
# dying (crash / OOM). Client-side only; no consensus change; without the variable the miner
# is unchanged. Companion: patches/miner-parent-watch.md.
apply_patch "$ROOT/native/z0-Miner" "$ROOT/patches/miner-parent-watch.patch"

echo "== z0d (z0 node v3.0.2, with the Android storage patch)"
(cd "$ROOT/native/z0" && cargo build --release --locked -p z0-node --features pqzk --bin z0d --target $T) 2>&1 | tee "$ROOT/logs/build-z0d-android.log" | tail -2

echo "== z0-voter, z0-wallet, z0-wallet-rpc"
(cd "$ROOT/native/z0" && cargo build --release --locked -p z0-wallet --bin z0-voter --bin z0-wallet --bin z0-wallet-rpc --target $T) 2>&1 | tee "$ROOT/logs/build-wallet-android.log" | tail -2

echo "== z0-miner (CPU only)"
(cd "$ROOT/native/z0-Miner" && cargo build --release --locked --no-default-features --target $T) 2>&1 | tee "$ROOT/logs/build-miner-android.log" | tail -2

echo "== z0-dashboard (Z0_BUILD_VERSION=$Z0_BUILD_VERSION)"
(cd "$ROOT/dashboard" && Z0_BUILD_VERSION="$Z0_BUILD_VERSION" cargo build --release --locked --target $T) 2>&1 | tee "$ROOT/logs/build-dashboard-android.log" | tail -2

echo "== z0-updater"
(cd "$ROOT/dashboard/updater" && cargo build --release --locked --target $T) 2>&1 | tee "$ROOT/logs/build-updater-android.log" | tail -2

echo "== sa2-prover"
(cd "$ROOT/native/z0/circuits/stake-air/pqzk" && cargo build --release --locked -p stake-air-pqzk --bin sa2-prover --target $T) 2>&1 | tee "$ROOT/logs/build-sa2-prover-android.log" | tail -2

echo "== pa2-prover"
(cd "$ROOT/native/z0/circuits/payment-air/pqzk" && cargo build --release --locked --manifest-path Cargo.toml -p payment-air --bin pa2-prover --target $T) 2>&1 | tee "$ROOT/logs/build-pa2-prover-android.log" | tail -2

cp "$ROOT/native/z0/target/$T/release/z0d" \
   "$ROOT/native/z0/target/$T/release/z0-voter" \
   "$ROOT/native/z0/target/$T/release/z0-wallet" \
   "$ROOT/native/z0/target/$T/release/z0-wallet-rpc" \
   "$ROOT/native/z0-Miner/target/$T/release/z0-miner" \
   "$ROOT/dashboard/target/$T/release/z0-dashboard" \
   "$ROOT/dashboard/updater/target/$T/release/z0-updater" \
   "$ROOT/native/z0/circuits/stake-air/pqzk/target/$T/release/sa2-prover" \
   "$ROOT/native/z0/circuits/payment-air/pqzk/target/$T/release/pa2-prover" \
   "$OUT/"
# Remove symbol tables, debug sections and compiler build metadata (.comment) from every output
# binary. (The upstream provers are built with [profile.release] debug = 1; CARGO_PROFILE_RELEASE_DEBUG=0
# above stops DWARF generation, and this strip removes any remaining symbols/debug data.)
STRIP="$NDK_BIN/llvm-strip"
[ -f "$STRIP.exe" ] && STRIP="$STRIP.exe"
for b in z0d z0-voter z0-wallet z0-wallet-rpc z0-miner z0-dashboard z0-updater sa2-prover pa2-prover; do
  "$STRIP" --strip-all --remove-section=.comment "$OUT/$b" || { echo "ERROR: llvm-strip failed for $b" >&2; exit 1; }
done
# Privacy guard: refuse to finish if a built binary still carries a personal profile/home path.
echo "== privacy guard: scanning built binaries for personal user-profile / home paths"
_pat='[A-Za-z]:[\\/]+[Uu]sers[\\/]|/(home|Users)/[A-Za-z0-9._-]+/|%USERPROFILE%'
_pbad=""
for b in z0d z0-voter z0-wallet z0-wallet-rpc z0-miner z0-dashboard z0-updater sa2-prover pa2-prover; do
  if LC_ALL=C grep -a -q -E "$_pat" "$OUT/$b"; then _pbad="$_pbad $b"; fi
done
if [ -n "$_pbad" ]; then
  echo "ERROR: personal path strings remain in:$_pbad — refusing to finish (see scripts/secret_scan.sh)" >&2
  exit 1
fi
echo "   clean: no Windows user-profile or home-directory path in any built binary"
(cd "$OUT" && sha256sum z0d z0-voter z0-wallet z0-wallet-rpc z0-miner z0-dashboard sa2-prover pa2-prover z0-updater > SHA256SUMS && cat SHA256SUMS)
echo "done"
