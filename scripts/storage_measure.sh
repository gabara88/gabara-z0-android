#!/usr/bin/env bash
# storage_measure.sh [label] [--keep-adb]
#
# One measurement point for the storage-growth series. A brief READ-ONLY ADB session: it reads
# file sizes (apparent bytes) and allocated blocks (stat %s / %b*512), du -k of the data dir
# parts, df /data, manager.state, the z0d process I/O counters (/proc/<pid>/io) and the
# soak.jsonl counters. It does not touch the node or the soak. The row is appended to
# logs/storage-series.csv and compared with the previous row (rate MB/min, GiB/day).
# By default the ADB server is killed again at the end so the PC stays disconnected.
#
#   bash scripts/storage_measure.sh t0
#   bash scripts/storage_measure.sh t1h            # +1 h   (2026-12-28 19:09)
#   bash scripts/storage_measure.sh t6h            # +6 h   (2026-12-29 00:09)
#   bash scripts/storage_measure.sh t12h           # +12 h  (2026-12-29 06:09)
#   bash scripts/storage_measure.sh t24h           # +24 h  (2026-12-29 18:09)
set -uo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export MSYS_NO_PATHCONV=1
ADB="${ADB:-}"; if [ -z "$ADB" ]; then if [ -x "$ROOT/tools/platform-tools/adb.exe" ]; then ADB="$ROOT/tools/platform-tools/adb.exe"; elif [ -x "$ROOT/tools/platform-tools/adb" ]; then ADB="$ROOT/tools/platform-tools/adb"; else ADB="$(command -v adb)"; fi; fi
PKG="com.gabara.z0node"
LABEL="${1:-t$(date +%H%M)}"; KEEP=0; [ "${2:-}" = "--keep-adb" ] && KEEP=1
SERIES="$ROOT/logs/storage-series.csv"
RAW="$ROOT/logs/storage-measure-$LABEL-raw.txt"
DEVS="$ROOT/logs/.z0_measure.sh"

cat > "$DEVS" <<'EOF'
echo "EPOCH $(date +%s)"
echo "DATE $(date '+%Y-%m-%d %H:%M:%S')"
for f in data/blocks.z0 data/blocks.z0.statements data/checkpoint.z0 data/blocks.z0.prune; do
  set -- $(stat -c "%s %b" "files/z0/$f" 2>/dev/null)
  echo "STAT $f ${1:-0} ${2:-0}"
done
for d in data data/witness data/archive data/verifier-cache data/payment-suites data/stake-suites data/epoch-roots logs bin; do
  echo "DU $d $(du -k -s files/z0/$d 2>/dev/null | cut -f1)"
done
echo "STATE $(cat files/z0/run/manager.state 2>/dev/null)"
ZP=$(pidof z0d 2>/dev/null | awk '{print $1}')
echo "ZPID $ZP"
if [ -n "$ZP" ] && [ -r "/proc/$ZP/io" ]; then grep -E "^(rchar|wchar|read_bytes|write_bytes):" "/proc/$ZP/io" | tr '\n' ' ' | sed 's/^/IO /'; echo; fi
echo "SOAKLINES $(wc -l < files/z0/logs/soak.jsonl 2>/dev/null)"
echo "SOAKLAST $(tail -1 files/z0/logs/soak.jsonl 2>/dev/null | grep -o '"now":[0-9]*' | head -1)"
EOF

"$ADB" start-server >/dev/null 2>&1
ST=$("$ADB" get-state 2>/dev/null | tr -d '\r')
if [ "$ST" != "device" ]; then
  echo "adb state='$ST' — if it says unauthorized, tap Allow on the tablet; nothing recorded"
  [ $KEEP = 0 ] && "$ADB" kill-server >/dev/null 2>&1
  exit 1
fi
"$ADB" push "$(cygpath -m "$DEVS")" /data/local/tmp/z0_measure.sh >/dev/null 2>&1
{
  "$ADB" shell "run-as $PKG sh /data/local/tmp/z0_measure.sh"
  echo "DF $(  "$ADB" shell 'df -k /data | tail -1' )"
  echo "UPTIME $( "$ADB" shell 'cut -d" " -f1 /proc/uptime' )"
  echo "WAKE $( "$ADB" shell 'dumpsys power | grep -m1 mWakefulness=' | tr -d ' \r' )"
} 2>&1 | tr -d '\r' | tee "$RAW" >/dev/null
[ $KEEP = 0 ] && "$ADB" kill-server >/dev/null 2>&1

field() { awk -v k="$1" '$1==k {print $2; exit}' "$RAW"; }
stat_size() { awk -v k="$1" '$1=="STAT" && $2==k {print $3; exit}' "$RAW"; }
stat_blocks() { awk -v k="$1" '$1=="STAT" && $2==k {print $4; exit}' "$RAW"; }
du_kb() { awk -v k="$1" '$1=="DU" && $2==k {print $3; exit}' "$RAW"; }
io_field() { awk -v k="$1" '/^IO / {for(i=2;i<=NF;i++) if($i==k":") {print $(i+1); exit}}' "$RAW"; }

EPOCH=$(field EPOCH); DATE_S=$(awk '$1=="DATE"{ $1=""; sub(/^ /,""); print; exit}' "$RAW")
STATETXT=$(awk '$1=="STATE"{ $1=""; sub(/^ /,""); print; exit}' "$RAW")
height=$(printf '%s' "$STATETXT" | grep -o '"height":[0-9-]*' | head -1 | cut -d: -f2)
rpcok=$(printf '%s' "$STATETXT" | grep -o '"rpc_ok":[a-z]*' | head -1 | cut -d: -f2)
statedatamb=$(printf '%s' "$STATETXT" | grep -o '"data_mb":[0-9]*' | head -1 | cut -d: -f2)
statefreemb=$(printf '%s' "$STATETXT" | grep -o '"free_mb":[0-9]*' | head -1 | cut -d: -f2)
B=$(stat_size data/blocks.z0); BA=$(( $(stat_blocks data/blocks.z0) * 512 ))
S=$(stat_size data/blocks.z0.statements); SA=$(( $(stat_blocks data/blocks.z0.statements) * 512 ))
C=$(stat_size data/checkpoint.z0); CA=$(( $(stat_blocks data/checkpoint.z0) * 512 ))
P=$(stat_size data/blocks.z0.prune)
DUD=$(du_kb data); WIT=$(du_kb data/witness); ARC=$(du_kb data/archive); VC=$(du_kb data/verifier-cache); LOGD=$(du_kb logs); BIN=$(du_kb bin)
DFL=$(awk '$1=="DF"{print; exit}' "$RAW")
DF_AVAIL=$(printf '%s' "$DFL" | awk '{print $5}'); DF_USED=$(printf '%s' "$DFL" | awk '{print $4}')
WBYTES=$(io_field write_bytes); WCHAR=$(io_field wchar); RBYTES=$(io_field read_bytes); RCHAR=$(io_field rchar)
SLINES=$(field SOAKLINES); SLAST=$(field SOAKLAST | cut -d: -f2); WAKE=$(field WAKE); UP=$(field UPTIME); ZPID=$(field ZPID)

if [ ! -f "$SERIES" ]; then
  echo "label,epoch,date,height,rpc_ok,blocks_size,blocks_alloc,statements_size,statements_alloc,checkpoint_size,checkpoint_alloc,prune_size,data_du_kb,witness_du_kb,archive_du_kb,verifiercache_du_kb,logs_du_kb,bin_du_kb,df_avail_kb,df_used_kb,state_data_mb,state_free_mb,z0d_pid,z0d_write_bytes,z0d_wchar,z0d_read_bytes,z0d_rchar,soak_lines,soak_last_now,wake,uptime_s" > "$SERIES"
fi
echo "$LABEL,$EPOCH,$DATE_S,$height,$rpcok,$B,$BA,$S,$SA,$C,$CA,$P,$DUD,$WIT,$ARC,$VC,$LOGD,$BIN,$DF_AVAIL,$DF_USED,$statedatamb,$statefreemb,$ZPID,$WBYTES,$WCHAR,$RBYTES,$RCHAR,$SLINES,$SLAST,$WAKE,$UP" >> "$SERIES"

echo "== $LABEL $DATE_S (epoch $EPOCH) height=$height rpc_ok=$rpcok wake=$WAKE"
echo "   blocks.z0      apparent $(numfmt --to=iec --suffix=B $B 2>/dev/null || echo $B) ($B B)  allocated $BA B"
echo "   statements     apparent $S B  allocated $SA B"
echo "   checkpoint.z0  apparent $C B  allocated $CA B   prune journal $P B"
echo "   data dir du -k $DUD  (witness $WIT, archive $ARC, verifier-cache $VC KB)  logs $LOGD KB  bin $BIN KB"
echo "   df /data: used ${DF_USED} KB, avail ${DF_AVAIL} KB   state data_mb=$statedatamb free_mb=$statefreemb"
echo "   z0d pid=$ZPID io: write_bytes=$WBYTES wchar=$WCHAR read_bytes=$RBYTES rchar=$RCHAR"
echo "   soak.jsonl lines=$SLINES last now=$SLAST  uptime=${UP}s"
LINES=$(wc -l < "$SERIES")
if [ "$LINES" -ge 3 ]; then
  PREV=$(tail -2 "$SERIES" | head -1)
  P_EPOCH=$(echo "$PREV" | cut -d, -f2); P_B=$(echo "$PREV" | cut -d, -f6); P_S=$(echo "$PREV" | cut -d, -f8); P_C=$(echo "$PREV" | cut -d, -f10); P_DU=$(echo "$PREV" | cut -d, -f13); P_DF=$(echo "$PREV" | cut -d, -f19); P_H=$(echo "$PREV" | cut -d, -f4)
  DT=$(( EPOCH - P_EPOCH ))
  if [ "$DT" -gt 0 ] && [ -n "$P_H" ]; then
    DB=$(( B - P_B )); DS=$(( S - P_S )); DC=$(( C - P_C )); DDU=$(( DUD - P_DU )); DDF=$(( DF_AVAIL - P_DF )); DH=$(( height - P_H ))
    awk -v dt="$DT" -v db="$DB" -v ds="$DS" -v dc="$DC" -v ddu="$DDU" -v ddf="$DDF" -v dh="$DH" 'BEGIN{
      m=dt/60;
      printf "== delta vs previous row: %.1f min, %d blocks (%.2f blocks/min)\n", m, dh, dh/m;
      printf "   blocks.z0 %+d B = %+.2f MB (%.3f MB/min = %.2f GiB/day); statements %+d B (%.1f MB/day); checkpoint %+d B\n", db, db/1e6, db/1e6/m, db/m*1440/1073741824, ds, ds/m*1440/1e6, dc;
      printf "   data du %+d KB (%.3f MB/min); df avail %+d KB (%.3f MB/min); blocks: %.2f GB(dec)/day, %.2f GiB/day\n", ddu, ddu/1024/m, ddf, -ddf/1024/m, db/m*1440/1e9, db/m*1440/1073741824;
    }'
  fi
else
  echo "   (first row: no delta yet)"
fi
