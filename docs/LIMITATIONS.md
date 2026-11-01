# Known limitations and release gates

This is a functional development implementation, not the specification's completed cross-platform MVP. Do not deploy it as a verified classroom release yet.

## Implemented and exercised here

- Native Rust/iced application, full and compiled viewer-only profiles.
- Local Argon2id admin setup/login/password changes and service authorization.
- Typed session lifecycle, bounded join/approval/cap/lock/revocation/reconnect logic.
- Numeric private-subnet validation and unprivileged Linux interface-bound TCP.
- TLS inspection/pinning, changed-pin failure, encrypted media and control.
- Scoped mDNS discovery and explicit unregistering, plus manual-IP support.
- Real X11 and user-selected physical Wayland window capture/VP8/WebRTC; separate viewer processes decoded and displayed frames in iced. Wayland preview, pause/resume, stop/end and attendance passed a separate service test.
- User-confirmed basic playback on separate Ubuntu/Windows computers in both hosting directions, including native Windows hosting and Ubuntu playback reported on 2026-11-01. [Confirmation scope](verification/v0.2.5/native-host-viewer-confirmation.json).
- Local session/attendance storage, interrupted-session recovery, timed reconnect intervals, CSV formula protection and configurable retention.
- Local UI layout inspection and automated tests listed in verification.

## Incomplete or unverified

1. **Remaining native Windows acceptance:** the user confirmed Ubuntu-to-Windows playback after the 0.2.4 ICE fix and subsequently confirmed native Windows hosting with Ubuntu playback using the current 0.2.5 installer context. [Latest reports and limits](verification/v0.2.5/native-host-viewer-confirmation.json). Strong-host/interface isolation, DACL enforcement, lock/UAC/sleep, clean offline installation, upgrade/uninstall, Windows-to-Windows and the full lifecycle/fault matrix remain pending. Monitor capture only; window capture remains disabled. Project installers are unsigned.
2. **Wayland edge cases:** physical window capture, cancellation, source closure and permission revocation were exercised. Version 0.2.3 fixes the paused-revocation cleanup failure; see the [physical resilience report](UBUNTU_RESILIENCE.md). Some setup sessions ended unexpectedly through the portal and were excluded from lock acceptance; their cause is unestablished. Minimization, cursor appearance, different compositors and monitor capture still need physical tests. PipeWire emitted empty-buffer drops during earlier successful window runs.
3. **Physical capacity and performance:** 0.2.6 fixes 40 ms media polling that skipped VP8 deltas and reduced the High service probe to roughly 12.5 UI updates/s; the matched fix reached roughly 24.8. Five High viewers reached 24.44–24.66 UI updates/s. A 30-minute, ten-viewer candidate run passed with nine normal viewers at 17.88–17.95 UI updates/s and one deliberately slow UI at 3.30, while all ten decoded the full stream. Thread/FD counts stayed unchanged; steady RSS peaks were approximately 102 MiB or less per viewer. These are separate native processes on one Ubuntu machine, with generated X11 content and software VP8; see [method, CPU/RSS, final regressions and limits](PERFORMANCE.md). Source-to-UI-handle timing excludes physical display scanout and is not measured wired-LAN latency. Physical 10/30/50-client capacity, Windows performance and hardware acceleration remain unmeasured. H.264/hardware codec selection is not implemented.
4. **Clean graphical installation:** Ubuntu was upgraded to 0.2.5 on the existing GNOME desktop; the user later removed the app/default data, reinstalled and confirmed basic host/viewer operation. Earlier installed GUI/physical Wayland tests are in the [walkthrough](GUI_WALKTHROUGH.md). A native welcome-window close initially appeared unresponsive, but Alt+F4 and the next title-bar close exited normally; the intermittent result remains unexplained. Ubuntu dependency closure passed disconnected Base installation/upgrade/repair/profile switch/purge with byte-identical profile retention. A clean physical GNOME OS installation and native Windows disconnected installer acceptance remain pending. PipeWire and a functioning desktop portal/session are OS services.
5. **Offline traffic audit:** actual WebRTC process tracing observed only the selected numeric LAN destination. Ubuntu 0.2.1 additionally traces setup/login/discovery/pair/join/approval/sharing/reconnect/export/shutdown in an isolated network with no WAN route and on the normal LAN with a default route. Those service-process samples passed the destination allowlist. Full GUI, Wayland and physical two-device traffic acceptance remains pending.
6. **Source UX:** X11 exposes the desktop or a numeric XID; graphical X11 monitor/window enumeration is not implemented. Windows non-primary monitor selection is not exposed. Wayland uses the OS chooser. X11 windows require a local Unix display and standard 24/32-bit TrueColor; hidden/unmapped windows stop capture. Occluded-window contents vary by X server/compositor and are not guaranteed. Source switching explicitly stops/selects/previews/restarts.
7. **Desktop resilience:** a real GNOME Lock call with user-confirmed lock/unlock and a kernel-confirmed s2idle suspend/resume stopped sharing without automatic resumption. GNOME's active-lock polling state was not captured, so independent physical acceptance of that polling branch remains pending. Controlled private-D-Bus lock and injected time-gap regressions remain separate. DPI/hotplug and additional desktops/sleep modes remain pending. Windows secure-desktop checking is not physically tested.
8. **Deployment extras:** optional available-client presence, institutional teacher authorization, installer-managed firewall rules and measured latency/quality dashboards are not implemented. The app never simulates them. Manual IP is supplied for blocked multicast; it cannot bypass client isolation or blocked UDP.
9. **Credentials:** session credentials expire after two hours; seamless rotation is not implemented. Reapproval/rejoining is required after expiry. Endpoint-associated trust pins require pairing again after address/port changes.

## Release acceptance still required

Basic playback is user-confirmed in both Ubuntu→Windows and Windows→Ubuntu directions on separate devices. Full lifecycle/fault acceptance for those directions, Windows→Windows, physical Wayland/X11 variants and the remaining edge-case matrix is pending. The local physical Wayland source tests are recorded separately. Run the remaining denial/firewall/discovery/media-loss/source-loss/capacity/DPI/change/reconnect cases, then the sustained multi-device test and both WAN traffic audits. Existing basic playback and completed Ubuntu checks do not need repeating without a specific regression concern. Build/sign or explicitly document unsigned target packages and verify clean offline installation before calling the MVP complete.

## Future roadmap

First: native Windows/physical mixed-device acceptance, clean graphical installer tests, controlled packet-loss/latency measurements, larger-viewer render profiling, accessibility/high-DPI checks and long-session credential renewal.

Only after those release gates: optional institutional host provisioning, local relay/shared transport scaling, roster matching, pointer/annotations/announcements, and separately consented audio or recording. No microphone/camera/recording/file-transfer/browser-viewer feature has been added to this version.
