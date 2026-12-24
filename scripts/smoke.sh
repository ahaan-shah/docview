#!/bin/bash
# Starts the release build without a display server, opens files, clicks through the interface and
# fails on any error Qt or QML reports. Used by CI, where docview runs on the oldest Qt it supports.
# Usage: scripts/smoke.sh file...
here=$(cd "$(dirname "$0")/.." && pwd)
home=$(mktemp -d); trap 'rm -rf "$home"' EXIT
export XDG_CONFIG_HOME=$home/c XDG_STATE_HOME=$home/s XDG_DATA_HOME=$home/d XDG_CACHE_HOME=$home/k
mkdir -p "$home/c/docview"; printf '[app]\ngpu = false\n' > "$home/c/docview/config.toml"
export QT_QPA_PLATFORM=offscreen DOCVIEW_DEBUG=1 DOCVIEW_SIZE=900x700
export DOCVIEW_RUN="palette;sleep:100;type:sett;key:Return;sleep:200;escape;sleep:100;sidebar;sleep:200;next-page;find;type:paper;sleep:300;escape;menu;sleep:100;escape;settings;sleep:100;escape;shortcuts;sleep:100;escape;palette;sleep:100;escape;properties;sleep:100;escape;goto-page;type:3;key:Return;night;dual;sleep:400;close"
bad=0
for f in "" "$@"; do
  timeout 30 "$here/target/release/docview" ${f:+"$f"} > "$home/log" 2>&1; code=$?
  if [ $code != 0 ] || ! grep -q "run close" "$home/log" || grep -E "qrc:/|QQml|not installed|panicked" "$home/log"; then
    echo "FAILED (exit $code): ${f:-start screen}"; tail -20 "$home/log"; bad=1
  else
    echo "ok: ${f:-start screen}"
  fi
done
exit $bad
