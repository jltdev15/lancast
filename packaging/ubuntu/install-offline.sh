#!/usr/bin/env bash
set -euo pipefail
bundle="$(cd "$(dirname "$0")" && pwd)"
role="${1:-host}"
case "$role" in host|viewer) ;; *) echo 'Usage: install.sh host|viewer' >&2; exit 2;; esac
simulate=false
case "${2:-}" in '') ;; --simulate) simulate=true ;; *) echo 'Usage: install.sh host|viewer [--simulate]' >&2; exit 2;; esac
if [ "$(id -u)" != 0 ] && [ "$simulate" != true ]; then echo 'Run this installer using sudo. Normal LANCast operation uses your desktop account.' >&2; exit 1; fi
# shellcheck disable=SC1091
. /etc/os-release
if [ "${ID:-}" != ubuntu ] || [ "${VERSION_ID:-}" != 26.04 ] || [ "$(dpkg --print-architecture)" != amd64 ]; then
  echo 'This bundle supports Ubuntu 26.04 amd64 only. No packages were changed.' >&2; exit 1
fi
cd "$bundle"
sha256sum --check --quiet SHA256SUMS
app_file="$bundle/apps/$role.deb"
app_package="$(dpkg-deb -f "$app_file" Package)"
app_version="$(dpkg-deb -f "$app_file" Version)"
repair=false
if [ "$(dpkg-query -W -f='${Status} ${Version}' "$app_package" 2>/dev/null || true)" = "install ok installed $app_version" ]; then
  repair=true
fi
cache="$(mktemp -d "${TMPDIR:-/var/tmp}/lancast-apt.XXXXXXXX")"
trap 'rm -rf "$cache"' EXIT
chmod 755 "$cache"
mkdir -p "$cache/partial"
mkdir -p "$cache/lists/partial" "$cache/empty-sources"
# Index only the supplied files, using temporary source/list paths. Let APT pick
# the app's missing dependencies; requesting all bundle archives can upgrade
# unrelated desktop services or force conflicts with already installed versions.
# Encode the pathname as a file URI without requiring Python on a clean system.
uri_path() {
  local LC_ALL=C value="$1" encoded='' char hex i
  for ((i=0; i<${#value}; i++)); do
    char="${value:i:1}"
    case "$char" in [a-zA-Z0-9._~/-]) encoded+="$char" ;; *) printf -v hex '%%%02X' "'$char"; encoded+="$hex" ;; esac
  done
  printf '%s' "$encoded"
}
printf 'deb [trusted=yes] file:%s ./\n' "$(uri_path "$bundle")" > "$cache/offline.list"
# --no-download uses APT's archive cache, including for local file arguments.
# Populate canonical cache names explicitly; no network acquisition is needed.
for file in "$bundle/apps/$role.deb" "$bundle"/packages/*.deb; do
  package="$(dpkg-deb -f "$file" Package)"
  version="$(dpkg-deb -f "$file" Version)"
  architecture="$(dpkg-deb -f "$file" Architecture)"
  version="${version//:/%3a}"
  ln -s "$file" "$cache/${package}_${version}_${architecture}.deb"
done
options=(-o Dir::Etc::sourcelist="$cache/offline.list" -o Dir::Etc::sourceparts="$cache/empty-sources"
  -o Dir::State::lists="$cache/lists" -o Dir::Cache::pkgcache= -o Dir::Cache::srcpkgcache=
  -o Acquire::Languages=none -o Acquire::Retries=0 -o APT::Get::List-Cleanup=0 -o Dir::Cache::archives="$cache/")
# The only configured URI is file:. No normal OS repository/index is consulted.
apt-get "${options[@]}" update
if [ "$simulate" = true ]; then
  apt-get "${options[@]}" --simulate --no-download --no-install-recommends --no-remove install "$app_file"
  printf '\nSimulation complete. No installed packages were changed.\n'
  exit 0
fi
apt-get "${options[@]}" --yes --no-download --no-install-recommends --no-remove install "$app_file"
# APT treats an already installed identical version as a no-op. Explicitly
# repair only the app package; its dependencies were checked above.
if [ "$repair" = true ]; then dpkg --install "$app_file"; fi
printf '\nInstalled LANCast (%s). Start it as your normal desktop user.\n' "$role"
printf 'Existing per-user credentials, identity and attendance are retained.\n'
