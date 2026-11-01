#!/usr/bin/env bash
# Run only in a new user/mount namespace; never fills the desktop's filesystem.
set -euo pipefail
cd "$(dirname "$0")/../.."
binary="$(realpath "${1:?storage test executable}")"
out="$(realpath -m "${2:?evidence directory}")"
test "$(readlink /proc/self/ns/mnt)" != "${LANCAST_ORIGINAL_MOUNT_NS:?record the caller mount namespace}"
mount --make-rprivate /
mkdir -p "$out/bounded-volume"
test -z "$(ls -A "$out/bounded-volume")"
mount -t tmpfs -o size=8M,mode=700 tmpfs "$out/bounded-volume"
trap 'umount -R "$out/bounded-volume"' EXIT
export LANCAST_STORAGE_TMPFS="$out/bounded-volume"
"$binary" --ignored kernel_failure_tests:: --test-threads=1 --nocapture
