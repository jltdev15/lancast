#!/usr/bin/env bash
# Caller must create private user/network/mount/PID namespaces.
set -euo pipefail
cd "$(dirname "$0")/../.."
binary="$(realpath "${1:?network stress test executable}")"
out="$(realpath -m "${2:?evidence directory}")"
test "$(readlink /proc/self/ns/net)" != "$(readlink /proc/1/ns/net)" || {
  echo 'Refusing the desktop network namespace.' >&2; exit 1;
}
mount --make-rprivate /
mkdir -p "$out"
physical=''
for marker in /sys/class/net/*/device; do
  if [ -e "$marker" ]; then physical="$(basename "$(dirname "$marker")")"; break; fi
done
test -n "$physical"
ip link add "$physical" type veth peer name lancast-peer
for last in $(seq 1 9); do ip address add "10.77.0.$last/24" dev "$physical"; done
ip link set "$physical" up
ip link set lancast-peer up
ip link set lo up
ip -json route > "$out/routes.json"
ip -json address > "$out/addresses.json"
export LANCAST_PROTOCOL_STRESS=1
export LANCAST_PRIVATE_NET_NS="$(readlink /proc/self/ns/net)"
export LANCAST_HOST_NET_NS="$(readlink /proc/1/ns/net)"
strace -f -e trace=connect,sendto,sendmsg,sendmmsg -o "$out/protocol.trace" \
  "$binary" --ignored --test-threads=1 --nocapture > "$out/tests.log" 2>&1
printf 'Isolated protocol stress suite passed.\n'
