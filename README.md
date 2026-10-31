# LANCast

A native Rust + iced application for view-only screen sharing on a selected private LAN. Hosts authenticate locally, open a lobby, approve named viewers, preview a source, and explicitly start broadcasting. The app has no internet account, remote input, microphone, camera, recording, file transfer, telemetry or update service.

**Status: working development build, not a completed cross-platform MVP.** Real X11 capture → VP8 → interface-bound TLS → decode → iced has run in separate processes. Windows, physical Wayland permission handling, physical mixed-OS interoperability, sustained capacity, and clean-machine offline installation still need acceptance testing. Read [verification](docs/VERIFICATION.md) and [limitations](docs/LIMITATIONS.md) before deployment.

![Native welcome window](docs/verification/welcome.png)

## Run the built development version

On the Ubuntu 26.04 amd64 development machine:

```bash
./target/debug/lancast
```

Use `--data-dir /absolute/path` only for an intentionally separate installation/test profile. Two processes cannot use the same data directory. A second viewer process must have its own directory.

Generated Ubuntu development packages are under `dist/`. They declare system runtime dependencies; they are **not complete offline dependency bundles**. The `lancast-viewer` package is compiled with `viewer-only`, which rejects host setup/login/commands at the application service boundary. Host and viewer packages conflict because they install the same unified executable.

```bash
sudo dpkg -i dist/lancast_0.1.0~dev1_amd64.deb
# Or deploy the viewer-only package instead:
sudo dpkg -i dist/lancast-viewer_0.1.0~dev1_amd64.deb
```

Install only on the matching Ubuntu version with its declared dependencies already provisioned. The packages do not download anything and do not change firewall rules. Upgrades preserve per-user records. There is no signed Windows installer artifact from this Linux environment.

## Build

Pinned compiler: Rust 1.99.1. Compatible direct media/UI pins: iced 0.14.0, GStreamer Rust bindings 0.25.4, gstreamer-app 0.25.2, ashpd 0.13.13. Cargo.lock fixes all transitive versions. The primary display name defaults to `LANCast` in `core::APP_NAME` and can be overridden at build time with `LANCAST_APP_NAME`; protocol/package identifiers stay stable. Some older, compatible stable crates are deliberately retained (Argon2 0.5.3, rusqlite 0.37) rather than adopting unrelated major-version API changes.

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

On Windows, use a native MSVC Rust toolchain and a compatible GStreamer MSVC runtime/development distribution. See [packaging/windows/build.ps1](packaging/windows/build.ps1). That path is source/configuration only and has not been built here.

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

The source is MIT-licensed. Redistributed GStreamer/runtime dependencies retain their own licenses; an offline release must bundle the appropriate notices and satisfy those licenses. No bundled codec/runtime redistribution has been certified by this development build.
