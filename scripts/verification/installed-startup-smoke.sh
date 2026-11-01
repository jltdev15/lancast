#!/usr/bin/env bash
# Capture/close an installed app or explicit build candidate on an owned Xvfb.
set -euo pipefail
cd "$(dirname "$0")/../.."
binary="$(realpath "${2:-/usr/bin/lancast}")"
case "$binary" in /usr/bin/lancast|"$PWD/.build/"*) ;; *) exit 2;; esac
out="$PWD/.build/gui-walkthrough/${1:?new test folder name}"
case "$out" in "$PWD/.build/gui-walkthrough/"*) ;; *) exit 2;; esac
# Accept one folder component only, so cleanup never targets another profile.
[[ "$1" =~ ^[a-zA-Z0-9_-]+$ ]]
test ! -e "$out"
mkdir -p "$out"
test ! -e /tmp/.X11-unix/X95
export DISPLAY=:95
unset WAYLAND_DISPLAY LD_LIBRARY_PATH GST_PLUGIN_PATH GST_PLUGIN_SYSTEM_PATH GST_REGISTRY
export XDG_SESSION_TYPE=x11 XDG_CACHE_HOME="$out/cache" DBUS_SESSION_BUS_ADDRESS="unix:path=$out/no-desktop-bus"
env LD_LIBRARY_PATH="$PWD/.build/sysroot/usr/lib/x86_64-linux-gnu" "$PWD/.build/sysroot/usr/bin/Xvfb" :95 -screen 0 1440x1000x24 -nolisten tcp -noreset -ac > "$out/xvfb.log" 2>&1 &
server=$!
printf '%s\n' "$server" > .build/gui-walkthrough/xvfb-wrapper.pid
cleanup(){ kill "${app:-}" "$server" 2>/dev/null || true; wait || true; }
trap cleanup EXIT
for _ in $(seq 1 100);do if xdpyinfo >/dev/null 2>&1;then break;fi;kill -0 "$server";sleep .1;done
"$binary" --data-dir "$out/profile" > "$out/app.log" 2>&1 &
app=$!
printf '%s\n' "$app" > "$out/app.pid"
for _ in $(seq 1 100);do if python3 scripts/verification/gui-x11.py --pid "$app" locate > "$out/window.id" 2>/dev/null;then break;fi;kill -0 "$app";sleep .1;done
sleep 1
python3 scripts/verification/gui-x11.py --pid "$app" screenshot "$out/welcome.png"
python3 scripts/verification/gui-x11.py --pid "$app" close
for _ in $(seq 1 100);do if ! kill -0 "$app" 2>/dev/null;then break;fi;sleep .1;done
wait "$app"
"$binary" --version
printf 'Startup GUI closed with status zero.\n'
