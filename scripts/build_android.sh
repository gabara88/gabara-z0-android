#!/usr/bin/env bash
# Reproducible Android ARM64 build of every native binary the app bundles or ships with:
#   z0d            official z0 node (z0 v2.0.0) + patches/android-prune-punch.patch
#                  + patches/android-prune-hardening.patch (journal recovery, probe retry,
#                  digest-form restore on replay, experimental --prune-without-finality)
#                  + patches/android-statements-cache.patch (bounded statements cache,
#                  --statements-cache-mb N; off by default)
#   z0-voter       finality voter (from the z0 repo, with patches/android-lock-fallbacks.patch)
#   z0-wallet, z0-wallet-rpc   official wallet CLI + hot-wallet JSON-RPC (bundled, app v2.1+;
#                  same z0-wallet crate with patches/android-lock-fallbacks.patch)
#                  + patches/upstream-wallet-rpc-owner-binder.patch (RC10: attach the d2 owner
#                  binder when the RPC opens a hot wallet, so incoming payments alongside
#                  staking claim notes are received; upstream-compatible, separate patch)
#                  + patches/upstream-wallet-dry-run-safety.patch (RC10: stake --denomination
#                  --dry-run is a true preview and never creates/submits a bond; send dry runs do
#                  not wait on the prover slot; fixed-term unstake dry run is a true preview)
#   z0-miner       CPU miner (bundled as an optional binary, off by default; pool mode only)
#   z0-dashboard   this project's dashboard + stability-test logger
#   z0-updater     this project's release checker (dashboard Updates card)
#   sa2-prover, pa2-prover     proving backends from the z0 repo
#
# Inputs:  native/z0, native/z0-Miner (pristine upstream sources), dashboard/, patches/
# Output:  dist/android-arm64/<binary> + SHA256SUMS
# Env:     Z0_BUILD_VERSION (embedded in the dashboard, default 2.2.0-rc11), ANDROID_NDK_HOME, RUSTUP_TOOLCHAIN
# Privacy: scripts/android_env.sh remaps the builder's home/profile paths out of every binary
#          (--remap-path-prefix + clang -ffile-prefix-map); this script also strips symbols,
#          debug sections and .comment, then refuses to finish if any personal path string
#          remains in a built binary.
# Needs:   bash, tar, Rust toolchain with target aarch64-linux-android (rustup target add), Android NDK r28c
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=android_env.sh
. "$ROOT/scripts/android_env.sh"
export CARGO_NET_GIT_FETCH_WITH_CLI=true CARGO_NET_RETRY=10 CARGO_HTTP_MULTIPLEXING=false
Z0_BUILD_VERSION="${Z0_BUILD_VERSION:-2.2.0-rc11}"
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
# RC10 wallet fixes (upstream-compatible, independent of the storage stack below): make
# z0-wallet-rpc attach the payment suite's d2 owner binder after opening a hot wallet, and make
# every wallet dry-run preview a true no-submit path (stake --denomination --dry-run, send dry
# run without the prover slot, fixed-term unstake dry run).
apply_patch "$ROOT/native/z0" "$ROOT/patches/upstream-wallet-rpc-owner-binder.patch"
apply_patch "$ROOT/native/z0" "$ROOT/patches/upstream-wallet-dry-run-safety.patch"
# The patches touch overlapping lines, so after the full stack is applied an earlier patch no
# longer reverse-applies on its own. The stack is recognised as applied when the last patch
# reverse-applies; only a tree without the full stack goes through the per-patch path.
LAST_PATCH="$ROOT/patches/android-statements-cache.patch"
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
  for p in android-lock-fallbacks.patch android-prune-punch.patch android-prune-hardening.patch android-statements-cache.patch; do echo "   already applied: $p"; done
else
  apply_patch "$ROOT/native/z0" "$ROOT/patches/android-lock-fallbacks.patch"
  apply_patch "$ROOT/native/z0" "$ROOT/patches/android-prune-punch.patch"
  apply_patch "$ROOT/native/z0" "$ROOT/patches/android-prune-hardening.patch"
  apply_patch "$ROOT/native/z0" "$ROOT/patches/android-statements-cache.patch"
fi

echo "== z0d (z0 node, with the Android hole-punch pruning patch)"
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
