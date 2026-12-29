#!/usr/bin/env bash
# Cross-compile environment for the z0 node on Android ARM64 (aarch64-linux-android).
# Source it (or let build_android.sh source it):   . scripts/android_env.sh
#
# Tools are looked up in this order:
#   1. environment variables you set (ANDROID_NDK_HOME, RUSTUP_TOOLCHAIN, ANDROID_API)
#   2. <repo>/tools/...  (the layout the project author used; see docs/BUILD_GUIDE.md)
#
# Tested with: Android NDK r28c, Android API level 26 (minSdk 28), Rust 1.96.0.
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ROOT/tools/ndk/android-ndk-r28c}"
export ANDROID_API="${ANDROID_API:-26}"
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-1.96.0}"

_host="$("${ANDROID_NDK_HOME}/toolchains/llvm/prebuilt/" 2>/dev/null || true)"
for _pb in "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/windows-x86_64" "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64" "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/darwin-x86_64"; do
  if [ -d "$_pb/bin" ]; then NDK_BIN="$_pb/bin"; break; fi
done
if [ -z "${NDK_BIN:-}" ] || [ ! -d "$NDK_BIN" ]; then
  echo "android_env.sh: NDK not found at $ANDROID_NDK_HOME (set ANDROID_NDK_HOME, see docs/BUILD_GUIDE.md)" >&2
  return 1 2>/dev/null || exit 1
fi

_sfx=""
[ -f "$NDK_BIN/aarch64-linux-android${ANDROID_API}-clang.cmd" ] && _sfx=".cmd"
_ar="llvm-ar"
[ -f "$NDK_BIN/llvm-ar.exe" ] && _ar="llvm-ar.exe"

export CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android${ANDROID_API}-clang${_sfx}"
export CXX_aarch64_linux_android="$NDK_BIN/aarch64-linux-android${ANDROID_API}-clang++${_sfx}"
export AR_aarch64_linux_android="$NDK_BIN/$_ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android${ANDROID_API}-clang${_sfx}"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_AR="$NDK_BIN/$_ar"
unset _pb _sfx _ar _host

# ---- build-path privacy (privacy hardening) ------------------------------------------------
# Rust embeds the source-file path of every panic location and C/C++ embeds __FILE__ / debug
# paths. On this build machine those paths start with the builder's home directory (the Windows
# user profile, for example): the user name and local folder layout would otherwise be compiled
# into every shipped binary. Rewrite the home / user-profile prefix (plus CARGO_HOME and this
# checkout) to a neutral relative path. rustc applies the LAST matching --remap-path-prefix, so
# the general home prefix is listed first and the most specific prefixes last.
# `cc`-built C/C++ code gets the same mapping through -ffile-prefix-map / -fdebug-prefix-map /
# -fmacro-prefix-map (clang). scripts/build_android.sh additionally strips symbols and the
# .comment section from every binary, and scripts/secret_scan.sh fails the release if any
# personal user-profile path is found in a binary, APK or nested archive.
z0__slash() { printf '%s' "${1//\\//}"; }
z0__back()  { printf '%s' "${1//\//\\}"; }
z0__remap_add() { # <from> <to> : add one spelling of a prefix, avoiding duplicates
  local from="$1" to="$2" pair="$1=$2" p
  [ -n "$from" ] && [ "$from" != "/" ] || return 0
  case "$from" in *[[:space:]]*) echo "android_env.sh: not remapping a path containing spaces" >&2; return 0;; esac
  for p in ${Z0__REMAP_PAIRS[@]+"${Z0__REMAP_PAIRS[@]}"}; do [ "$p" = "$pair" ] && return 0; done
  Z0__REMAP_PAIRS+=("$pair")
}
z0__remap_prefix() { # <from> <to> : every spelling rustc or cc may record for one prefix
  local from="$1" to="$2" v
  [ -n "$from" ] || return 0
  z0__remap_add "$from" "$to"
  case "$from" in *\\*) v="$(z0__slash "$from")"; [ "$v" != "$from" ] && z0__remap_add "$v" "$to";; esac
  case "$from" in */*) v="$(z0__back "$from")"; [ "$v" != "$from" ] && z0__remap_add "$v" "$to";; esac
  case "$from" in [A-Z]:*)
    v="$(printf '%s' "${from:0:1}" | tr 'A-Z' 'a-z')${from:1}"
    z0__remap_add "$v" "$to"
    z0__remap_add "\\\\?\\$from" "$to";;
  esac
  return 0
}
Z0__REMAP_PAIRS=()
if command -v cygpath >/dev/null 2>&1; then
  _z0_home="$(cygpath -w "$HOME" 2>/dev/null || printf '%s' "$HOME")"
  _z0_root="$(cygpath -w "$ROOT" 2>/dev/null || printf '%s' "$ROOT")"
  if [ -n "${CARGO_HOME:-}" ]; then _z0_cargo="$(cygpath -w "$CARGO_HOME" 2>/dev/null || printf '%s' "$CARGO_HOME")"; else _z0_cargo="${_z0_home}\\.cargo"; fi
else
  _z0_home="$HOME"; _z0_root="$ROOT"; _z0_cargo="${CARGO_HOME:-$HOME/.cargo}"
fi
z0__remap_prefix "$_z0_home" "build"
z0__remap_prefix "$_z0_cargo" "cargo-home"
z0__remap_prefix "$_z0_cargo/registry" "cargo-registry"
z0__remap_prefix "$_z0_cargo/registry/src" "cargo-registry"
z0__remap_prefix "$_z0_cargo/git" "cargo-git"
z0__remap_prefix "$_z0_root" "z0-src"
_z0_rf=""; _z0_cf=""
for _z0_pair in ${Z0__REMAP_PAIRS[@]+"${Z0__REMAP_PAIRS[@]}"}; do
  _z0_rf="$_z0_rf --remap-path-prefix=$_z0_pair"
  _z0_cf="$_z0_cf -ffile-prefix-map=$_z0_pair -fdebug-prefix-map=$_z0_pair -fmacro-prefix-map=$_z0_pair"
done
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }${_z0_rf# }"
export CFLAGS_aarch64_linux_android="${CFLAGS_aarch64_linux_android:+$CFLAGS_aarch64_linux_android }${_z0_cf# }"
export CXXFLAGS_aarch64_linux_android="${CXXFLAGS_aarch64_linux_android:+$CXXFLAGS_aarch64_linux_android }${_z0_cf# }"
export Z0_PRIVACY_REMAP_COUNT="${#Z0__REMAP_PAIRS[@]}"
unset _z0_home _z0_root _z0_cargo _z0_rf _z0_cf _z0_pair
