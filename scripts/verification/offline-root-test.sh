#!/usr/bin/env bash
# Run inside unshare -Urnmpf. Never run directly as host root.
set -euo pipefail
root="$(realpath "${1:?clean Ubuntu Base root}")"
bundle="$(realpath "${2:?offline bundle directory}")"
if [ "$(readlink /proc/self/ns/net)" = "$(readlink /proc/1/ns/net)" ]; then
  echo 'Start a separate network/PID/mount namespace for this test.' >&2; exit 1
fi
mount --make-rprivate /
mkdir -p "$root"/{proc,dev,run,mnt/lancast-offline}
mount -t proc proc "$root/proc"
for node in null zero random urandom; do touch "$root/dev/$node"; mount --bind "/dev/$node" "$root/dev/$node"; done
mkdir -p "$root/dev/pts"
mount -t devpts devpts "$root/dev/pts" -o newinstance,ptmxmode=0666
ln -s pts/ptmx "$root/dev/ptmx"
mount -t tmpfs tmpfs "$root/run"
mount --bind "$bundle" "$root/mnt/lancast-offline"
printf '#!/bin/sh\nexit 101\n' > "$root/usr/sbin/policy-rc.d"
chmod 755 "$root/usr/sbin/policy-rc.d"
export DEBIAN_FRONTEND=noninteractive LC_ALL=C TZ=Etc/UTC
chroot "$root" /bin/bash /mnt/lancast-offline/install.sh host
chroot "$root" /usr/bin/lancast --version
chroot "$root" /usr/bin/lancast --diagnose
chroot "$root" dpkg --audit
# Confirm offline reinstallation works, then explicitly test switching profiles.
expected_app_hash="$(chroot "$root" sha256sum /usr/bin/lancast)"
chroot "$root" rm /usr/bin/lancast
chroot "$root" /bin/bash /mnt/lancast-offline/install.sh host
test "$(chroot "$root" sha256sum /usr/bin/lancast)" = "$expected_app_hash"
chroot "$root" dpkg --remove lancast
chroot "$root" /bin/bash /mnt/lancast-offline/install.sh viewer
chroot "$root" /usr/bin/lancast --version
chroot "$root" /usr/bin/lancast --diagnose
chroot "$root" dpkg --audit
printf '\nOFFLINE ROOT TEST PASSED: host, missing-binary repair reinstall, explicit viewer profile switch; network namespace had no interfaces/routes.\n'
