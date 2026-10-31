# Known limitations and release gates

This is a functional development implementation, not the specification's completed cross-platform MVP. Do not deploy it as a verified classroom release yet.

## Implemented and exercised here

- Native Rust/iced application, full and compiled viewer-only profiles.
- Local Argon2id admin setup/login/password changes and service authorization.
- Typed session lifecycle, bounded join/approval/cap/lock/revocation/reconnect logic.
- Numeric private-subnet validation and unprivileged Linux interface-bound TCP.
- TLS inspection/pinning, changed-pin failure, encrypted media and control.
- Scoped mDNS discovery and explicit unregistering, plus manual-IP support.
- Real X11 capture/VP8 encoding; separate viewer processes decoded and displayed frames in iced.
- Local session/attendance storage, interrupted-session recovery, timed reconnect intervals, CSV formula protection and configurable retention.
- Local UI layout inspection and automated tests listed in verification.

## Incomplete or unverified

1. **Windows:** capture and socket confinement source/configuration exist, but there is no native Windows compiler/runtime/device here. The Windows code has not been compiled or exercised. Primary-monitor capture only; window capture is deliberately disabled. Explicit private-key ACL hardening, lock/suspend behavior, deterministic packaged plugin loading, installer, signing and firewall lifecycle need native verification.
2. **Physical Wayland:** portal/PipeWire source and capability handling compile, but an interactive OS source permission selection and real physical Wayland session have not been completed. Permission denied/cancelled, source closure, cursor modes, window capture and portal cleanup need manual desktop tests. X11 smoke testing on Xvfb is not Wayland validation.
3. **Transport:** the preferred WebRTC/DTLS-SRTP stack has not been implemented. This version uses a documented TLS TCP alternative, which has head-of-line blocking. Confirm whether to retain that transport only after real LAN latency/loss tests. Protocol 1 is fixed VP8; alternate codec/capability negotiation is future work.
4. **Performance:** 1/5/10 same-machine viewer processes are not separate LAN devices. Brief virtual X11 runs are not the required 30-minute sustained physical lab test. Display update counts trail decoded counts; initialization, occlusion and software rendering require profiling. No ≤500 ms latency, physical 10/30/50-viewer capacity or hardware acceleration claim is made.
5. **Offline distribution:** Ubuntu development `.deb` files declare system dependencies, but a complete matching offline dependency bundle and disconnected clean-machine installation test are pending. Windows installers/runtimes are not built. `.build/sysroot` is not an offline distribution.
6. **Offline traffic audit:** the short traced workflow does not cover every required setup/login/join/discovery/reconnect/export/shutdown case with WAN both absent and present. The full packet-capture acceptance procedure remains pending.
7. **Source UX:** X11 currently exposes the desktop or a numeric XID rather than a graphical window/monitor picker. Individual X11 monitor selection and Windows non-primary monitor selection are not implemented. Source switching uses stop/select/preview/start.
8. **Desktop resilience:** Linux ScreenSaver D-Bus detection is best effort and depends on the desktop service. Capture/portal/source errors and stale imagery handling remain active. Sleep/wake, permission revocation, display hotplug, mixed DPI and protected/minimized windows require physical tests.
9. **Deployment polish:** no institutional teacher identity provisioning, no measured connection-quality/latency dashboard, no automatic OS package/plugin installation, no optional pre-join client-presence announcements, and no installer-managed firewall rules. These are not silently simulated.
10. **Credentials:** admitted credentials expire after two hours; there is not yet seamless credential rotation for longer sessions. Reapproval/rejoining is required after expiry. Endpoint-associated trust pins require re-pairing after an address/port move.

## Release acceptance still required

Every Windows↔Windows, Windows↔Ubuntu, Wayland↔Windows, Wayland↔Ubuntu and physical X11 interoperability row in the specification remains pending. Run denial/firewall/discovery/media-loss/source-loss/capacity/DPI/change/reconnect cases, repeat resource-cleanup cycles, then the sustained multi-device test and both WAN traffic audits. Build/sign or explicitly document unsigned target packages and verify clean offline installation before calling the MVP complete.

## Future roadmap

First: physical portal/Windows compatibility, transport decision from measurements, viewer render profiling, offline dependency packaging, accessibility/keyboard/high-DPI verification, and durable long-session credential renewal.

Only after those release gates: optional institutional host provisioning, local relay/shared transport scaling, roster matching, pointer/annotations/announcements, and separately consented audio or recording. No microphone/camera/recording/file-transfer/browser-viewer feature has been added to this version.
