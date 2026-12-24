#!/bin/bash
# Screenshot of the release build on the hidden workspace 9: never touches your screen or focus.
# Usage: scripts/shot.sh out.png [file] ['cmd;cmd'] [WxH] [seconds]
# Commands are docview's own plus fake input (see `script` in cpp/shell.cpp). The log goes to
# out.png.log. KEEP=1 leaves the window open. Settings and state live in a scratch directory.
here=$(cd "$(dirname "$0")/.." && pwd)
out=$(realpath -m "$1"); file=${2:+$(realpath "$2")}; cmds=$3; size=${4:-1100x740}; wait=${5:-3}
home=${DOCVIEW_TEST_HOME:-$(mktemp -d)}
[ -n "$DOCVIEW_TEST_HOME" ] || trap 'rm -rf "$home"' EXIT
run=$(mktemp)
cat > "$run" <<EOF
#!/bin/bash
export XDG_CONFIG_HOME='$home/config' XDG_STATE_HOME='$home/state' XDG_DATA_HOME='$home/data'
export DOCVIEW_SIZE='$size' DOCVIEW_DEBUG=1 DOCVIEW_RUN='$cmds' $DOCVIEW_ENV
rm -f '$run'
exec '$here/target/release/docview' ${file:+"'$file'"} > '$out.log' 2>&1
EOF
chmod +x "$run"
hyprctl eval "hl.exec_cmd(\"$run\", { workspace = \"9 silent\", render_unfocused = true, float = true, size = \"${size/x/ }\" })" >/dev/null
sleep "$wait"
id=$(hyprctl clients -j | jq -r '[.[]|select(.class=="dev.docview.app" and .workspace.id==9)][0].stableId // empty')
[ -n "$id" ] && grim -T "$id" "$out" || echo "no window; see $out.log" >&2
[ -n "$KEEP" ] || pkill -f "^$here/target/release/docview"
