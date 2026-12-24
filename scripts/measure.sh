#!/bin/bash
# What a running docview really uses, its web processes included.
# Usage: scripts/measure.sh [pid]
pid=${1:-$(pgrep -x docview | head -1)}
[ -z "$pid" ] && { echo "docview is not running"; exit 1; }
tree() { echo "$1"; for c in $(pgrep -P "$1"); do tree "$c"; done; }
pids=$(tree "$pid")
for p in $pids; do cat "/proc/$p/smaps_rollup" 2>/dev/null; done |
  awk '/^Pss:/{p+=$2} /^Rss:/{r+=$2} END{printf "PSS   %7.1f MB\nRSS   %7.1f MB\n", p/1024, r/1024}'
# Graphics memory is not part of PSS. One DRM client can be open under several descriptors.
for p in $pids; do cat /proc/"$p"/fdinfo/* 2>/dev/null; done |
  awk '/^drm-pdev/{d=$2} /^drm-client-id/{id=d $2} /^drm-(resident|total)-(system|stolen|vram|gtt)/{k=$1; v=$2; if($3=="KiB")v/=1024; if($3=="MiB")v+=0; if($3=="")v/=1048576; if(k~/resident/)m[id k]=v} END{for(k in m)s+=m[k]; printf "GPU   %7.1f MB\n", s}'
for p in $pids; do cat "/proc/$p/stat" 2>/dev/null; done | awk '{s+=$14+$15; t+=$20} END{printf "CPU   %7.2f s\nTHR   %7d\n", s/100, t}'
