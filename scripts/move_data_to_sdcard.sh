#!/usr/bin/env bash
# move_data_to_sdcard.sh — DRAFT, NOT RUN BY THE BUILD OR THE APP (manual, experimental procedure).
# External storage (microSD/USB) is NOT supported by the app for the chain database: this script
# has never been executed and is kept only as a starting point for a future, tested feature.
#
# Relocates the node's data dir (files/z0/data, about 46 GB in one test) onto the microSD card,
# into the app's own external files dir (/storage/<card-uuid>/Android/data/com.gabara.z0node/files/z0/data),
# and leaves a symlink at files/z0/data, so NodeService / z0d / z0-voter keep working unchanged.
# No root needed. The binaries stay on internal storage (external storage is not executable).
#
# Requirements:
#   * exFAT microSD card in the tablet (NOT FAT32: blocks.z0 is far larger than the 4 GB limit),
#     free space >= data size + 2 GB, use a high-endurance card (an unpruned node writes about
#     6–6.5 GB/day; exFAT has no hole punching, so Storage Saver cannot release space there);
#   * Z0 Node app v1.8+ on the tablet (writes run/volumes.txt on start);
#   * the 24 h / 72 h stability test is finished or paused (this stops the node);
#   * this script has NEVER been executed — it is the prepared, reviewed procedure.
#
#   bash scripts/move_data_to_sdcard.sh            # show the plan, change nothing
#   bash scripts/move_data_to_sdcard.sh --yes      # do the move, keep the internal copy
#   bash scripts/move_data_to_sdcard.sh --yes --delete-internal   # also delete the internal copy
#   bash scripts/move_data_to_sdcard.sh --revert --yes            # put the internal dir back
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export MSYS_NO_PATHCONV=1
ADB="${ADB:-}"; if [ -z "$ADB" ]; then if [ -x "$ROOT/tools/platform-tools/adb.exe" ]; then ADB="$ROOT/tools/platform-tools/adb.exe"; elif [ -x "$ROOT/tools/platform-tools/adb" ]; then ADB="$ROOT/tools/platform-tools/adb"; else ADB="$(command -v adb)"; fi; fi
PKG="com.gabara.z0node"
YES=0; DELETE_INTERNAL=0; REVERT=0
for a in "$@"; do
  case "$a" in
    --yes) YES=1 ;;
    --delete-internal) DELETE_INTERNAL=1 ;;
    --revert) REVERT=1 ;;
    *) echo "unknown option $a"; exit 1 ;;
  esac
done
r() { "$ADB" shell "run-as $PKG $1" 2>/dev/null | tr -d '\r'; }

plan() {
  echo "PLAN (needs --yes):"
  echo " 1. ask the app to stop z0d gracefully (run/ctl stop -> SIGTERM; the vote journal is untouched)"
  echo " 2. force-stop the app (dashboard stops)"
  echo " 3. find the microSD app dir from files/z0/run/volumes.txt (a path not under /storage/emulated/)"
  echo " 4. check free space on the card >= data dir size + 2 GB"
  echo " 5. tar-copy files/z0/data -> <card>/z0/data inside the app uid (permissions preserved)"
  echo " 6. verify sizes, file count and voter.key/votes hashes"
  echo " 7. mv files/z0/data files/z0/data.internalsave ; ln -s <card>/z0/data files/z0/data"
  echo " 8. write run/sdcard.enabled, start the app, wait for healthy (RPC, voter), report"
  if [ $DELETE_INTERNAL = 1 ]; then echo " 9. delete files/z0/data.internalsave (frees the internal copy)"; else echo " 9. keep files/z0/data.internalsave (delete later with --delete-internal after checking)"; fi
  echo "Revert: bash scripts/move_data_to_sdcard.sh --revert --yes"
}

if [ $YES = 0 ]; then plan; exit 0; fi

dev_check() {
  local s; s=$("$ADB" get-state 2>/dev/null | tr -d '\r')
  [ "$s" = "device" ] || { echo "no adb device"; exit 1; }
  "$ADB" shell pm path "$PKG" >/dev/null 2>&1 || { echo "$PKG not installed"; exit 1; }
}
dev_check

if [ $REVERT = 1 ]; then
  echo "== revert: stop app, restore internal data dir"
  r "sh -c 'echo stop > files/z0/run/ctl'" >/dev/null
  sleep 4
  "$ADB" shell am force-stop "$PKG"
  sleep 2
  r "sh -c 'test -L files/z0/data && rm files/z0/data && mv files/z0/data.internalsave files/z0/data && rm -f files/z0/run/sdcard.enabled'"
  "$ADB" shell am start -n "$PKG/.MainActivity" >/dev/null
  echo "reverted (start app, check manager.state). The copy on the card was left in place; delete it manually if wanted."
  exit 0
fi

echo "== 1. graceful stop of the node (ctl stop)"
r "sh -c 'echo stop > files/z0/run/ctl'"
for i in $(seq 1 30); do
  p=$("$ADB" shell pidof z0d 2>/dev/null | tr -d '\r\n')
  [ -z "$p" ] && break
  sleep 2
done
p=$("$ADB" shell pidof z0d 2>/dev/null | tr -d '\r\n')
[ -z "$p" ] || { echo "z0d still running (pid $p) — aborting, nothing changed"; exit 1; }
echo "   z0d stopped"
echo "== 2. force-stop the app"
"$ADB" shell am force-stop "$PKG"
sleep 2

echo "== 3. locate the microSD app dir"
VOLS=$(r "cat files/z0/run/volumes.txt")
echo "$VOLS" | sed 's/^/   volume: /'
SD=$(echo "$VOLS" | grep -v '^/storage/emulated/' | head -1)
[ -n "$SD" ] || { echo "no microSD volume visible to the app (card not inserted/formatted, or app < v1.8) — aborting, nothing changed"; exit 1; }
DST="$SD/z0/data"
echo "   card dir: $DST"

DATA_MB=$(r "du -sm files/z0/data" | awk '{print $1}')
CARD_KB=$(r "df -k '$SD'" | awk 'NR==2{print $4}')
CARD_GB=$(( ${CARD_KB:-0} / 1048576 ))
echo "   data dir: ${DATA_MB} MB   card free: ${CARD_GB} GB"
[ -n "$DATA_MB" ] && [ "$CARD_KB" -gt $(( DATA_MB * 1024 + 2 * 1048576 )) ] || { echo "not enough free space on the card — aborting, nothing changed"; exit 1; }

echo "== 4. copy data to the card (tar stream, in-device; this can take a long time)"
r "sh -c 'mkdir -p \"$DST\" && cd files/z0 && tar -cf - data | tar -xpf - -C \"$SD/z0\"'" || { echo "copy failed — aborting; internal data untouched"; exit 1; }

echo "== 5. verify"
S1=$(r "du -sk files/z0/data" | awk '{print $1}')
S2=$(r "du -sk '$DST'" | awk '{print $1}')
K1=$(r "sha256sum files/z0/data/voter/voter.key" | awk '{print $1}')
K2=$(r "sha256sum '$DST/voter/voter.key'" | awk '{print $1}')
J1=$(r "sha256sum files/z0/data/voter/votes" | awk '{print $1}')
J2=$(r "sha256sum '$DST/voter/votes'" | awk '{print $1}')
echo "   size internal=$S1 KB card=$S2 KB ; voter.key match=$([ "$K1" = "$K2" ] && echo yes || echo NO) ; votes match=$([ "$J1" = "$J2" ] && echo yes || echo NO)"
if [ "$K1" != "$K2" ] || [ "$J1" != "$J2" ] || [ -z "$S2" ] || [ $(( S2 * 100 / (S1>0?S1:1) )) -lt 99 ]; then
  echo "VERIFY FAILED — leaving the internal data dir in place; the partial copy on the card can be deleted"; exit 1
fi

echo "== 6. swap: internal data -> data.internalsave, symlink data -> card"
r "sh -c 'mv files/z0/data files/z0/data.internalsave && ln -s \"$DST\" files/z0/data && echo \"$DST\" > files/z0/run/sdcard.enabled'"
r "ls -la files/z0/data"

echo "== 7. start the app and wait for the node"
"$ADB" shell am start -n "$PKG/.MainActivity" >/dev/null
sleep 50
STATE=$("$ADB" shell "run-as $PKG cat files/z0/run/manager.state" 2>/dev/null | tr -d '\r')
echo "   manager.state: $STATE"

if [ $DELETE_INTERNAL = 1 ]; then
  echo "== 8. deleting the internal copy files/z0/data.internalsave"
  r "sh -c 'rm -rf files/z0/data.internalsave'"
fi
echo "done. Check the dashboard / manager.state; revert with --revert --yes"
