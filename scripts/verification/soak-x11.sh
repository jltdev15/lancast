#!/usr/bin/env bash
# One owner for the isolated X server and its real capture/viewer processes.
set -euo pipefail
cd "$(dirname "$0")/../.."
source scripts/env.sh
display="${LANCAST_TEST_DISPLAY:-:95}"
number="${display#:}"
if [ -e "/tmp/.X11-unix/X$number" ]; then
  echo 'Choose an unused LANCAST_TEST_DISPLAY; existing displays are preserved.' >&2
  exit 1
fi
Xvfb "$display" -screen 0 1280x800x24 -nolisten tcp -noreset -ac > .build/soak-xvfb.log 2>&1 &
xserver=$!
trap 'kill "$xserver" 2>/dev/null || true; wait "$xserver" 2>/dev/null || true' EXIT
for attempt in $(seq 1 100); do
  if DISPLAY="$display" xdpyinfo >/dev/null 2>&1; then break; fi
  kill -0 "$xserver"
  sleep .1
done
export DISPLAY="$display"
export LANCAST_PROBE_BINARY="${LANCAST_PROBE_BINARY:-$PWD/target/release/examples/media_probe}"
python3 scripts/run-media-probe.py "${1:-1800}" "${2:-2}"
