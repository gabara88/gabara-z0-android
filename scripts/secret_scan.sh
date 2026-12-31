#!/usr/bin/env bash
# Release security & privacy scan. Checks the source tree, the whole Git history, the built ARM64
# binaries and the built APKs (including nested archives and image metadata) for:
#   - private credentials — keystores, private keys, live access tokens, RPC/wallet tokens, voter
#     keys, wallet files and credential-shaped literals;
#   - personal build paths — the current user's profile/home directory in any spelling, Windows
#     user-profile paths, POSIX home-directory paths, the builder's workspace name and Windows
#     credential/app-data locations (Rust/C source paths and debug data must be remapped out of
#     compiled binaries; see scripts/android_env.sh and scripts/build_android.sh);
#   - archive contents: ZIP/JAR/AAR/APK, TAR, TAR.GZ/TGZ, GZ, XZ, BZ2, nested at any depth;
#   - image metadata: PNG tEXt/zTXt/iTXt/eXIf/tIME/caBX/JUMBF, JPEG EXIF/XMP/IPTC/COM/JUMBF,
#     WebP EXIF/XMP, GIF comments, TIFF — descriptive metadata and metadata text;
#   - UTF-16 (LE/BE) encoded text in files, binaries, archives and metadata;
#   - optional owner-supplied personal terms (--terms <file>): fixed strings such as usernames,
#     hostnames, device serials or personal addresses. Terms are never printed — only their
#     index (T1, T2, ...) and the matching file names.
# Secrets are never printed: with --adb the live device values are read (read-only, debug-signed
# test-signed/sideload builds only) into a private temp dir and only match/no-match results are reported.
#
# Usage:
#   bash scripts/secret_scan.sh                  # tree + Git history + dist/android-arm64 + current APKs
#   bash scripts/secret_scan.sh --all-files      # additionally scan the entire project folder (tracked,
#                                                #   untracked and git-ignored files, excluding .git)
#   bash scripts/secret_scan.sh --terms <file>   # personal term list (one term per line, # comments)
#   bash scripts/secret_scan.sh --adb [ADB]      # additionally compare against the device's live secrets
#   bash scripts/secret_scan.sh --apk <file>     # scan a specific APK too (repeatable; default: dist/apk/z0node.apk and z0node-release.apk)
#   bash scripts/secret_scan.sh --binaries <dir> # scan another directory of compiled binaries (default: dist/android-arm64)
# Helpers: scripts/scan_image_meta.pl (image metadata), scripts/utf16_extract.pl (UTF-16 text).
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CALLER_PWD="$PWD"
abspath() { # resolve a path given on the command line against the caller's cwd
  case "$1" in
    /*|[A-Za-z]:[\\/]*) printf '%s\n' "$1" ;;
    *) printf '%s\n' "$CALLER_PWD/$1" ;;
  esac
}
ADB=""
ADB_REQ=0
APKS_EXTRA=()
BIN_DIR=""
BIN_DIR_SET=0
ALL_FILES=0
TERMS_FILE=""
while [ $# -gt 0 ]; do
  case "$1" in
    --adb)
      ADB_REQ=1; shift
      if [ $# -gt 0 ] && [ "${1#--}" = "$1" ]; then ADB="$1"; shift; fi ;;
    --apk)
      [ $# -ge 2 ] || { echo "secret_scan.sh: --apk needs a file" >&2; exit 2; }
      APKS_EXTRA+=("$(abspath "$2")"); shift 2 ;;
    --binaries)
      [ $# -ge 2 ] || { echo "secret_scan.sh: --binaries needs a directory" >&2; exit 2; }
      BIN_DIR="$(abspath "$2")"; BIN_DIR_SET=1; shift 2 ;;
    --all-files)
      ALL_FILES=1; shift ;;
    --terms)
      [ $# -ge 2 ] || { echo "secret_scan.sh: --terms needs a file" >&2; exit 2; }
      TERMS_FILE="$(abspath "$2")"; shift 2 ;;
    -h|--help)
      awk 'NR == 1 { next } /^#/ { sub(/^# ?/, ""); print; next } { exit }' "$0"; exit 0 ;;
    *)
      echo "secret_scan.sh: unknown argument: $1 (see --help)" >&2; exit 2 ;;
  esac
done
[ "$BIN_DIR_SET" = 1 ] || BIN_DIR="$ROOT/dist/android-arm64"
if [ "$BIN_DIR_SET" = 1 ] && [ ! -d "$BIN_DIR" ]; then
  echo "secret_scan.sh: --binaries directory not found: $BIN_DIR" >&2; exit 2
fi
for _f in ${APKS_EXTRA[@]+"${APKS_EXTRA[@]}"}; do
  [ -f "$_f" ] || { echo "secret_scan.sh: --apk file not found: $_f" >&2; exit 2; }
done
if [ -n "$TERMS_FILE" ] && [ ! -f "$TERMS_FILE" ]; then
  echo "secret_scan.sh: --terms file not found: $TERMS_FILE" >&2; exit 2
fi
if [ "$ADB_REQ" = 1 ] && [ -z "$ADB" ]; then
  for _a in "$ROOT/tools/platform-tools/adb.exe" "$ROOT/tools/platform-tools/adb"; do [ -x "$_a" ] && ADB="$_a" && break; done
  if [ -z "$ADB" ]; then ADB="$(command -v adb || true)"; fi
fi

IMG_META="$ROOT/scripts/scan_image_meta.pl"
UTF16="$ROOT/scripts/utf16_extract.pl"
[ -f "$IMG_META" ] || echo "     note: scripts/scan_image_meta.pl missing — image metadata scanning unavailable"
[ -f "$UTF16" ] || echo "     note: scripts/utf16_extract.pl missing — UTF-16 scanning unavailable"

# Personal-path patterns shared by the source and binary checks.
_CUR_USER="$(basename "${HOME:-/nonexistent}")"
if command -v cygpath >/dev/null 2>&1; then
  _m="$(cygpath -m "$HOME" 2>/dev/null || echo "$HOME")"; _CUR_USER="$(basename "$_m")"
fi
_CUR_USER_RE="$(printf '%s' "$_CUR_USER" | sed 's/[][\\.^$*+?(){}|/]/\\&/g')"
PAT_USER="[Uu]sers[\\/]${_CUR_USER_RE}[\\/]|/(home|Users)/${_CUR_USER_RE}/"
PAT_GEN_WIN='[A-Za-z]:[\\/]+[Uu]sers[\\/]'
PAT_GEN_POSIX='/(home|Users)/[A-Za-z0-9._-]+(/|[^A-Za-z0-9._-]|$)'
PAT_BUILDER='%USERPROFILE%|AppData[\\/](Roaming|Local)'
# Source-tree variant: an actual workspace path segment (not the bare word), and no
# %USERPROFILE% placeholder (the upstream z0 tree mentions that env var in its own docs).
PAT_SRC_ENV='AppData[\\/](Roaming|Local)'
# Shipped sources are pristine upstream code, so the source check keeps the narrow literal set.
PAT_CRED='-----BEGIN [A-Z ]*PRIVATE KEY-----|storePassword|keyPassword|release-keystore\.password|\.z0node-signing|z0dash=[0-9a-fA-F]{32,}'
# Binaries/APKs additionally match JSON token literals, GitHub-style tokens and snake/kebab-case
# password/secret assignments (tested to give 0 hits on the clean v2.2.0 binaries).
PAT_CRED_BIN="$PAT_CRED"'|"(token|password|passwd|secret|api_key|apiKey)"[[:space:]]*:[[:space:]]*"[0-9a-fA-F]{32,}"|gh[pousr]_[A-Za-z0-9]{36,}|[A-Za-z0-9_-]*(secret|password|passwd|api_key|api-key|apikey)[[:space:]]*=[[:space:]]*[A-Za-z0-9+/=_-]{6,}[^A-Za-z0-9+/=_.:(-]'
# File names that must never appear inside an APK, a binaries directory or a nested archive.
secret_name_find() { # <dir> [extra find options such as -maxdepth 1]
  local d="$1"; shift
  find "$d" "$@" -type f \( -name '*.jks' -o -name '*.keystore' -o -name '*.p12' -o -name '*.pfx' -o -name '*.env' -o -name 'wallet.sealed' -o -name 'z0-wallet.json*' -o -name 'voter.key' -o -name 'voter.json' -o -name 'dashboard-token' -o -name 'rpc-token' -o -name 'wallet-rpc-token' -o -name 'dashboard-sessions.json' -o -name 'release-keystore.password' \) 2>/dev/null
}

TMP="$(mktemp -d 2>/dev/null || { mkdir -p "$ROOT/logs/secret-scan-tmp"; echo "$ROOT/logs/secret-scan-tmp"; })"
trap 'rm -rf "$TMP"' EXIT

# Personal terms (optional). Values are never printed; only T1..Tn indices.
TERMS=()
: > "$TMP/terms-clean.txt"
if [ -n "$TERMS_FILE" ]; then
  while IFS= read -r _line || [ -n "$_line" ]; do
    _line="${_line%$'\r'}"
    case "$_line" in ''|'#'*) continue ;; esac
    if [ "${#_line}" -ge 3 ]; then TERMS+=("$_line"); printf '%s\n' "$_line" >> "$TMP/terms-clean.txt"; fi
  done < "$TERMS_FILE"
fi
TERMS_N=${#TERMS[@]}
terms_raw_match() { # <target> [dir-flag: -r] -> echoes "T1 T3" for matching terms (never the terms)
  local target="$1" mode="${2:-file}" i=1 out="" t
  [ "$TERMS_N" -gt 0 ] || return 0
  for t in "${TERMS[@]}"; do
    if [ "$mode" = "dir" ]; then
      if grep -r -a -q -i -F --exclude-dir=.git --exclude-dir=target --exclude-dir=tools --exclude-dir=dist --exclude-dir=logs --exclude-dir=node_modules -e "$t" "$target" 2>/dev/null; then out="$out T$i"; fi
    else
      if grep -a -q -i -F -e "$t" "$target" 2>/dev/null; then out="$out T$i"; fi
    fi
    i=$((i + 1))
  done
  printf '%s' "${out# }"
}
terms_index_match() { # <grep-file> -> echoes "T1 T2" for terms present in a decoded/UTF-16 strings index
  local idx="$1" i=1 out="" t
  [ "$TERMS_N" -gt 0 ] && [ -s "$idx" ] || return 0
  for t in "${TERMS[@]}"; do
    if grep -a -q -i -F -e "$t" "$idx" 2>/dev/null; then out="$out T$i"; fi
    i=$((i + 1))
  done
  printf '%s' "${out# }"
}
terms_first_path() { # <grep-file> -> first path matching any term (for indexes with path<TAB>string lines)
  local idx="$1" t f
  for t in ${TERMS[@]+"${TERMS[@]}"}; do
    f="$(grep -a -i -F -e "$t" "$idx" 2>/dev/null | head -1 | cut -f1)"
    if [ -n "$f" ]; then printf '%s' "$f"; return 0; fi
  done
  return 0
}

HITS=0
CHECKS=0
ok() { CHECKS=$((CHECKS + 1)); echo "ok   - $1"; }
hit() { CHECKS=$((CHECKS + 1)); HITS=$((HITS + 1)); echo "HIT  - $1"; }
cd "$ROOT" || exit 2

# ---------------------------------------------------------------- reviewed synthetic long-form z01
# test vectors (WP4 review)
# The long-form address rule (z01 followed by 100+ [0-9a-z]) flags any such literal in tracked /
# project files outside the upstream native/z0 test vectors. A few committed WP3 UI/helper test
# vectors are CONSTRUCTED synthetic Bech32m strings, not wallet addresses, and are allowlisted
# here by exact path AND exact content (nothing else in those files is exempt):
#   - tests/host/com/gabara/z0node/WP3HelpersTest.java: the ADDR_A constant, "z01" followed
#     only by 'a' (2870 times) — a placeholder built by the test itself;
#   - tests/ui/fixtures/address-valid.txt, address-valid2.txt, address-badcheck.txt: single-line
#     fixture files whose repeated "zyg3" motif was written by hand; the sha256 of the reviewed
#     file is pinned below, so editing a fixture to a real-looking address flags it again;
#   - any literal containing "fixture" (z012fixtureaddress..., z012fixturelongaddress...) is a
#     placeholder by construction (already used by the earlier rule).
# Everything else (a random-looking long-form z01 literal) is still a HIT, and the hit message
# lists only the non-excluded files.
LONG_ADDR_SHA_VALID="e5e34a006615cd0bd4326b73a28439fb012c347190b1bba0dd62e5cc8c93d80b"
LONG_ADDR_SHA_VALID2="88e372cbe19bbdc7d06d80856b347b4444fac7ea03dbcfa3e95fe2682b011ebc"
LONG_ADDR_SHA_BADCHECK="ba585adaf53a3f463c2437116b78f72bec675ba3ef5a0b2daa1282101892c0f0"
long_addr_reviewed_vector() { # <repo-relative path> <literal>: 0 = reviewed synthetic vector at this path
  case "$1" in
    tests/host/com/gabara/z0node/WP3HelpersTest.java)
      [ "${#2}" -eq 2873 ] && [ "$(printf '%s' "$2" | tr -d 'a')" = "z01" ] ;;
    tests/ui/fixtures/address-valid.txt|tests/ui/fixtures/address-valid2.txt|tests/ui/fixtures/address-badcheck.txt)
      local want
      case "$1" in
        tests/ui/fixtures/address-valid.txt) want="$LONG_ADDR_SHA_VALID" ;;
        tests/ui/fixtures/address-valid2.txt) want="$LONG_ADDR_SHA_VALID2" ;;
        *) want="$LONG_ADDR_SHA_BADCHECK" ;;
      esac
      [ "$(sha256sum "$ROOT/$1" 2>/dev/null | awk '{print $1}')" = "$want" ] && [ "$2" = "$(tr -d '\r\n' < "$ROOT/$1")" ] ;;
    *) return 1 ;;
  esac
}
long_addr_file_flagged() { # <repo-relative path>: 0 = contains a long-form literal that is NOT excluded
  local rel="$1" lit
  while IFS= read -r lit; do
    [ -n "$lit" ] || continue
    case "$lit" in *[fF][iI][xX][tT][uU][rR][eE]*) continue ;; esac
    long_addr_reviewed_vector "$rel" "$lit" && continue
    return 0
  done < <(grep -I -o -E -- 'z01[0-9a-z]{100,}' "$ROOT/$rel" 2>/dev/null || true)
  return 1
}
long_addr_scan_files() { # stdin: repo-relative candidate paths -> prints the non-excluded ones
  local rel
  while IFS= read -r rel; do
    [ -n "$rel" ] || continue
    if long_addr_file_flagged "$rel"; then printf '%s\n' "$rel"; fi
  done
}

# ---------------------------------------------------------------- UTF-16 index (cached per target)
UTF16_N=0
declare -A UTF16_IDX=()
utf16_index() { # <file-or-dir> -> prints path of a text file holding the UTF-16-decoded strings
  local t="$1"
  if [ -n "${UTF16_IDX[$t]:-}" ]; then printf '%s' "${UTF16_IDX[$t]}"; return 0; fi
  UTF16_N=$((UTF16_N + 1)); local out="$TMP/utf16-$UTF16_N.txt"; : > "$out"
  if [ -f "$UTF16" ]; then perl "$UTF16" --strings "$t" > "$out" 2>/dev/null || true; fi
  UTF16_IDX[$t]="$out"
  printf '%s' "$out"
}

# ---------------------------------------------------------------- image metadata
IMG_SCAN_N=0
scan_images_agg() { # <label> <file-list-file (one image path per line)>
  local label="$1" list="$2"
  [ -f "$IMG_META" ] || return 0
  local n=0 meta_bad=() meta_up=() txt_bad=() f rel flags strs
  while IFS= read -r f || [ -n "$f" ]; do
    [ -n "$f" ] && [ -f "$f" ] || continue
    n=$((n + 1))
    flags="$(perl "$IMG_META" --flags "$f" 2>/dev/null | tr '\n' ' ' | sed 's/ *$//')"
    rel="${f#$ROOT/}"
    if [ -n "$flags" ]; then
      case "$rel" in native/*) meta_up+=("$rel [$flags]");; *) meta_bad+=("$rel [$flags]");; esac
    fi
    strs="$TMP/imgstr.txt"
    perl "$IMG_META" --strings "$f" > "$strs" 2>/dev/null || : > "$strs"
    local bad=""
    if [ -s "$strs" ]; then
      if LC_ALL=C grep -q -i -E -- "$PAT_USER|$PAT_GEN_WIN|$PAT_GEN_POSIX|$PAT_BUILDER" "$strs"; then bad="path"; fi
      if LC_ALL=C grep -q -E -- "$PAT_CRED_BIN" "$strs"; then bad="$bad credential"; fi
      if [ "$TERMS_N" -gt 0 ]; then
        local tm; tm="$(terms_index_match "$strs")"; [ -n "$tm" ] && bad="$bad terms($tm)"
      fi
    fi
    [ -n "$bad" ] && txt_bad+=("$rel [$bad]")
  done < "$list"
  if [ "$n" -eq 0 ]; then return 0; fi
  if [ ${#meta_bad[@]} -gt 0 ]; then hit "$label: descriptive image metadata present in ${#meta_bad[@]} of $n image(s): ${meta_bad[*]:0:6}"; elif [ ${#meta_up[@]} -gt 0 ]; then ok "$label: no descriptive metadata in project files; ${#meta_up[@]} unmodified upstream native/ image(s) carry upstream metadata (${meta_up[*]:0:3}) — metadata text checked separately"; else ok "$label: $n image(s) have no descriptive metadata (text/exif/xmp/comment/iptc/c2pa/time)"; fi
  if [ ${#txt_bad[@]} -gt 0 ]; then hit "$label: image metadata text matches personal/path/credential/term pattern in: ${txt_bad[*]:0:6}"; else ok "$label: image metadata text has no personal path, credential or term match ($n image(s))"; fi
}
is_image_name() {
  case "$(printf '%s' "$1" | tr 'A-Z' 'a-z')" in
    *.png|*.jpg|*.jpeg|*.webp|*.gif|*.tif|*.tiff|*.bmp) return 0 ;;
    *) return 1 ;;
  esac
}
images_in_dir_to_list() { # <dir> <out-list>
  find "$1" -type f 2>/dev/null | while IFS= read -r f; do is_image_name "$f" && printf '%s\n' "$f"; done > "$2"
}

echo "== 1. sensitive files must not be tracked or present in the tree"
bad_files="$(git ls-files | grep -E '(^|/)([^/]*\.(jks|keystore|p12|pfx|kdbx)|id_rsa[^/]*|\.env[^/]*|wallet\.sealed|z0-wallet\.json[^/]*|voter\.key|voter\.json|votes|dashboard-token|rpc-token|wallet-rpc-token|dashboard-sessions\.json)$' || true)"
if [ -n "$bad_files" ]; then hit "sensitive file tracked: $(echo "$bad_files" | tr '\n' ' ')"; else ok "no keystore / wallet / voter key / token file is tracked by git"; fi
leaks="$(git ls-files -o --exclude-standard | grep -E '(\.jks$|\.keystore$|\.p12$|wallet\.sealed$|z0-wallet\.json|voter\.key$|dashboard-token$|dashboard-sessions\.json$|release-keystore\.password$)' || true)"
if [ -n "$leaks" ]; then hit "sensitive untracked file in the repo: $(echo "$leaks" | tr '\n' ' ')"; else ok "no untracked keystore / wallet / voter / token file in the repo"; fi
if [ -d "$ROOT/.z0node-signing" ]; then hit "release signing directory .z0node-signing exists inside the repository"; else ok "no .z0node-signing directory inside the repository"; fi

echo "== 2. private key material and personal paths in tracked sources"
if git grep -I -l -E -- '-----BEGIN [A-Z ]*PRIVATE KEY-----' -- . ':!tests' >/dev/null 2>&1; then hit "private key block in tracked files"; else ok "no private key block in tracked files"; fi
if git grep -I -l -E -- 'z0dash=[0-9a-fA-F]{32,}|"token"[[:space:]]*:[[:space:]]*"[0-9a-fA-F]{32,}"' -- . ':!tests' >/dev/null 2>&1; then
  echo "     files:"; git grep -I -l -E -- 'z0dash=[0-9a-fA-F]{32,}|"token"[[:space:]]*:[[:space:]]*"[0-9a-fA-F]{32,}"' -- . ':!tests' | head -5
  hit "token-shaped literal in tracked files"
else ok "no 'z0dash=<hex>' / token literal in tracked sources or docs (tests excluded: fake fixture values only)"; fi
# shipped source directories must not hard-code a personal profile/home path (documentation is
# not part of the app or its build)
# (the scanner itself is excluded: it necessarily contains the detection patterns as text)
ship_src="$(git grep -I -l -E -- "$PAT_USER|$PAT_GEN_WIN|$PAT_GEN_POSIX|$PAT_SRC_ENV" -- app dashboard scripts config patches native tests/host tests/punchtest tests/locktest ':!scripts/secret_scan.sh' 2>/dev/null || true)"
if [ -n "$ship_src" ]; then hit "personal profile/home path hard-coded in shipped sources: $(echo "$ship_src" | tr '\n' ' ')"; else ok "no personal profile/home path in app, dashboard, scripts, config, patches, native or shipped tests"; fi
ship_cred="$(git grep -I -l -E -- "$PAT_CRED" -- app dashboard scripts config patches native tests/host tests/punchtest tests/locktest ':!scripts/secret_scan.sh' 2>/dev/null || true)"
if [ -n "$ship_cred" ]; then hit "credential-shaped literal in shipped sources: $(echo "$ship_cred" | tr '\n' ' ')"; else ok "no credential-shaped literal in shipped sources"; fi
# Wallet addresses: only the 62-character donation address is intentionally public. A long-form
# address (100+ characters after the prefix) must not sit in tracked files; upstream test vectors,
# placeholder addresses that contain "fixture" and the reviewed synthetic test vectors allowlisted
# above (exact path + exact content) are excluded; the hit lists only the non-excluded files.
long_addr_files="$( (git grep -I -l -E -- 'z01[0-9a-z]{100,}' -- . ':!native/z0*' 2>/dev/null || true) | long_addr_scan_files | tr '\n' ' ' | sed 's/ $//')"
if [ -n "$long_addr_files" ]; then hit "long-form z0 address literal in tracked files (outside upstream test vectors and reviewed synthetic fixtures): $long_addr_files"; else ok "no long-form z0 wallet address literal in tracked files outside upstream test vectors and reviewed synthetic fixtures (test fixtures use 'fixture' placeholders or the allowlisted synthetic vectors; the public donation address is 62 characters)"; fi
if [ "$TERMS_N" -gt 0 ]; then
  t_tree="$(terms_raw_match "$ROOT" dir)"
  if [ -n "$t_tree" ]; then hit "personal term(s) $t_tree found somewhere in the working tree"; else ok "no personal term from the terms file ($TERMS_N terms) in the working tree"; fi
  ti_tree="$(utf16_index "$ROOT")"
  t_u16="$(terms_index_match "$ti_tree")"
  if [ -n "$t_u16" ]; then hit "personal term(s) $t_u16 found in UTF-16 text: $(terms_first_path "$ti_tree")"; else ok "no personal term in UTF-16-decoded text of the working tree"; fi
  commits_all="$(git rev-list --all 2>/dev/null)"
  if [ -n "$commits_all" ]; then
    th=""; for ((k = 1; k <= TERMS_N; k++)); do :; done
    i=1; for t in "${TERMS[@]}"; do
      if git grep -q -I -i -F -e "$t" $commits_all -- . ':!native' ':!dist' ':!screenshots' ':!logs' >/dev/null 2>&1; then th="$th T$i"; fi
      i=$((i + 1))
    done
    if [ -n "$th" ]; then hit "personal term(s)${th} found in Git history"; else ok "no personal term from the terms file in any Git commit"; fi
  fi
else
  echo "     (no --terms file given: personal name / hostname / serial / balance terms not checked)"
fi

echo "== 3. live secrets vs tree, Git history and APKs"
APKS=()
APK_CAND=()
for f in "$ROOT/dist/apk/z0node.apk" "$ROOT/dist/apk/z0node-release.apk" ${APKS_EXTRA[@]+"${APKS_EXTRA[@]}"}; do [ -f "$f" ] && APK_CAND+=("$f"); done
if [ ${#APK_CAND[@]} -eq 0 ]; then
  echo "secret_scan.sh: no APK found to scan (build dist/apk/z0node.apk or pass --apk <file>)" >&2; exit 2
fi
apk_hash() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | awk '{print $1}'; elif command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1" | awk '{print $1}'; fi; }
_seen_hashes=""
for f in "${APK_CAND[@]}"; do
  h="$(apk_hash "$f")"
  if [ -n "$h" ]; then
    case " $_seen_hashes " in
      *" $h "*) echo "     (skipping duplicate APK $(basename "$f"): identical content already queued)"; continue ;;
    esac
    _seen_hashes="$_seen_hashes $h"
  fi
  APKS+=("$f")
done
APKDIRS=()
for a in "${APKS[@]}"; do
  d="$TMP/apk-$(basename "$a" .apk)"; mkdir -p "$d"
  if unzip -q -o "$a" -d "$d" </dev/null 2>/dev/null; then APKDIRS+=("$d"); else echo "     warning: could not unzip $a"; fi
done
if [ -n "$ADB" ]; then
  "$ADB" get-state >/dev/null 2>&1 || { echo "     warning: no device reachable via adb — live secret comparison skipped"; ADB=""; }
fi
if [ -n "$ADB" ]; then
  dev() { "$ADB" exec-out run-as com.gabara.z0node cat "$1" 2>/dev/null; }
  get_secret() { # name remote-path
    local name="$1" path="$2" out="$TMP/secret-$1"
    dev "$path" | tr -d '\r' > "$out.raw"
    # needle: first line(s), trimmed, capped at 512 bytes (encrypted wallet JSON etc. stay single-line)
    head -c 512 "$out.raw" | tr -d '\n' > "$out"
    rm -f "$out.raw"
    local len; len=$(wc -c < "$out" | tr -d ' ')
    if [ "$len" -lt 8 ]; then echo "     skip $name (not readable on this build or too short)"; return 1; fi
    return 0
  }
  items=("dashboard-token:files/z0/run/dashboard-token" "rpc-token:files/z0/data/rpc-token" "wallet-rpc-token:files/z0/run/wallet-rpc-token" "voter-key:files/z0/data/voter/voter.key" "p2p-identity:files/z0/data/p2p-identity" "wallet-voter-pairing:files/z0/data/wallet/z0-wallet.voter" "vote-journal:files/z0/data/voter/votes" "voter-json:files/z0/data/voter/voter.json" "wallet-file:files/z0/data/wallet/z0-wallet.json" "staking-keystore:files/z0/data/wallet/z0-wallet.json.stakesign")
  for it in "${items[@]}"; do
    name="${it%%:*}"; path="${it#*:}"
    get_secret "$name" "$path" || continue
    needle="$TMP/secret-$name"
    if grep -r -a -F -q -f "$needle" --exclude-dir=.git --exclude-dir=target --exclude-dir=logs --exclude-dir=tools --exclude-dir=secret-scan-tmp . 2>/dev/null; then
      hit "live $name value appears in the repository tree"
    else ok "live $name not in the repository tree"; fi
    commits="$(git rev-list --all 2>/dev/null)"
    if [ -n "$commits" ] && git grep -F -q -f "$needle" $commits -- . >/dev/null 2>&1; then hit "live $name value appears in Git history"; else ok "live $name not in Git history"; fi
    for d in ${APKDIRS[@]+"${APKDIRS[@]}"}; do
      bn="$(basename "$d")"
      if grep -r -a -F -q -f "$needle" "$d" 2>/dev/null; then hit "live $name value appears in $bn"; else ok "live $name not in $bn"; fi
    done
  done
else
  echo "     (no --adb: live device secrets were not read; heuristic checks only)"
fi

echo "== 4. APK contents hygiene"
for d in ${APKDIRS[@]+"${APKDIRS[@]}"}; do
  bn="$(basename "$d")"
  if { secret_name_find "$d" | grep -q .; } || find "$d" -type f \( -name 'selftest*' -o -name '*fixture*' \) | grep -q .; then hit "$bn contains dev/secret files"; else ok "$bn has no keystore / wallet / voter / token / env / test fixture files"; fi
  if grep -r -a -q -E -- '-----BEGIN [A-Z ]*PRIVATE KEY-----' "$d" 2>/dev/null; then hit "$bn contains a private key block"; else ok "$bn contains no private key block"; fi
  if grep -r -a -q -E 'z0dash=[0-9a-f]{32,}' "$d" 2>/dev/null; then hit "$bn contains a z0dash=<hex> literal"; else ok "$bn contains no z0dash=<hex> literal"; fi
done
[ ${#APKDIRS[@]} -eq 0 ] && echo "     (no APK could be unpacked)"

echo "== 5. compiled binaries, APK contents, archives and nested archives: personal paths, credentials, UTF-16"
scan_paths() { # <label> <file-or-dir>
  local label="$1" target="$2"
  if LC_ALL=C grep -r -a -q -i -E -- "$PAT_USER" "$target" 2>/dev/null; then hit "$label: current user's profile/home path found"; else ok "$label: no current-user profile/home path"; fi
  if LC_ALL=C grep -r -a -q -i -E -- "$PAT_GEN_WIN" "$target" 2>/dev/null; then hit "$label: Windows user-profile path found"; else ok "$label: no Windows user-profile path"; fi
  if LC_ALL=C grep -r -a -q -E -- "$PAT_GEN_POSIX" "$target" 2>/dev/null; then hit "$label: POSIX home-directory path found"; else ok "$label: no POSIX home-directory path"; fi
  if LC_ALL=C grep -r -a -q -E -- "$PAT_BUILDER" "$target" 2>/dev/null; then hit "$label: builder environment/workspace path found"; else ok "$label: no builder environment/workspace path"; fi
  if LC_ALL=C grep -r -a -q -E -- "$PAT_CRED_BIN" "$target" 2>/dev/null; then hit "$label: credential-shaped literal found"; else ok "$label: no credential-shaped literal"; fi
  local idx; idx="$(utf16_index "$target")"
  if [ -s "$idx" ] && LC_ALL=C grep -q -i -E -- "$PAT_USER|$PAT_GEN_WIN|$PAT_GEN_POSIX|$PAT_BUILDER" "$idx"; then hit "$label: UTF-16-encoded personal path found"; else ok "$label: no UTF-16-encoded personal path"; fi
  if [ -s "$idx" ] && LC_ALL=C grep -q -E -- "$PAT_CRED_BIN" "$idx"; then hit "$label: UTF-16-encoded credential-shaped literal found"; else ok "$label: no UTF-16-encoded credential-shaped literal"; fi
  if [ "$TERMS_N" -gt 0 ]; then
    local tr tu f
    if [ -d "$target" ]; then tr="$(terms_raw_match "$target" dir)"; else tr="$(terms_raw_match "$target" file)"; fi
    tu="$(terms_index_match "$idx")"
    if [ -n "$tr$tu" ]; then
      f="$(terms_first_path "$idx")"; [ -z "$f" ] && f="(raw)"
      hit "$label: personal term(s) matched (raw:${tr:-none}; utf16:${tu:-none})${f:+ at $f}"
    else ok "$label: no personal term from the terms file"; fi
  fi
}
# 5a. the compiled ARM64 binaries the APK bundles (ELF files only)
if [ -d "$BIN_DIR" ]; then
  nbin=0
  for f in "$BIN_DIR"/*; do
    [ -f "$f" ] || continue
    [ "$(head -c 4 "$f" | od -An -tx1 2>/dev/null | tr -d ' \r\n')" = "7f454c46" ] || continue
    scan_paths "bin/$(basename "$f")" "$f"; nbin=$((nbin + 1))
  done
  if [ "$nbin" -gt 0 ]; then
    if [ "$BIN_DIR" = "$ROOT/dist/android-arm64" ] && [ "$nbin" -ne 9 ]; then hit "expected 9 compiled binaries in dist/android-arm64, found $nbin"; fi
    if secret_name_find "$BIN_DIR" -maxdepth 1 | grep -q .; then hit "binaries directory $(basename "$BIN_DIR") contains a credential/secret file"; else ok "binaries directory $(basename "$BIN_DIR") has no credential/secret file"; fi
  else
    echo "     (no compiled ELF binaries in $BIN_DIR)"
  fi
else
  echo "     (binary directory not found: $BIN_DIR — build with scripts/build_android.sh first)"
fi
# 5b. everything inside the APKs (assets/bin binaries, classes.dex, resources, ...)
for d in ${APKDIRS[@]+"${APKDIRS[@]}"}; do scan_paths "apk:$(basename "$d")" "$d"; done

# 5c. archives: ZIP/JAR/AAR/APK, TAR, TAR.GZ/TGZ, GZ, XZ, BZ2 — inside the APKs, tracked archives,
#     tracked JARs, and (--all-files) any archive in the project tree; nested to any depth (<= 200).
NESTED_DIRS=(); NESTED_LABELS=(); NESTED_N=0
ARCHIVE_NAMES="$TMP/archive-names.txt"; : > "$ARCHIVE_NAMES"
tar_extract() { # <tar-file> <dest-dir>; prints member list to ARCHIVE_NAMES with prefix in TAR_LABEL
  tar --force-local --no-same-owner --no-same-permissions -xf "$1" -C "$2" >/dev/null 2>&1 || return 1
  tar --force-local -tf "$1" 2>/dev/null | sed "s|^|$TAR_LABEL!|" >> "$ARCHIVE_NAMES" || true
  return 0
}
add_archive() { # <archive-file> <label>
  local arc="$1" label="$2" nd kind="" magic inner
  NESTED_N=$((NESTED_N + 1)); nd="$TMP/archive-$NESTED_N"; mkdir -p "$nd/x"
  magic="$(od -An -tx1 -N8 "$arc" 2>/dev/null | tr -d ' \r\n')"
  case "$magic" in
    504b0304*) kind=zip ;;
    1f8b*) kind=decompress ;;
    fd377a585a00*) kind=decompress ;;
    425a68*) kind=decompress ;;
  esac
  if [ -z "$kind" ]; then
    if [ "$(dd if="$arc" bs=1 skip=257 count=5 2>/dev/null)" = "ustar" ]; then kind=tar; fi
  fi
  case "$(basename "$arc" | tr 'A-Z' 'a-z')" in
    *.zip|*.jar|*.aar|*.apk) [ -z "$kind" ] && kind=zip ;;
    *.tar) [ -z "$kind" ] && kind=tar ;;
    *.tar.gz|*.tgz|*.gz|*.tar.xz|*.txz|*.xz|*.tar.bz2|*.tbz2|*.bz2) [ -z "$kind" ] && kind=decompress ;;
  esac
  TAR_LABEL="$label"
  local okun=0
  if [ "$kind" = zip ]; then
    unzip -q -o "$arc" -d "$nd/x" </dev/null 2>/dev/null && okun=1
    unzip -Z1 "$arc" </dev/null 2>/dev/null | sed "s|^|$label!|" >> "$ARCHIVE_NAMES" || true
  elif [ "$kind" = tar ]; then
    tar_extract "$arc" "$nd/x" && okun=1
  elif [ "$kind" = decompress ]; then
    inner="$nd/.stream"
    local dec_ok=0
    case "$magic" in
      1f8b*) gzip -dc "$arc" > "$inner" 2>/dev/null && dec_ok=1 ;;
      fd377a585a00*) xz -dc "$arc" > "$inner" 2>/dev/null && dec_ok=1 ;;
      425a68*) bzip2 -dc "$arc" > "$inner" 2>/dev/null && dec_ok=1 ;;
    esac
    if [ "$dec_ok" = 1 ]; then
      if [ "$(dd if="$inner" bs=1 skip=257 count=5 2>/dev/null)" = "ustar" ]; then
        tar_extract "$inner" "$nd/x" && okun=1
        rm -f "$inner"
      else
        local name; name="$(basename "$arc" | sed -E 's/\.(gz|tgz|xz|txz|bz2|tbz2)$//')"
        mv "$inner" "$nd/x/${name:-member}"; okun=1
        echo "$label!${name:-member}" >> "$ARCHIVE_NAMES"
      fi
    fi
  fi
  if [ "$okun" = 1 ]; then NESTED_DIRS+=("$nd/x"); NESTED_LABELS+=("$label"); else echo "     warning: could not unpack archive $label (type ${kind:-unknown})"; rm -rf "$nd"; fi
}
FIND_ARCH="$ROOT/scripts/find_archives.pl"
find_archives() { # zip-format / tar / gzip / xz / bzip2 files by extension or magic, whatever the name
  if [ -f "$FIND_ARCH" ]; then
    perl "$FIND_ARCH" "$1" 2>/dev/null || true
  else
    find "$1" -type f 2>/dev/null
  fi
}
for d in ${APKDIRS[@]+"${APKDIRS[@]}"}; do
  while IFS= read -r arc; do [ -n "$arc" ] && add_archive "$arc" "archive:$(basename "$d")!$(basename "$arc")"; done < <(find_archives "$d")
done
while IFS= read -r arc; do [ -f "$arc" ] && add_archive "$arc" "repo-jar:$arc"; done < <(git ls-files '*.jar' '*.zip' '*.tar' '*.tar.gz' '*.tgz' '*.gz' '*.tar.xz' '*.xz' '*.tar.bz2' '*.bz2' '*.apk' 2>/dev/null || true)

# ---------------------------------------------------------------- section 7 (prep): whole-tree walk
TREE_IMAGES=""; TREE_ARCHIVES=""; TREE_ELF=""; TREE_TEXT=""
if [ "$ALL_FILES" = 1 ]; then
  : > "$TMP/tree-all.txt"; : > "$TMP/tree-images.txt"; : > "$TMP/tree-archives.txt"; : > "$TMP/tree-elf.txt"; : > "$TMP/tree-text.txt"
  find "$ROOT" -path "$ROOT/.git" -prune -o -type f -print 2>/dev/null > "$TMP/tree-all.txt"
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    magic="$(od -An -tx1 -N8 "$f" 2>/dev/null | tr -d ' \r\n')"
    case "$magic" in
      7f454c46*) printf '%s\n' "$f" >> "$TMP/tree-elf.txt"; continue ;;
    esac
    if is_image_name "$f"; then printf '%s\n' "$f" >> "$TMP/tree-images.txt"; continue; fi
    case "$magic" in
      504b0304*|1f8b*|fd377a585a00*|425a68*) printf '%s\n' "$f" >> "$TMP/tree-archives.txt"; continue ;;
    esac
    case "$(printf '%s' "$f" | tr 'A-Z' 'a-z')" in
      *.tar|*.tar.gz|*.tgz|*.gz|*.tar.xz|*.txz|*.xz|*.tar.bz2|*.tbz2|*.bz2) printf '%s\n' "$f" >> "$TMP/tree-archives.txt"; continue ;;
    esac
    printf '%s\n' "$f" >> "$TMP/tree-text.txt"
  done < "$TMP/tree-all.txt"
  while IFS= read -r arc; do [ -f "$arc" ] && add_archive "$arc" "tree:${arc#$ROOT/}"; done < "$TMP/tree-archives.txt"
fi
_done=0
while [ "$_done" -lt "${#NESTED_DIRS[@]}" ] && [ "$_done" -lt 200 ]; do
  nd="${NESTED_DIRS[$_done]}"; pl="${NESTED_LABELS[$_done]}"
  while IFS= read -r arc; do [ -n "$arc" ] && add_archive "$arc" "$pl!$(basename "$arc")"; done < <(find_archives "$nd")
  _done=$((_done + 1))
done
if [ ${#NESTED_DIRS[@]} -eq 0 ]; then
  echo "     (no archives found inside the APKs, tracked archives or the tree)"
else
  for ((i = 0; i < ${#NESTED_DIRS[@]}; i++)); do
    nd="${NESTED_DIRS[$i]}"; lb="${NESTED_LABELS[$i]}"
    scan_paths "$lb" "$nd"
    if secret_name_find "$nd" | grep -q .; then hit "$lb contains a credential/secret file"; else ok "$lb has no credential/secret file"; fi
    images_in_dir_to_list "$nd" "$TMP/list-arcimg-$i.txt"
    scan_images_agg "$lb" "$TMP/list-arcimg-$i.txt"
  done
fi
# archive member names (tar / gz / zip listings) must not carry personal paths or terms
if [ -s "$ARCHIVE_NAMES" ]; then
  if LC_ALL=C grep -q -i -E -- "$PAT_USER|$PAT_GEN_WIN|$PAT_GEN_POSIX|$PAT_SRC_ENV" "$ARCHIVE_NAMES"; then hit "archive member name with a personal path found"; else ok "archive member names ($(wc -l < "$ARCHIVE_NAMES" | tr -d ' ')) have no personal path"; fi
  if [ "$TERMS_N" -gt 0 ]; then t_an="$(terms_index_match "$ARCHIVE_NAMES")"; if [ -n "$t_an" ]; then hit "archive member name matches personal term(s): $t_an"; else ok "archive member names have no personal term"; fi; fi
fi

echo "== 6. image metadata in the project (tracked files; --all-files adds every image in the tree)"
: > "$TMP/tracked-images.txt"
while IFS= read -r f; do [ -f "$f" ] && is_image_name "$f" && printf '%s\n' "$f" >> "$TMP/tracked-images.txt"; done < <(git ls-files 2>/dev/null || true)
scan_images_agg "tracked images" "$TMP/tracked-images.txt"
if [ "$ALL_FILES" = 1 ] && [ -s "$TMP/tree-images.txt" ]; then
  scan_images_agg "project tree images (tracked + untracked + ignored)" "$TMP/tree-images.txt"
fi
for d in ${APKDIRS[@]+"${APKDIRS[@]}"}; do
  images_in_dir_to_list "$d" "$TMP/list-apkimg.txt"
  scan_images_agg "apk:$(basename "$d") images" "$TMP/list-apkimg.txt"
done
if [ -d "$BIN_DIR" ]; then
  nimg=0; : > "$TMP/bin-images.txt"
  for f in "$BIN_DIR"/*; do [ -f "$f" ] || continue; case "$(head -c 4 "$f" | od -An -tx1 2>/dev/null | tr -d ' \r\n')" in 7f454c46) ;; *) is_image_name "$f" && { printf '%s\n' "$f" >> "$TMP/bin-images.txt"; nimg=$((nimg + 1)); } ;; esac; done
  [ "$nimg" -gt 0 ] && scan_images_agg "binaries directory images" "$TMP/bin-images.txt"
fi

if [ "$ALL_FILES" = 1 ]; then
  echo "== 7. entire project folder (tracked, untracked and git-ignored files; .git excluded)"
  n_all="$(wc -l < "$TMP/tree-all.txt" | tr -d ' ')"; n_txt="$(wc -l < "$TMP/tree-text.txt" | tr -d ' ')"
  n_img="$(wc -l < "$TMP/tree-images.txt" | tr -d ' ')"; n_arc="$(wc -l < "$TMP/tree-archives.txt" | tr -d ' ')"; n_elf="$(wc -l < "$TMP/tree-elf.txt" | tr -d ' ')"
  ok "project folder file inventory: $n_all file(s) — $n_txt text/other, $n_img image(s), $n_arc archive(s), $n_elf ELF binary(ies)"
  # 7a. file names
  sed "s|^$ROOT/||" "$TMP/tree-all.txt" > "$TMP/tree-relnames.txt"
  if LC_ALL=C grep -q -i -E -- "$PAT_USER|$PAT_GEN_WIN|$PAT_GEN_POSIX|$PAT_SRC_ENV" "$TMP/tree-relnames.txt"; then hit "file name with a personal path in the project folder"; else ok "file names ($n_all): no personal path pattern"; fi
  if [ "$TERMS_N" -gt 0 ]; then t_fn="$(terms_index_match "$TMP/tree-relnames.txt")"; if [ -n "$t_fn" ]; then hit "file name matches personal term(s): $t_fn"; else ok "file names ($n_all): no personal term"; fi; fi
  # 7b. text/other files (raw patterns)
  tr '\n' '\0' < "$TMP/tree-text.txt" | xargs -0 -r grep -l -I -i -E -- "$PAT_USER|$PAT_GEN_WIN|$PAT_GEN_POSIX|$PAT_SRC_ENV" 2>/dev/null | grep -v -E '/scripts/secret_scan\.sh$' > "$TMP/hit-path.txt" || true
  if [ -s "$TMP/hit-path.txt" ]; then hit "personal profile/home path in project text files: $(sed "s|^$ROOT/||" "$TMP/hit-path.txt" | head -5 | tr '\n' ' ')"; else ok "no personal profile/home path in $n_txt text files (scanner itself excluded)"; fi
  tr '\n' '\0' < "$TMP/tree-text.txt" | xargs -0 -r grep -l -I -E -- "$PAT_CRED" 2>/dev/null | grep -v -E '/scripts/secret_scan\.sh$' > "$TMP/hit-cred.txt" || true
  if [ -s "$TMP/hit-cred.txt" ]; then hit "credential-shaped literal in project text files: $(sed "s|^$ROOT/||" "$TMP/hit-cred.txt" | head -5 | tr '\n' ' ')"; else ok "no credential-shaped literal in $n_txt text files (scanner itself excluded)"; fi
  tr '\n' '\0' < "$TMP/tree-text.txt" | xargs -0 -r grep -l -I -E -- 'z01[0-9a-z]{100,}' 2>/dev/null > "$TMP/hit-longaddr.txt" || true
  n_upaddr="$(grep -c -E "^$ROOT/native/" "$TMP/hit-longaddr.txt" 2>/dev/null || true)"; n_upaddr="${n_upaddr:-0}"
  grep -v -E "^$ROOT/native/" "$TMP/hit-longaddr.txt" | sed "s|^$ROOT/||" | long_addr_scan_files > "$TMP/hit-longaddr-proj.txt" || true
  if [ -s "$TMP/hit-longaddr-proj.txt" ]; then
    hit "long-form z0 address literal in project text files: $(head -5 "$TMP/hit-longaddr-proj.txt" | tr '\n' ' ')"
  elif [ "$n_upaddr" -gt 0 ]; then ok "no long-form z0 address literal outside the unmodified upstream native/ test vectors and the reviewed synthetic fixtures ($n_upaddr upstream file(s) contain upstream test vectors; not flagged)"; else ok "no long-form z0 address literal in project text files outside the reviewed synthetic fixtures"; fi
  if [ "$TERMS_N" -gt 0 ]; then
    th=""; i=1; for t in "${TERMS[@]}"; do
      if tr '\n' '\0' < "$TMP/tree-text.txt" | xargs -0 -r grep -l -I -i -F -e "$t" 2>/dev/null | grep -q .; then th="$th T$i"; fi
      i=$((i + 1))
    done
    if [ -n "$th" ]; then
      f="$(tr '\n' '\0' < "$TMP/tree-text.txt" | xargs -0 -r grep -l -I -i -F -f "$TMP/terms-clean.txt" 2>/dev/null | head -1)"
      hit "personal term(s)${th} found in project text files: ${f#$ROOT/}"
    else ok "no personal term from the terms file ($TERMS_N terms) in $n_txt project text files"; fi
  fi
  # 7c. ELF binaries anywhere in the tree (e.g. ignored build outputs)
  if [ -s "$TMP/tree-elf.txt" ]; then
    i=0
    while IFS= read -r f; do
      i=$((i + 1)); [ "$i" -le 40 ] || { echo "     (more than 40 ELF files: remaining ones not individually listed)"; break; }
      scan_paths "elf:${f#$ROOT/}" "$f"
    done < "$TMP/tree-elf.txt"
  fi
  # 7d. UTF-16 text across the tree (all files, incl. binaries and images read as runs)
  ti_all="$(utf16_index "$ROOT")"
  if [ -s "$ti_all" ] && LC_ALL=C grep -q -i -E -- "$PAT_USER|$PAT_GEN_WIN|$PAT_GEN_POSIX|$PAT_BUILDER" "$ti_all"; then hit "UTF-16-encoded personal path in the project folder: $(grep -a -i -E -- "$PAT_USER|$PAT_GEN_WIN|$PAT_GEN_POSIX|$PAT_BUILDER" "$ti_all" | head -1 | cut -f1)"; else ok "no UTF-16-encoded personal path anywhere in the project folder"; fi
  if [ -s "$ti_all" ] && LC_ALL=C grep -q -E -- "$PAT_CRED_BIN" "$ti_all"; then hit "UTF-16-encoded credential-shaped literal in the project folder"; else ok "no UTF-16-encoded credential-shaped literal in the project folder"; fi
  if [ "$TERMS_N" -gt 0 ]; then t_u="$(terms_index_match "$ti_all")"; if [ -n "$t_u" ]; then hit "personal term(s) $t_u in UTF-16 text: $(terms_first_path "$ti_all")"; else ok "no personal term in UTF-16 text anywhere in the project folder"; fi; fi
fi

echo
echo "Secret scan: $CHECKS checks, $HITS hits"
[ "$HITS" -eq 0 ]
