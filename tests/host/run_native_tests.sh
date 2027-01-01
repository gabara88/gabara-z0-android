#!/usr/bin/env bash
# Host test run for the native patch stack (the wallet / voter / staking-daemon crates under
# native/z0 with all Android patches applied).
#
# Extracts the tracked native/z0 tree from the repository (git archive HEAD -> a clean copy; no
# target/ or untracked files), applies the eleven patches in the CI order below with git apply
# (on a copy: native/z0 itself is never modified), runs the z0-wallet test suites and then the
# z0-node z0d bin tests (which compile and exercise the patched z0d.rs, e.g. the R4 log-privacy
# code):
#
#   cargo test --locked -p z0-wallet --lib --test os_lock --test stake_journal --test stake_signer \
#       --test stake_history --test vote_duty --test rpc_refresh_save --test vote_journal_recovery \
#       --test stake_preview --test stake_dry_run --test stake_run -- --test-threads=1
#   cargo test --locked -p z0-node --bin z0d -- --test-threads=1
#
# `--all` runs every z0-wallet test target (--lib --tests) instead; the z0d bin tests run in
# both modes. On Linux/macOS the cfg(unix) tests (flock(2), the CLI side-effect tests) compile
# and run against the exact Android lock code; under Git Bash on Windows the unix-only tests
# are compiled out and the cross-platform tests run. The test binaries are host programs;
# nothing is flashed or installed.
#
# Usage: bash tests/host/run_native_tests.sh [--all] [--keep] [--node-tests]
#   --keep   keep the patched temporary copy and print its path (for debugging)
#   --node-tests  also run the z0-node statements-cache, pruning and pruning_staking targets
#            (`--lib statements::`, `--test statements_cache`, `--test prune`, `--test
#            pruning_staking`, and the produce_final pruned-block test of `--test epoch_roots`;
#            pruning_staking --ignored is NOT run: it mines about 66k blocks)
# Needs: git, tar, cargo (rustup toolchain 1.96.0, or CARGO / Z0_RUST_TOOLCHAIN overrides).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
ALL=0
KEEP=0
NODE_TESTS=0
for a in "$@"; do
  case "$a" in
    --all) ALL=1 ;;
    --node-tests) NODE_TESTS=1 ;;
    --keep) KEEP=1 ;;
    -h|--help) sed -n '2,27p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "run_native_tests.sh: unknown option $a (try --help)" >&2; exit 2 ;;
  esac
done

PATCHES=(android-lock-fallbacks upstream-wallet-rpc-owner-binder upstream-wallet-dry-run-safety upstream-wallet-rpc-flush-save android-v3-storage android-statements-cache android-v3-storage-tests android-journal-safety android-log-privacy upstream-wallet-claim-binding-pairing upstream-wallet-stake-json)

[ -f "$ROOT/native/z0/Cargo.toml" ] || { echo "run_native_tests.sh: native/z0 not found at $ROOT/native/z0" >&2; exit 1; }
for p in "${PATCHES[@]}"; do
  [ -f "$ROOT/patches/$p.patch" ] || { echo "run_native_tests.sh: patches/$p.patch missing" >&2; exit 1; }
done
command -v git >/dev/null 2>&1 || { echo "run_native_tests.sh: git not found" >&2; exit 1; }

TMP="$(mktemp -d 2>/dev/null || { mkdir -p "$ROOT/logs/native-tests-tmp"; echo "$ROOT/logs/native-tests-tmp"; })"
cleanup() {
  if [ "$KEEP" = "1" ]; then echo "run_native_tests.sh: kept patched copy at $TMP/native/z0"; else rm -rf "$TMP"; fi
}
trap cleanup EXIT

echo "== extracting a clean copy of native/z0 (tracked files only)"
mkdir -p "$TMP/native"
# core.autocrlf=false keeps the exported files LF (git archive otherwise rewrites text files to
# CRLF on a Windows checkout, and the mnemonic test hashes its word list byte-for-byte).
if git -C "$ROOT" -c core.autocrlf=false -c core.eol=lf archive HEAD native/z0 2>/dev/null | tar -x -C "$TMP"; then
  :
else
  # Not a git checkout: copy the tree but skip every build directory.
  ( cd "$ROOT/native/z0" && tar --exclude='./target' --exclude='*/target' -cf - . ) | ( mkdir -p "$TMP/native/z0" && tar -xf - -C "$TMP/native/z0" )
fi
Z0="$TMP/native/z0"
[ -f "$Z0/Cargo.toml" ] || { echo "run_native_tests.sh: extraction produced no native/z0" >&2; exit 1; }

echo "== applying the patch stack (CI order, ${#PATCHES[@]} patches)"
for p in "${PATCHES[@]}"; do
  ( cd "$Z0" && git apply -p1 --check "$ROOT/patches/$p.patch" && git apply -p1 "$ROOT/patches/$p.patch" )
  echo "ok $p"
done

# The z0-node build script reads the version tag from git; the extracted copy has no repository.
export Z0D_GIT_DESCRIBE="${Z0D_GIT_DESCRIBE:-g634501b}"
CARGO="${CARGO:-cargo}"
TOOLCHAIN="${Z0_RUST_TOOLCHAIN:-1.96.0}"
if "$CARGO" "+$TOOLCHAIN" --version >/dev/null 2>&1; then
  cargo_() { "$CARGO" "+$TOOLCHAIN" "$@"; }
elif "$CARGO" --version >/dev/null 2>&1; then
  echo "run_native_tests.sh: rustup toolchain $TOOLCHAIN not available, using the default cargo"
  cargo_() { "$CARGO" "$@"; }
else
  echo "run_native_tests.sh: cargo not found (set CARGO or add rustup to PATH)" >&2; exit 1
fi
echo "== $(cargo_ --version)"

cd "$Z0"
if [ "$ALL" = "1" ]; then
  echo "== cargo test --locked -p z0-wallet --lib --tests (all targets) -- --test-threads=1"
  cargo_ test --locked -p z0-wallet --lib --tests -- --test-threads=1
else
  echo "== cargo test --locked -p z0-wallet --lib --test os_lock --test stake_journal --test stake_signer --test stake_history --test vote_duty --test rpc_refresh_save --test vote_journal_recovery --test stake_preview --test stake_dry_run --test stake_run -- --test-threads=1"
  cargo_ test --locked -p z0-wallet --lib --test os_lock --test stake_journal --test stake_signer --test stake_history --test vote_duty --test rpc_refresh_save --test vote_journal_recovery --test stake_preview --test stake_dry_run --test stake_run -- --test-threads=1
fi
# The z0d binary tests compile the patched z0d.rs (the R4 log-privacy code among it) and run
# in both modes. Z0D_GIT_DESCRIBE is exported above: the extracted copy has no git repository.
echo "== cargo test --locked -p z0-node --bin z0d -- --test-threads=1"
cargo_ test --locked -p z0-node --bin z0d -- --test-threads=1
echo "z0-node z0d bin tests: ok"
if [ "$NODE_TESTS" = "1" ]; then
  echo "== cargo test --locked -p z0-node --lib statements:: --test statements_cache (--node-tests)"
  cargo_ test --locked -p z0-node --lib statements:: -- --test-threads=1
  cargo_ test --locked -p z0-node --test statements_cache -- --test-threads=1
  echo "== cargo test --locked -p z0-node --test prune --test pruning_staking (--node-tests)"
  cargo_ test --locked -p z0-node --test prune -- --test-threads=1
  cargo_ test --locked -p z0-node --test pruning_staking -- --test-threads=1
  echo "== cargo test --locked -p z0-node --test epoch_roots produce_final_names_a_pruned_block (--node-tests)"
  cargo_ test --locked -p z0-node --test epoch_roots produce_final_names_a_pruned_block -- --test-threads=1
fi
echo "native tests: OK (${PATCHES[0]} .. ${PATCHES[${#PATCHES[@]}-1]}, ${#PATCHES[@]} patches)"
