#!/usr/bin/env bash
# Run inside unshare -Urnmpf. Never run directly as host root.
set -euo pipefail
root="$(realpath "${1:?clean Ubuntu Base root}")"
bundle="$(realpath "${2:?offline bundle directory}")"
previous="${3:-}"
profile="${4:-}"
if [ "$(readlink /proc/self/ns/net)" = "$(readlink /proc/1/ns/net)" ]; then
  echo 'Start a separate network/PID/mount namespace for this test.' >&2; exit 1
fi
test -z "$(ip route show)" || { echo 'Offline install test requires an empty routing table.' >&2; exit 1; }
ip -brief address
ip route show
mount --make-rprivate /
mkdir -p "$root"/{proc,dev,run,mnt/lancast-offline}
mount -t proc proc "$root/proc"
for node in null zero random urandom; do touch "$root/dev/$node"; mount --bind "/dev/$node" "$root/dev/$node"; done
mkdir -p "$root/dev/pts"
mount -t devpts devpts "$root/dev/pts" -o newinstance,ptmxmode=0666
ln -sfn pts/ptmx "$root/dev/ptmx"
mount -t tmpfs tmpfs "$root/run"
mount --bind "$bundle" "$root/mnt/lancast-offline"
printf '#!/bin/sh\nexit 101\n' > "$root/usr/sbin/policy-rc.d"
chmod 755 "$root/usr/sbin/policy-rc.d"
export DEBIAN_FRONTEND=noninteractive LC_ALL=C TZ=Etc/UTC
if [ -n "$profile" ]; then
  data="$root/home/lancast-test/.local/share/lancast"
  mkdir -p "$(dirname "$data")"
  cp -a "$(realpath "$profile")" "$data"
  chown -R 1000:1000 "$root/home/lancast-test"
  chroot "$root" /bin/bash -c 'cd /home/lancast-test/.local/share/lancast; find . -type f -print0 | sort -z | xargs -0 sha256sum' > "$root/mnt/profile-before.sha256"
fi
check_profile() {
  if [ -n "$profile" ]; then
    chroot "$root" /bin/bash -c 'cd /home/lancast-test/.local/share/lancast; sha256sum --check --quiet /mnt/profile-before.sha256'
    test "$(stat -c %a "$data")" = 700
    test "$(stat -c %a "$data/lancast.sqlite3")" = 600
  fi
}
if [ -n "$previous" ]; then
  mkdir -p "$root/mnt/lancast-previous"
  mount --bind "$(realpath "$previous")" "$root/mnt/lancast-previous"
  chroot "$root" /bin/bash /mnt/lancast-previous/install.sh host
  chroot "$root" /usr/bin/lancast --version
  check_profile
fi
chroot "$root" /bin/bash /mnt/lancast-offline/install.sh host
chroot "$root" /usr/bin/lancast --version
chroot "$root" /usr/bin/lancast --diagnose
chroot "$root" dpkg --audit
check_profile
# Confirm offline reinstallation works, then explicitly test switching profiles.
expected_app_hash="$(chroot "$root" sha256sum /usr/bin/lancast)"
chroot "$root" rm /usr/bin/lancast
chroot "$root" /bin/bash /mnt/lancast-offline/install.sh host
test "$(chroot "$root" sha256sum /usr/bin/lancast)" = "$expected_app_hash"
check_profile
chroot "$root" dpkg --remove lancast
chroot "$root" /bin/bash /mnt/lancast-offline/install.sh viewer
chroot "$root" /usr/bin/lancast --version
chroot "$root" /usr/bin/lancast --diagnose
chroot "$root" dpkg --audit
check_profile
chroot "$root" dpkg --purge lancast-viewer
test ! -e "$root/usr/bin/lancast"
check_profile
printf '\nOFFLINE ROOT TEST PASSED: host, missing-binary repair reinstall, explicit viewer profile switch, purge; supplied profile retained byte-for-byte with private modes. Optional previous-version upgrade checked when supplied. Network namespace had no usable LAN interface/routes.\n'
