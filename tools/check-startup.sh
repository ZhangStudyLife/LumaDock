#!/bin/bash
# No synthetic input. The normal update handshake is sent after React mounts the Dock.
set -eu
export HOME=$(mktemp -d)
export LUMA_RENDER_CHECK="$HOME" XDG_CONFIG_HOME="$HOME/.config" XDG_RUNTIME_DIR="$HOME"
mkdir "$HOME/.luma-update-ci"
xvfb-run -a -s '-screen 0 1920x1080x24 -nolisten tcp' dbus-run-session -- bash -eu <<'SESSION'
openbox >"$HOME/openbox.log" 2>&1 &
wm=$!
picom --backend xrender --config /dev/null >"$HOME/picom.log" 2>&1 &
compositor=$!
sleep 2
flag="$HOME/.luma-update-ci/started"
lumadock --updated "$flag" >"$HOME/launch.log" 2>&1 &
dock=$!
trap 'kill "$dock" "$wm" "$compositor" 2>/dev/null || true' EXIT
for n in {1..45}; do
  if [ -s "$flag" ] && [ -s "$HOME/dock" ] && [ -s "$HOME/finder" ]; then break; fi
  kill -0 "$dock" 2>/dev/null || break
  sleep 1
done
tail -n 20 "$HOME/launch.log"
if [ -f "$XDG_CONFIG_HOME/luma-dock/errors.log" ]; then tail -n 10 "$XDG_CONFIG_HOME/luma-dock/errors.log"; fi
test "$(cat "$flag")" = "$LUMA_VERSION"
for view in dock finder; do
  test -s "$HOME/$view"
  echo "$view renderer $(cat "$HOME/$view")"
done
kill -0 "$dock"
SESSION
