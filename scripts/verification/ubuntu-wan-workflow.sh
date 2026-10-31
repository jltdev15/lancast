#!/usr/bin/env bash
# Read-only host network use; a fixture-owned TCP proxy simulates a disconnect.
set -euo pipefail
cd "$(dirname "$0")/../.."
binary="$(realpath "${1:?desktop test executable}")"
out="$(realpath -m "${2:-.build/ubuntu-wan-workflow}")"
mkdir -p "$out"
source scripts/env.sh
export DISPLAY="${LANCAST_TEST_DISPLAY:-:99}"
test ! -e "/tmp/.X11-unix/X${DISPLAY#:}"
Xvfb "$DISPLAY" -screen 0 1280x800x24 -nolisten tcp -noreset -ac > "$out/xvfb.log" 2>&1 &
xserver=$!
trap 'kill "$xserver" 2>/dev/null || true; wait "$xserver" 2>/dev/null || true' EXIT
for attempt in $(seq 1 100); do
  if xdpyinfo >/dev/null 2>&1; then break; fi
  kill -0 "$xserver"; sleep .1
done
unset WAYLAND_DISPLAY
export XDG_SESSION_TYPE=x11
export DBUS_SESSION_BUS_ADDRESS="unix:path=$out/no-desktop-bus"
export GST_REGISTRY="$out/gst-registry.bin" LANCAST_WAN_TRACE=1
ip -json route > "$out/routes.json"
strace -f -e trace=connect,sendto,sendmsg -o "$out/workflow.trace" \
  "$binary" --ignored --exact backend::ubuntu_tests::service_workflow_with_transport_reconnect_and_export --nocapture > "$out/workflow.log" 2>&1
printf 'Ubuntu WAN-present service/reconnect workflow passed. Evidence: %s\n' "$out"
