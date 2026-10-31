#!/usr/bin/env bash
set -euo pipefail
# Package a previously built binary. No downloads, elevation, or firewall changes.
root="$(cd "$(dirname "$0")/../.." && pwd)"
binary="${1:?Usage: build-deb.sh /absolute/path/to/binary host|viewer}"
role="${2:?Specify host or viewer}"
case "$role" in host) package=lancast; description='LANCast local screen sharing (host and viewer)'; desktop_id=org.lancast.LANCast; icon=lancast; display_name=LANCast;; viewer) package=lancast-viewer; description='LANCast local screen sharing (viewer-only build)'; desktop_id=org.lancast.LANCast.Viewer; icon=lancast-viewer; display_name='LANCast Viewer';; *) exit 2;; esac
app_version="$(python3 -c 'import sys,tomllib; print(tomllib.load(open(sys.argv[1],"rb"))["workspace"]["package"]["version"])' "$root/Cargo.toml")"
version="$app_version~dev1"
expected_role='host and viewer'
if [ "$role" = viewer ]; then expected_role='viewer-only'; fi
if [ "$("$binary" --version)" != "LANCast $app_version · protocol 2 · $expected_role" ]; then
  echo 'Binary app version/profile does not match the requested package.' >&2; exit 1
fi
stage="$root/.build/package-$role"
rm -rf "$stage"
mkdir -p "$stage/DEBIAN" "$stage/usr/bin" "$stage/usr/share/applications" "$stage/usr/share/icons/hicolor/scalable/apps" "$stage/usr/share/doc/$package" "$root/dist"
install -m755 "$binary" "$stage/usr/bin/lancast"
install -m644 "$root/assets/branding/$icon.svg" "$stage/usr/share/icons/hicolor/scalable/apps/$desktop_id.svg"
for size in 16 24 32 48 64 128 256 512; do
  mkdir -p "$stage/usr/share/icons/hicolor/${size}x${size}/apps"
  install -m644 "$root/assets/branding/$icon-$size.png" "$stage/usr/share/icons/hicolor/${size}x${size}/apps/$desktop_id.png"
done
install -m644 "$root/README.md" "$root/LICENSE" "$stage/usr/share/doc/$package/"
cat > "$stage/DEBIAN/control" <<CONTROL
Package: $package
Version: $version
Section: net
Priority: optional
Architecture: amd64
Maintainer: LANCast project
Depends: libc6 (>= 2.42), libglib2.0-0t64, libgstreamer1.0-0 (>= 1.28), libgstreamer-plugins-base1.0-0 (>= 1.28), gstreamer1.0-plugins-good, gstreamer1.0-plugins-base, gstreamer1.0-pipewire (>= 1.6), gstreamer1.0-x, xdg-desktop-portal, libxkbcommon0, libx11-6, libwayland-client0
Conflicts: $([ "$role" = host ] && echo lancast-viewer || echo lancast)
Description: $description
 Native Rust and iced development build. Screen and control traffic uses
 encrypted, interface-scoped LAN connections. Offline runtime dependencies are supplied in the separate offline installer.
 Built and checked on Ubuntu 26.04 amd64; other distributions are unverified.
CONTROL
cat > "$stage/usr/share/applications/$desktop_id.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=$display_name
Comment=Share a screen on your local network
Exec=lancast
Icon=$desktop_id
StartupWMClass=$desktop_id
Terminal=false
Categories=Network;Education;
StartupNotify=true
DESKTOP
cp -a "$root/docs" "$stage/usr/share/doc/$package/docs"
python3 "$root/packaging/collect-rust-notices.py" "$stage/usr/share/doc/$package/third-party"
find "$stage/usr/share" -type f -exec chmod 644 {} +
find "$stage" -type d -exec chmod 755 {} +
dpkg-deb --root-owner-group --build "$stage" "$root/dist/${package}_${version}_amd64.deb"
