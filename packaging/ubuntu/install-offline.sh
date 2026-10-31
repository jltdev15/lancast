#!/usr/bin/env bash
set -euo pipefail
bundle="$(cd "$(dirname "$0")" && pwd)"
role="${1:-host}"
case "$role" in host|viewer) ;; *) echo 'Usage: install.sh host|viewer' >&2; exit 2;; esac
if [ "$(id -u)" != 0 ]; then echo 'Run this installer using sudo. Normal LANCast operation uses your desktop account.' >&2; exit 1; fi
# shellcheck disable=SC1091
. /etc/os-release
if [ "${ID:-}" != ubuntu ] || [ "${VERSION_ID:-}" != 26.04 ] || [ "$(dpkg --print-architecture)" != amd64 ]; then
  echo 'This bundle supports Ubuntu 26.04 amd64 only. No packages were changed.' >&2; exit 1
fi
cd "$bundle"
sha256sum --check --quiet SHA256SUMS
cache="$(mktemp -d /var/tmp/lancast-apt.XXXXXXXX)"
trap 'rm -rf "$cache"' EXIT
chmod 755 "$cache"
mkdir -p "$cache/partial"
# --no-download uses APT's archive cache, including for local file arguments.
# Populate canonical cache names explicitly; no network acquisition is needed.
for file in "$bundle/apps/$role.deb" "$bundle"/packages/*.deb; do
  package="$(dpkg-deb -f "$file" Package)"
  version="$(dpkg-deb -f "$file" Version)"
  architecture="$(dpkg-deb -f "$file" Architecture)"
  version="${version//:/%3a}"
  ln -s "$file" "$cache/${package}_${version}_${architecture}.deb"
done
# No repository can be consulted and APT is prohibited from downloading anything.
# This intentionally refuses removals/downgrades and incompatible package states.
apt-get --yes --no-download --no-install-recommends --no-remove \
  -o Dir::Etc::sourcelist="$bundle/offline.sources.list" -o Dir::Etc::sourceparts="$bundle/empty-sources" \
  -o Dir::State::lists="$bundle/empty-lists" -o Dir::Cache::pkgcache= -o Dir::Cache::srcpkgcache= \
  -o Acquire::Retries=0 -o APT::Get::List-Cleanup=0 -o Dir::Cache::archives="$cache/" \
  install "$bundle/apps/$role.deb" "$bundle"/packages/*.deb
printf '\nInstalled LANCast (%s). Start it as your normal desktop user.\n' "$role"
printf 'Existing per-user credentials, identity and attendance are retained.\n'
