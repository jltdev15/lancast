# Ubuntu installation and GUI walkthrough — 0.2.2

The current [0.2.7 storage and installed-GUI offline audit](STORAGE_AND_OFFLINE_AUDIT.md) records the latest Ubuntu installation, crash recovery and WAN-absent/default-route-present X11 GUI checks. Earlier version evidence below remains historical.

Historical installed-app walkthrough. The later [0.2.3 resilience report](UBUNTU_RESILIENCE.md) records permission-revocation cleanup, system lock/suspend and the subsequent Ubuntu upgrade.

Verified on 2026-10-31 on the user's Ubuntu 26.04.1 amd64 GNOME Wayland desktop. Protocol remains 2. LANCast **0.2.2~dev1 is installed on the actual desktop** with its application-menu entry. These are unsigned development packages. Windows artifacts and testing remain unchanged and pending.

## Installation and offline behavior

The first installation used the existing desktop runtime dependencies. The subsequent offline 0.2.1 → 0.2.2 upgrade changed **only LANCast**: no other package versions or APT manual/automatic selections changed. Both walkthrough profiles retained identical file hashes immediately across the upgrade. Diagnostics reported GStreamer 1.28.2, VP8/WebRTC and `missing_elements=[]` using system libraries, without the workspace's build-library overrides.

Preflight exposed a real installer problem: explicitly requesting every supplied dependency archive proposed unrelated desktop-service upgrades and removals. The existing `--no-remove` guard prevented that transaction. The corrected installer builds a private, temporary `file:` APT source, requests only the selected app and lets APT choose missing dependencies. Compatible installed packages are retained. The reviewed upgrade plan was **1 upgraded, 0 newly installed, 0 removed**, with eight unrelated upgrades left untouched. Normal OS source lists and firewall rules are unchanged. `./install.sh host --simulate` allows a non-root preview. Paths containing spaces and `#` were exercised.

The new resolver also passed a disconnected fresh Ubuntu Base install, repair, viewer switch and purge. The final 0.2.2 packages passed a separate disconnected **0.2.1 → 0.2.2 upgrade**, missing-binary repair, explicit host-to-viewer switch and purge. A populated fixture profile remained byte-identical, with 0700 directory / 0600 database permissions. The namespace had no usable LAN interface or routes. This checks package/dependency behavior; it does not establish a fresh graphical GNOME installation.

Evidence: [actual desktop upgrade](verification/v0.2.2/desktop-upgrade.json), [reviewed plan](verification/v0.2.2/desktop-upgrade-plan.txt), [installation log](verification/v0.2.2/desktop-upgrade.txt), [disconnected upgrade/repair/purge](verification/v0.2.2/offline-upgrade.txt), [minimal dependency resolver](verification/v0.2.2/minimal-resolver-install.txt), [binary identities](verification/v0.2.2/application-binaries.json). Reproduction details are in [Ubuntu packaging](../packaging/ubuntu/README.md).

## Installed application walkthrough

Real mouse/keyboard events operated `/usr/bin/lancast` host and viewer processes on an owned Xvfb display. Each used an explicit private test profile; no test administrator was created in the user's normal profile. This external verification helper refuses ordinary desktop windows and profiles. It does not add remote input to the product.

The walkthrough covered initial admin setup, subsequent login, missing-adapter validation, selecting the physical private LAN, lobby creation, discovery, fingerprint comparison/approval, named join request, host admission, local-only preview, real decoded WebRTC delivery, pause/resume/stop, confirmation before end, history, CSV export, retention, reopening saved history, and deletion cancellation/confirmation. The stopped session exported one participant with positive connected time and final status `Left`; the CSV was 0600. Retention remained 90 days after restart. Deleting test history retained the admin account. Early harness-terminated sessions correctly appeared as interrupted; they are not counted as graceful exits.

The final 0.2.2 pass specifically verified these fixes:

| Finding | Final behavior |
| --- | --- |
| Standard hexadecimal X11 IDs were rejected | Nonzero decimal and `0x` / `0X` IDs accepted; malformed and out-of-range values rejected |
| Viewer controls clipped at 720×600 | Action controls wrap, Leave remains reachable, waiting text wraps |
| Fractional image edges survived stop/navigation | Opaque pane invalidation clears the image; a previously affected empty region went from 132 bright pixels to zero |
| History exposed raw UTC timestamps with nanoseconds | Readable local time with `+08:00` shown; CSV retains UTC |
| Fullscreen hid the close confirmation | Active-viewer close confirmation is visible; Cancel returns to the viewer |
| Ended viewers prompted as though still active | Ended viewer closes directly; final host and viewer processes exited with status 0 |
| XWayland UI could choose the wrong capture backend | Either Wayland session marker selects the portal; explicit X11 fixtures opt into X11 |

Fullscreen content, Escape, fit and zoom were exercised. Xvfb has no window manager, so this does not claim physical GNOME fullscreen, high-DPI or multi-monitor acceptance. [Pixel/export assertions](verification/v0.2.2/gui-assertions.json), [process exits](verification/v0.2.2/gui-exits.txt).

![Wrapped viewer controls at 720×600](verification/v0.2.2/viewer-small.png)

![Local history timestamps after an ended session](verification/v0.2.2/history-local-time.png)

## Physical Wayland capture and normal desktop launch

The installed GUI ran on the isolated X11 display while `XDG_SESSION_TYPE=wayland` selected the real GNOME ScreenCast portal and PipeWire service. The user chose a temporary animated window in Ubuntu's permission dialog. Local preview stayed local until the explicit Start action. A separate installed viewer process displayed the source. Pause cleared it; after resume, two screenshots two seconds apart showed fresh changing content. Stop released capture and returned to the lobby with the viewer cleared. End revoked the session, and both processes exited normally. All owned source/test windows were closed.

An earlier short resume snapshot still showed waiting for frames and was inconclusive. The repeat used a changing test source and a 15-second observation wait. This is a functional check, **not a measured 15-second latency or resume-time result**. [Wayland assertions](verification/v0.2.2/installed-wayland.json).

![Fresh frames after resuming the temporary Wayland source](verification/v0.2.2/wayland-resumed.png)

The user also checked a normal native Wayland launch with the default profile and confirmed that the welcome window looked correct. The first title-bar close attempt was reported unresponsive; Alt+F4 closed the app normally. On a fresh launch, the user clicked the title-bar × and it closed normally with exit status 0. The intermittent first result has no established root cause and should be retested if it recurs; it is not represented as a fixed defect. No admin was created in the default profile, whose directory/database permissions are 0700/0600. [Native launch observations](verification/v0.2.2/native-welcome.json).

## Regression checks and remaining gates

Formatting, host/workspace Clippy with warnings denied, viewer-only Clippy/tests, shell/Python syntax checks and the final ordinary workspace suite passed. The workspace suite passed **18 tests**, with platform fixtures ignored unless invoked explicitly. Optional unrelated plugins in the development sysroot emitted loader warnings; installed-app diagnostics reported no missing required elements.

The disconnected service workflow and edge suite passed **4 tests in 104.09 seconds**: multicast/TCP/UDP loss, explicit rejoin, locked-session reconnect, selected-link loss, live transport interruption, source resize/unmap/close/invalid XID, controlled lock signal, injected time gap, and eight capture/pause/resume/stop cycles. Descriptor/thread counts remained **33 / 11**. The process traffic audit counted **1,223 IPv4 destination references**, with no public, DNS-port-53 or IPv6 destination. The private-veth topology is documented in the [earlier Ubuntu report](UBUNTU_VERIFICATION.md); no physical network isolation claim is inferred.

Evidence: [workspace tests](verification/v0.2.2/workspace-tests.txt), [Clippy](verification/v0.2.2/clippy.txt), [viewer checks](verification/v0.2.2/viewer-tests.txt), [workflow](verification/v0.2.2/offline-workflow.txt), [edge cases](verification/v0.2.2/edge-cases.txt), [traffic audit](verification/v0.2.2/offline-network-audit.json).

Still pending: native Windows installation/capture/upgrade/uninstall; physical host/viewer interoperability between separate computers; clean graphical GNOME installation; real lock/suspend/hotplug/DPI, permission revocation and monitor capture; controlled text-quality, latency and larger-device capacity measurements. The user has one Ubuntu and a Windows laptop, so there is no second Ubuntu physical test. Historical 0.2.0/0.2.1 evidence remains separate. The full cross-platform MVP is still in progress.
