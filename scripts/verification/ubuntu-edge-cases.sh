#!/usr/bin/env bash
# Run under: unshare --user --map-root-user --net --mount --pid --fork bash THIS EXE OUT
# This creates only namespace-local interfaces/firewall rules, never host ones.
set -euo pipefail
cd "$(dirname "$0")/../.."
binary="$(realpath "${1:?desktop test executable}")"
out="$(realpath -m "${2:-.build/ubuntu-edge-cases}")"
test "$(readlink /proc/self/ns/net)" != "$(readlink /proc/1/ns/net)" || {
  echo 'Refusing host network namespace; use the documented unshare command.' >&2; exit 1;
}
export LANCAST_PRIVATE_NET_NS="$(readlink /proc/self/ns/net)"
export LANCAST_HOST_NET_NS="$(readlink /proc/1/ns/net)"
mount --make-rprivate /
mkdir -p "$out"
source scripts/env.sh
# Inherited host sysfs supplies the physical-device marker. The actual interface
# below is an isolated veth, explicitly a test topology, not physical LAN proof.
physical="${LANCAST_TEST_INTERFACE:-}"
if [ -z "$physical" ]; then
  for marker in /sys/class/net/*/device; do
    if [ -e "$marker" ]; then physical="$(basename "$(dirname "$marker")")"; break; fi
  done
fi
test -e "/sys/class/net/$physical/device"
ip link add "$physical" type veth peer name lancast-peer
ip address add 10.77.0.1/24 dev "$physical"
ip link set "$physical" up
ip link set lancast-peer up
ip link set lo up
nft add table inet lancast_test
nft add chain inet lancast_test output '{ type filter hook output priority 0; policy accept; }'
ip -json address > "$out/addresses.json"
ip -json route > "$out/routes.json"
ip -json -6 route > "$out/routes-ipv6.json"
export DISPLAY="${LANCAST_TEST_DISPLAY:-:98}"
test ! -e "/tmp/.X11-unix/X${DISPLAY#:}"
Xvfb "$DISPLAY" -screen 0 "${LANCAST_TEST_SCREEN:-1280x800x24}" -nolisten tcp -noreset -ac > "$out/xvfb.log" 2>&1 &
xserver=$!
trap 'kill "$xserver" 2>/dev/null || true; wait "$xserver" 2>/dev/null || true' EXIT
for attempt in $(seq 1 100); do
  if xdpyinfo >/dev/null 2>&1; then break; fi
  kill -0 "$xserver"; sleep .1
done
unset WAYLAND_DISPLAY
export XDG_SESSION_TYPE=x11
export DBUS_SESSION_BUS_ADDRESS="unix:path=$out/no-desktop-bus"
export GST_REGISTRY="$out/gst-registry.bin" LANCAST_ISOLATED_TEST=1
strace -f -e trace=connect,sendto,sendmsg -o "$out/workflow.trace" \
  "$binary" --ignored --exact backend::live_tests::offline_service_pairing_discovery_join_share_and_export --nocapture > "$out/workflow.log" 2>&1
# No service directories: tests must not activate unrelated desktop helpers.
cat > "$out/private-dbus.conf" <<'XML'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow own="*"/>
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
  </policy>
</busconfig>
XML
dbus-run-session --config-file="$out/private-dbus.conf" -- strace -f -e trace=connect,sendto,sendmsg -o "$out/edge-cases.trace" \
  "$binary" --ignored "${LANCAST_TEST_FILTER:-backend::ubuntu_tests::}" --skip physical_wayland_denial_and_source_close --skip backend::ubuntu_tests::physical:: --test-threads=1 --nocapture > "$out/edge-cases.log" 2>&1
nft list ruleset > "$out/final-firewall.txt"
printf 'Ubuntu isolated offline workflow and edge cases passed. Evidence: %s\n' "$out"
