#!/usr/bin/env bash
# Own the display and both installed-app processes for the entire GUI walkthrough.
set -euo pipefail
cd "$(dirname "$0")/../.."
out="$PWD/.build/gui-walkthrough"
mkdir -p "$out"
test ! -e /tmp/.X11-unix/X96
source scripts/env.sh
Xvfb :96 -screen 0 1440x1000x24 -nolisten tcp -noreset -ac > "$out/xvfb.log" 2>&1 &
xserver=$!
printf '%s\n' "$xserver" > "$out/xvfb-wrapper.pid"
cleanup() {
  kill "${host:-}" "${viewer:-}" "$xserver" 2>/dev/null || true
  wait "${host:-}" "${viewer:-}" "$xserver" 2>/dev/null || true
}
trap cleanup EXIT
trap 'printf "GUI owner received TERM\n"; exit 143' TERM
trap 'printf "GUI owner received INT\n"; exit 130' INT
for attempt in $(seq 1 100); do
  if DISPLAY=:96 xdpyinfo >/dev/null 2>&1; then break; fi
  kill -0 "$xserver"; sleep .1
done
for role in host viewer; do
  env -u WAYLAND_DISPLAY -u LD_LIBRARY_PATH -u GST_PLUGIN_PATH -u GST_PLUGIN_SYSTEM_PATH -u GST_REGISTRY \
    DISPLAY=:96 XDG_SESSION_TYPE="${LANCAST_GUI_CAPTURE_SESSION:-x11}" COMPUTERNAME=GUI-Test-Computer /usr/bin/lancast --data-dir "$out/$role-profile" > "$out/$role.log" 2>&1 &
  process=$!
  printf -v "$role" '%s' "$process"
  printf '%s\n' "$process" > "$out/$role.pid"
done
printf 'GUI session ready. Display :96; host %s; viewer %s.\n' "$host" "$viewer"
while kill -0 "$xserver" 2>/dev/null; do
  printf 'GUI session alive %s\n' "$(date -u +%H:%M:%S)"
  sleep 15
done
wait "$xserver"
