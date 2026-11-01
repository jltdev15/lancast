#!/usr/bin/env bash
# Own all test GUI processes; optional network isolation is created by the caller.
set -euo pipefail
cd "$(dirname "$0")/../.."
mode="${1:?absent or route-present}"
tag="${2:-}"
case "$tag" in ""|final) ;; *) exit 2;; esac
out="$PWD/.build/gui-walkthrough/hardening027-$mode${tag:+-$tag}"
mkdir -p "$out"
test ! -e "$out/ready"
if [ "$mode" = absent ]; then
  test "$(readlink /proc/self/ns/net)" != "${LANCAST_ORIGINAL_NET_NS:?record original network namespace}"
  mount --make-rprivate /
  physical=''
  for marker in /sys/class/net/*/device; do
    if [ -e "$marker" ]; then physical="$(basename "$(dirname "$marker")")"; break; fi
  done
  test -n "$physical"
  ip link add "$physical" type veth peer name lancast-peer
  ip addr add 10.77.0.1/24 dev "$physical"
  ip link set "$physical" up
  ip link set lancast-peer up
  ip link set lo up
elif [ "$mode" != route-present ]; then exit 2; fi
ip -json route > "$out/routes.json"
ip -json address > "$out/addresses.json"
export DISPLAY=:95
unset WAYLAND_DISPLAY LD_LIBRARY_PATH GST_PLUGIN_PATH GST_PLUGIN_SYSTEM_PATH GST_REGISTRY
export XDG_SESSION_TYPE=x11 COMPUTERNAME=GUI-Audit-Computer
export XDG_CACHE_HOME="$out/cache"
export DBUS_SESSION_BUS_ADDRESS="unix:path=$out/no-desktop-bus"
test ! -e /tmp/.X11-unix/X95
env LD_LIBRARY_PATH="$PWD/.build/sysroot/usr/lib/x86_64-linux-gnu" "$PWD/.build/sysroot/usr/bin/Xvfb" "$DISPLAY" -screen 0 2300x1000x24 -nolisten tcp -noreset -ac > "$out/xvfb.log" 2>&1 &
xserver=$!
printf '%s\n' "$xserver" > .build/gui-walkthrough/xvfb-wrapper.pid
cleanup() {
  for file in "$out/host.pid" "$out/viewer.pid" "$out/source.pid" "$out/proxy.pid"; do
    if [ -e "$file" ]; then kill "$(cat "$file")" 2>/dev/null || true; fi
  done
  kill "$xserver" 2>/dev/null || true
  wait || true
}
trap cleanup EXIT
trap 'exit 143' TERM
for attempt in $(seq 1 100); do
  if xdpyinfo >/dev/null 2>&1; then break; fi
  kill -0 "$xserver"; sleep .1
done
launch() {
  role="$1"
  suffix="$2"
  strace -f -e trace=connect,sendto,sendmsg,sendmmsg -o "$out/$role$suffix.trace" \
    /usr/bin/lancast --data-dir "$out/$role-profile" > "$out/$role$suffix.log" 2>&1 &
  tracer=$!
  for attempt in $(seq 1 100); do
    child="$(pgrep -P "$tracer" -x lancast || true)"
    if [ -n "$child" ]; then printf '%s\n' "$child" > "$out/$role.pid"; return; fi
    kill -0 "$tracer"; sleep .1
  done
  return 1
}
LANCAST_SOURCE_X=1450 python3 scripts/verification/physical-source.py > "$out/source.log" 2>&1 &
printf '%s\n' "$!" > "$out/source.pid"
address="$(python3 -c 'import json,sys; print(next(r["prefsrc"] for r in json.load(open(sys.argv[1])) if r.get("dst")!="default" and "prefsrc" in r))' "$out/routes.json")"
python3 scripts/verification/gui-audit-proxy.py "$address" "$out" > "$out/proxy.log" 2>&1 &
printf '%s\n' "$!" > "$out/proxy.pid"
launch host ''
launch viewer ''
touch "$out/ready"
while [ ! -e "$out/stop" ]; do
  if [ -e "$out/restart-host" ]; then
    rm "$out/restart-host"
    launch host '-restarted'
    touch "$out/host-restarted"
  fi
  sleep .25
done
