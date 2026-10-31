#!/usr/bin/env bash
# Source only when using the workspace-local build tools prepared on this machine.
LANCast_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export CARGO_HOME="$LANCast_ROOT/.build/cargo"
export RUSTUP_HOME="$LANCast_ROOT/.build/rustup"
export PATH="$CARGO_HOME/bin:$LANCast_ROOT/.build/sysroot/usr/bin:$PATH"
export PKG_CONFIG_PATH="$LANCast_ROOT/.build/sysroot/usr/lib/x86_64-linux-gnu/pkgconfig:$LANCast_ROOT/.build/sysroot/usr/share/pkgconfig"
export PKG_CONFIG_SYSROOT_DIR="$LANCast_ROOT/.build/sysroot"
export LD_LIBRARY_PATH="$LANCast_ROOT/.build/sysroot/usr/lib/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
export GST_PLUGIN_PATH="$LANCast_ROOT/.build/sysroot/usr/lib/x86_64-linux-gnu/gstreamer-1.0"
# Do not use this machine-local environment as a release runtime bundle.
