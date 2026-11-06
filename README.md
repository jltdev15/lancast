# LANCast

A native Rust + iced application for view-only screen sharing on a selected private LAN. Hosts authenticate locally, open a lobby, approve named viewers, preview a source, and explicitly start broadcasting. The app has no internet account, remote input, microphone, camera, recording, file transfer, telemetry or update service.

**Status: functional development build; broader release acceptance remains in progress.** Version **0.2.11** raises the configurable session limit to **25 viewers**. Rebuilt Ubuntu and Windows installers are in `dist/`; select **25** in the host lobby's participant-limit field. See [build checks and installation instructions](docs/PARTICIPANT_CAPACITY.md). Physical streaming performance with 25 devices remains unmeasured. The currently installed Ubuntu app remains 0.2.10 until upgraded. Prior display, pointer and hotplug acceptance limits are recorded in [Wayland/display verification](docs/WAYLAND_DISPLAY.md).

Version 0.2.8 adds protocol stress fixes: control-message flood limits, strict nested fields, useful compatibility errors, unambiguous WebRTC directions and independent admission/credential deadlines. [Stress results and scope](docs/PROTOCOL_STRESS.md). Version 0.2.7 hardened attendance rollback/retry, CSV replacement, retention, private files and crash recovery. The 0.2.7 installed Ubuntu X11 GUI passed full offline workflows with WAN absent and with a default route present; no public/DNS/IPv6 destinations were observed. See [storage fixes and audit scope](docs/STORAGE_AND_OFFLINE_AUDIT.md). It retains the 0.2.6 media-wakeup fix and UI cadence for the 25 FPS profile. The ten-viewer, 30-minute same-machine candidate soak passed with nine normal viewers and one deliberately slow UI consumer. See [performance results and measurement scope](docs/PERFORMANCE.md). The user has confirmed basic Ubuntu→Windows and Windows→Ubuntu playback, including a fresh Ubuntu reinstall and native Windows hosting in the 0.2.5 installer context. [Confirmation scope](docs/verification/v0.2.5/native-host-viewer-confirmation.json). Physical lab capacity, remaining platform/fault checks and clean-machine offline acceptance are tracked in [release gates](docs/LIMITATIONS.md).

![Native Ubuntu welcome window, version 0.2.5](docs/verification/v0.2.5/welcome-host.png)

## Run the built development version

After installing the Ubuntu offline package, use the LANCast desktop shortcut or run `lancast`. The prepared development workspace also has separate optimized binaries:

```bash
./.build/release-profiles/lancast-host
./.build/release-profiles/lancast-viewer
```

Those workspace paths contain the rebuilt 0.2.11 host and viewer profiles. Installers for Ubuntu and Windows are in `dist/`; see the [0.2.11 release notes](docs/PARTICIPANT_CAPACITY.md). Previous candidates remain in their versioned build directories.

For a source build, `cargo run --release --locked -p lancast` selects and runs the host-enabled profile. Building with `--features viewer-only` selects the restricted profile.

Use `--data-dir /absolute/path` only for an intentionally separate installation/test profile. Two processes cannot use the same data directory. A second viewer process must have its own directory.

The complete Ubuntu 26.04 amd64 offline bundle is in `dist/LANCast-0.2.11-Ubuntu26.04-amd64-offline.tar.gz`. Extract it on a compatible Ubuntu GNOME desktop, then run:

```bash
sudo ./install.sh host
# Or install the separately compiled viewer-only profile:
sudo ./install.sh viewer
```

The bundle supplies both app profiles and 472 matching, SHA-256-verified Ubuntu packages. Its installer uses a temporary, file-only APT index and `--no-download --no-remove`, installing only the app and missing dependencies while retaining compatible OS packages. Preview changes with `./install.sh host --simulate`. It preserves user records and changes no firewall rules. The `.deb` files alone still require their declared OS dependencies. See the [offline build/test procedure](packaging/ubuntu/README.md).

Ubuntu 0.2.3 fixes permission revocation while sharing is paused and adds physical Ubuntu revocation, system-lock and suspend/resume checks. See the [resilience report and its limits](docs/UBUNTU_RESILIENCE.md). Ubuntu 0.2.2 added desktop-friendly offline dependency selection, hexadecimal X11 IDs, responsive controls, complete image clearing and local history timestamps. Ubuntu 0.2.1 fixed X11 window-close crashes and join-denial message timing. The distribution folder retains only the latest release essentials after cleanup.

The Windows 0.2.11 installers include the 25-viewer admission cap, the shared fixes through 0.2.10, and shared protocol/storage hardening and the media-wakeup/UI-cadence fix and retain the distinct host/viewer executable, setup and shortcut icons. The viewer retains the confirmed 0.2.4 ICE adapter-name fix and protocol-2 compatibility; the user confirmed playback with 0.2.4 on the Windows laptop. See [the fix and update instructions](docs/WINDOWS_VIEWER_FIX.md). Basic Windows-host→Ubuntu-viewer operation is now user-confirmed. Native Windows 0.2.5 branding and broader Windows acceptance remain pending. All project installers are **unsigned**. [SVG, PNG, ICO and logo assets](assets/branding/README.md) are supplied separately.

## Build

Pinned compiler: Rust 1.99.1. Compatible direct media/UI pins: iced 0.14.0, GStreamer Rust bindings 0.25.4, gstreamer-app 0.25.2, ashpd 0.13.13, WebRTC 0.17.1. Cargo.lock fixes all transitive versions. The primary display name defaults to `LANCast` in `core::APP_NAME` and can be overridden at build time with `LANCAST_APP_NAME`; protocol/package identifiers stay stable. Some older, compatible stable crates are deliberately retained (Argon2 0.5.3, rusqlite 0.37) rather than adopting unrelated major-version API changes.

Ubuntu native build prerequisites include a C compiler, pkg-config, GLib/GStreamer development headers, and the required capture/VP8 runtime plugins. On a development machine with internet access, install the matching Ubuntu packages through the OS package manager:

```bash
sudo apt install build-essential pkgconf libglib2.0-dev \
  libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
  gstreamer1.0-plugins-good gstreamer1.0-plugins-base \
  gstreamer1.0-pipewire gstreamer1.0-x xdg-desktop-portal
cargo build --locked -p lancast
cargo build --locked -p lancast --features viewer-only
```

These are **developer prerequisites**, not an offline installer. Building needs downloaded crates/toolchains unless already cached. Normal app startup/operation does not fetch them. This workspace's locally extracted tools can be used with `source scripts/env.sh` and `cargo +stable …`; `.build` is machine-local and excluded from source delivery.

On Windows, use a native MSVC Rust toolchain and a compatible GStreamer MSVC runtime/development distribution. See [packaging/windows/build.ps1](packaging/windows/build.ps1). The networking and storage code has also been cross-checked against the real Windows MSVC target. Cross-compilation does not establish native capture or installer acceptance.

## Basic use

1. On the host, choose **Host session**, explicitly create the first local admin account, then select a physical private LAN adapter.
2. Enter a session title, participant cap and profile. Approval is on by default. Open the lobby; capture has not started.
3. Viewers select their own LAN adapter, discover the session or enter `IPv4:port`, then inspect its identity. Compare the entire fingerprint with the host over a separate trusted channel before approving it.
4. Viewers enter their full name and the access code if required, then request admission. The host approves/rejects requests.
5. The host selects a source and checks the local preview. **Start broadcasting** makes it live. Pause, resume, stop, and end are separate actions.
6. End the session and export attendance from **History & attendance**. Set manual, 30-day or 90-day retention in settings.

Tab/Shift+Tab move keyboard focus. Viewer controls offer fit, zoom, fullscreen and leave. Escape exits fullscreen. Closing an active session requires an explicit end/leave workflow. If you lose the connection, stale imagery clears; reconnect attempts remain bound to the same approved host and session.

## Checks and documentation

```bash
./scripts/check.sh
# Explicit tests that open real private-LAN sockets and multicast:
cargo test -p lancast-network --test secure_session -- --ignored --nocapture
```

- [Architecture and media decision](docs/ARCHITECTURE.md)
- [Protocol and authorization](docs/PROTOCOL.md)
- [Administrator and deployment guide](docs/ADMIN.md)
- [User guide](docs/USER_GUIDE.md)
- [Verification report and reproduction](docs/VERIFICATION.md)
- [Known limitations and roadmap](docs/LIMITATIONS.md)
- [Implementation plan and current milestones](docs/PLAN.md)

The source is MIT-licensed. Redistributed GStreamer/runtime dependencies retain their own licenses; an offline release must bundle the appropriate notices and satisfy those licenses. Packages include locked Rust notices and upstream runtime notices/source metadata. Review distributor license terms before public redistribution.
