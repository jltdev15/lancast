# Ubuntu resilience verification — 0.2.3

Verified on 2026-10-31 on the existing Ubuntu 26.04.1 GNOME Wayland desktop. **0.2.3 fixes permission revocation while sharing is paused.** Windows remains untested and its 0.2.0 artifacts are unchanged. This remains an unsigned development build.

These checks answer a privacy question: when the OS withdraws capture permission, locks, or sleeps, does the viewer clear and remain stopped until an explicit new share? The real production Engine, selected physical private LAN, pinned TLS, portal/PipeWire, WebRTC and VP8 decoder were exercised with temporary fixture profiles. The physical fixtures run host/viewer actors in one test process; they are not new installed-GUI, cross-device or performance acceptance tests. No screen images, credentials or access codes were saved.

## Results

| Check | Observed result |
| --- | --- |
| Live Ubuntu Stop Screen Sharing, 0.2.2 baseline | Portal Closed, capture and both images released, lobby retained, no automatic resume |
| Paused Ubuntu Stop Screen Sharing, 0.2.2 | **Failed cleanup:** images were clear, but capture and Paused state remained after the real Closed signal |
| Same paused action, fixed 0.2.3 | **Passed:** permission-ended notice, source released, lobby, no encoded/local/viewer image; remained stopped |
| Real GNOME Lock request, fixed build | User confirmed lock/unlock. Portal Closed followed the system Lock request by about 60 ms; capture and images cleared and did not resume after unlock |
| Real system suspend/resume, fixed build | logind PrepareForSleep true/false, successful systemd-suspend service, kernel s2idle entry/exit. Polling wall gap reached 4,408 ms. Capture/images cleared; Wi-Fi adapter loss ended the session; wake did not restart it |
| Fresh real LAN connections after resume | Three TLS/discovery/media-generation network tests passed in 5.30 seconds |

Passed physical checks include an additional eight seconds without automatic resumption after completion. A session ending on selected-adapter loss is intentional: the user must choose an available adapter and create/join a new session. No power settings, firewall rules, adapter configuration or inhibitors were changed.

Evidence: [live baseline](verification/v0.2.3/live-revocation-baseline.json), [paused failure](verification/v0.2.3/paused-revocation-before.json), [paused fix](verification/v0.2.3/paused-revocation-after.json), [system lock](verification/v0.2.3/lock.json), [system suspend](verification/v0.2.3/suspend.json), [power logs](verification/v0.2.3/system-suspend.txt), [kernel power logs](verification/v0.2.3/kernel-suspend.txt), [post-resume networking](verification/v0.2.3/post-resume-network.txt).

## Fix and scope

A paused capture has its pipelines in NULL state. The old implementation waited for a PipeWire/GStreamer error, so a revoked portal session could remain marked Paused while no frames were flowing. The fixed lease subscribes to the portal's real Session Closed signal **before source selection/start**. It releases capture independently of pipeline activity and rejects resuming a revoked lease. The subscription is owned by the lease and aborted on stop, cancellation or drop. It uses the already locked futures-util version 0.3.34; no new dependency version was downloaded.

The fix is Linux-specific. It does not add remote input, an application endpoint, a public service or a permission bypass. Normal operation still uses the desktop account. Source cancellation/closure evidence from earlier versions remains historical; this revision's physical regression directly covers paused revocation and live source loss during system actions.

## Limits and excluded attempts

GNOME's GetActive(true)/ActiveChanged lock state was not captured in this desktop run. The real Lock method returned successfully, the user confirmed seeing/clearing the lock screen, and the portal ended the live share immediately after the request. This supports the end-to-end lock path through portal loss; it does **not** independently establish the physical ScreenSaver polling branch. The isolated private-D-Bus regression exercises that branch separately.

Two setup attempts received an external portal Closed signal before the intended lock action and were excluded. Their cause is unestablished. A shortcut attempt also lacked a verifiable OS lock signal and was excluded. These are not counted as lock passes. The final lock action was armed only while fresh video was active and used GNOME's real Lock API. The paused test itself passed; an earlier wrapper cleanup error caused by editing its running shell file was confined to the harness. Subsequent runs load the runner into memory and exited normally.

The sleep helper did not independently resolve a greater-than-three-second BOOTTIME-minus-MONOTONIC interval. The paired logind signals, successful system service and kernel suspend entry/exit establish a real cycle; no precise sleep-duration or wake-latency measurement is claimed. Adapter loss stopped the session before the final wake check, so this is not an isolated physical measurement of the wall-clock-gap guard. The controlled gap regression remains separate.

Still pending: native Windows and physical cross-device interoperability, independent physical lock polling on additional desktops/X11, unexplained early portal closure reproduction, clean graphical GNOME installation, monitor capture, DPI/hotplug/protected-content behavior, and controlled latency/quality/capacity measurements. The completed MVP is not claimed.

## Automated regression and distribution checks

The final ordinary workspace suite passed 18 tests, with physical fixtures ignored unless explicitly invoked. Workspace/host and viewer Clippy passed with warnings denied; viewer tests passed. The disconnected service/fault suite passed four tests in 104.56 seconds, including eight capture/pause/resume/stop cycles. Descriptors/threads remained 33/11. Its process-traffic audit counted 1,255 IPv4 destination references, with no public, port-53 DNS or IPv6 destination. This private-veth namespace test does not establish physical network isolation.

Evidence: [workspace tests](verification/v0.2.3/workspace-tests.txt), [Clippy](verification/v0.2.3/clippy.txt), [viewer tests](verification/v0.2.3/viewer-tests.txt), [service workflow](verification/v0.2.3/offline-workflow.txt), [fault regressions](verification/v0.2.3/edge-cases.txt), [traffic audit](verification/v0.2.3/offline-network-audit.json). Shipping host/viewer identities are in [application binaries](verification/v0.2.3/application-binaries.json). The final packages passed disconnected 0.2.2 → 0.2.3 upgrade, missing-binary repair, explicit viewer switch and purge, retaining the populated fixture byte-for-byte with private modes. [Offline upgrade receipt](verification/v0.2.3/offline-upgrade.txt). The [actual desktop plan](verification/v0.2.3/desktop-upgrade-plan.txt) upgrades only LANCast, with no added or removed packages. The actual desktop upgrade to 0.2.3 changed only LANCast, retained APT manual selections and left the default profile byte-identical. [Upgrade receipt](verification/v0.2.3/desktop-upgrade.json), [installer log](verification/v0.2.3/desktop-upgrade.txt). The installed binary matches the tested host package, diagnostics report no missing required elements, and two installed GUI instances started on an owned Xvfb display and closed with status 0. [Startup window](verification/v0.2.3/welcome.png), [GUI exits](verification/v0.2.3/gui-startup-exits.txt). This startup check is separate from the full earlier GUI walkthrough.

## Reproduction

Build the desktop test with the pinned toolchain and cached dependencies:

```bash
source scripts/env.sh
cargo +stable test -p lancast --offline --locked --no-run --message-format=json
```

Use the compiler-artifact executable for target lancast with profile.test=true. Run the physical fixture as the normal desktop user with the real session/system buses, DISPLAY, WAYLAND_DISPLAY and XDG_SESSION_TYPE=wayland. Unset workspace LD_LIBRARY_PATH/GST overrides to use the installed system runtime. Use a fresh output directory under the project's .build/physical-ubuntu path:

```bash
bash scripts/verification/physical-ubuntu-case.sh \
  /absolute/path/to/test-executable paused-revocation \
  /absolute/project/.build/physical-ubuntu/fresh-run
```

Select the owned temporary animated window. Once action-ready is recorded, create CASE.action-requested; action-armed must confirm live capture (or Paused for paused-revocation). Perform the specified OS action, then create CASE.action-complete after finishing/waking/unlocking. The fixture checks cleanup and an additional eight seconds without resumption. These files are fixture handshakes, not product APIs.

Optional helpers require explicit LANCAST_PHYSICAL_AUTO_LOCK=1 with case lock, or LANCAST_PHYSICAL_AUTO_SUSPEND=1 with case suspend. They invoke normal GNOME Lock/logind Suspend only after fresh video and action arming. An operator must be present to unlock/wake the computer. They do not force sleep or ignore inhibitors. Session/portal/logind signal logs stay in the fresh test output directory. The unattended namespace edge runner excludes this interactive module.
