# Ubuntu Wayland and display checks — 0.2.9 candidate

2026-11-01. Automated checks use owned virtual displays and temporary profiles. The user is unavailable for the physical session, so no chooser, lock/suspend action or real display configuration change was initiated. Windows testing remains pending. The installed desktop and published eight-file installer set remain 0.2.8; this candidate is staged separately.

## Reproduced defects

1. At 640×480 logical pixels, the source page's Start broadcasting button and several host controls compressed to zero height. Long titles and wrapping controls made this worse. Pages now scroll in compact windows; previews retain a useful minimum area, participant/history lists use natural height, and the sidebar scrolls on short windows. The active capture's Stop sharing / release source button remains outside the page's scroll region. Normal-size views retain the large preview/viewer area.
2. When Embedded cursor mode was unavailable, requesting Show pointer silently omitted the portal option. The ScreenCast interface defaults to Hidden. Unsupported pointer choices now produce a clear error, with advice to turn off Show pointer or update the portal; version-1 Hidden remains supported. Metadata alone cannot satisfy an embedded pointer because this pipeline does not composite cursor metadata. These semantics follow the [official ScreenCast specification](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html). A failing cursor regression was recorded before the fix.
3. Repeated quick source resizes could exhaust the viewer's reconnect deadline despite brief successful video between changes. Media health had been recognized only at a two-second heartbeat. The client now recognizes the first authenticated media frame immediately, so a healthy short stream resets the recovery budget. The existing blocked-media deadline still requires actual media. The original resize sequence failed after 60.61 seconds; the corrected sequence passed in 24.46 seconds. Dimension changes still use a fresh media transport and can briefly interrupt video; the fix retains recovery across successive successful streams. No wire format, admission permission or LAN policy changed.

## Automated coverage

The final candidate passed 39 ordinary workspace tests, two compiled viewer-only tests and host/viewer Clippy with warnings denied. The existing secure-session suite passed three tests in 12.52 seconds. Six private Ubuntu service/capture/fault regressions passed in 137.62 seconds, including the new geometry sequence and immediate media-health check. Eight capture cycles retained 33 file descriptors and 11 threads. The disconnected trace audit found 1,551 allowed private IPv4 destination references and no public, DNS-port-53 or IPv6 destination. These traffic samples cover the service fixture, not the physical Wayland desktop.

[Workspace](verification/v0.2.9/workspace-tests.txt), [secure media](verification/v0.2.9/secure-media.txt), [Ubuntu regressions](verification/v0.2.9/ubuntu-regressions.txt), [traffic audit](verification/v0.2.9/network-audit.json). The shared UI passed 84 render/input cells: seven pages at 640×480, 800×600 and 1180×780 logical sizes, each at 100%, 125%, 150% and 200% per-process scale. Controls retained text height and could be reached by scrolling; Stop input remained reachable outside the page scroll region. Fit preserved the generated 16:9 image before and after Zoom. [Matrix](verification/v0.2.9/layout-host.json). The host render fixture was compiled before the version-label bump; its production UI source is identical to the candidate. [Input identities](verification/v0.2.9/verification-inputs.json). The compiled 0.2.9 viewer-only profile also passed 16 welcome/viewer cells across all four scale factors at compact/default sizes, including reachable fullscreen Leave controls and absence of hosting navigation. [Viewer matrix](verification/v0.2.9/layout-viewer.json). The final 0.2.9 host fixture additionally passed compact→large→compact resize transitions on host/source/viewer pages at 200% scale, and the viewer-only settings/history forms passed at 200% in a compact window. Total: 105 UI cases, including three cases with four resize steps each. [Resize transitions](verification/v0.2.9/layout-resize-cycle.json), [viewer forms](verification/v0.2.9/layout-viewer-forms.json), [reachable source controls](verification/v0.2.9/compact-source-controls.png). These checks exercise visibility and input delivery; fixture Stop/Leave state is generated, while real media cleanup is established by the service regressions above. The render fixtures include production UI code, generated pixels and a real **unauthenticated** backend. They override only in-memory UI snapshots inside an opt-in example and cannot start capture. Render-fixture results do not establish installed-service, physical Wayland, multi-device or native Windows acceptance.

The media geometry case uses the real host/viewer Engine, pinned TLS, admission, X11 capture, VP8, encrypted WebRTC and RGBA decoding. It exercises odd 641×359, portrait 480×900→384×720, wide 1920×480→1280×320, large 2560×1440→1280×720, small 320×240 without upscaling, odd 801×603, then repeated portrait/landscape changes. Each case requires fresh continued frames and exact RGBA buffer size; Stop clears the viewer. The runner owns its Xvfb, private veth/network namespace and generated source window. A panic now also reaps the source child.

Read-only inspection of the real GNOME portal reported ScreenCast version 5, source types 7 and cursor modes 7 (Hidden, Embedded and Metadata). This confirms advertised capabilities, not visible cursor behavior. The active real display is a 2560×1440 external monitor at 100%; the inactive internal display advertises 1920×1080. No serial numbers, desktop images or video are retained in this report.

## Reproduction

```bash
source scripts/env.sh
export RUSTUP_TOOLCHAIN=stable
cargo +stable build -p lancast --example display_probe --features display-qa --offline --locked
python3 scripts/verification/display-layout.py target/debug/examples/display_probe unique-host-run
# Compile the other profile separately before its run:
cargo +stable build -p lancast --example display_probe --features display-qa,viewer-only --offline --locked
python3 scripts/verification/display-layout.py target/debug/examples/display_probe unique-viewer-run --viewer-only
cargo +stable test -p lancast --no-run --offline --locked --message-format=json
# Use the emitted compiler-artifact test executable, not a stale guessed hash:
LANCAST_TEST_SCREEN=2880x2160x24 \
LANCAST_TEST_FILTER=backend::ubuntu_tests::source_geometry_and_repeated_resize \
unshare --user --map-root-user --net --mount --pid --fork \
  bash scripts/verification/ubuntu-edge-cases.sh /absolute/test-executable /absolute/new-output
```

The UI matrix injects per-process X11 scale factors rather than changing GNOME display settings. It is synthetic scaling coverage, separate from physical Wayland fractional scaling and hotplug.

## Ubuntu candidate installation checks

Both optimized 0.2.9 profiles report protocol 2 and no missing runtime elements. Both `.deb` payload binaries match the optimized builds. Their extracted real GUIs opened and closed with status zero on owned Xvfb; these startup tests use the production App with fresh profiles, separate from the render fixtures. [Host startup](verification/v0.2.9/package-startup-host.txt), [viewer startup](verification/v0.2.9/package-startup-viewer.txt), [binary identities](verification/v0.2.9/candidate-binaries.json).

A fresh cached official Ubuntu Base 26.04.1 root, in private user/network/mount/PID namespaces with no routes, passed an actual offline 0.2.8→0.2.9 upgrade, missing-binary repair, explicit host→viewer package switch and purge. The populated synthetic account/identity/history fixture remained byte-identical with 0700 directory/0600 database permissions throughout. Both roles reported no missing elements and package audits passed. This verifies package/dependency behavior; clean graphical GNOME installation remains pending. [Full result](verification/v0.2.9/offline-upgrade-repair-switch-purge.txt), [inputs](verification/v0.2.9/offline-test-inputs.json), [package identities](verification/v0.2.9/candidate-package-checks.json).

The Ubuntu-only candidate is staged in `.build/display-20261101/ubuntu-installers`: both profile `.deb` files, the complete offline `.tar.gz` and `SHA256SUMS-0.2.9.txt`. The outer bundle contains these final reports; package-internal documentation is the snapshot captured at package build time. The tested application packages are unchanged when the final outer bundle is assembled. No Windows 0.2.9 installer or native Windows acceptance is claimed. The published eight 0.2.8 essentials remain unchanged in `dist`, and the normal desktop still has 0.2.8 installed with its previous binary hash and no default profile created by these tests. The user can install the candidate and complete the physical session when available.

## Physical work left pending

When the user is available, run one focused session: a temporary window with the pointer shown, the same window with it hidden, and a monitor. Verify visible pointer behavior, window minimize/restore and resize, explicit source reacquisition after permission/source loss, monitor aspect ratio, Fit/Zoom/Fullscreen/Escape and cleanup. Monitor pixels must stay in memory; save only dimensions/timestamps/test metadata. Physical resolution/scale changes require snapshotting and restoring the exact display configuration. Additional monitor hotplug/mixed-DPI and other compositors require the corresponding hardware/environment. Do not repeat previously completed lock/suspend/revocation tests without a regression concern. Physical Wayland traffic audit and clean graphical OS installation remain separate release gates.
