# Storage hardening and installed Ubuntu GUI offline audit — 0.2.7

Verified on 2026-11-01 on Ubuntu 26.04.1 amd64. The final 0.2.7 host-and-viewer build is installed; only LANCast changed during the upgrade/repair. APT manual selections and the default profile were preserved. The final installed binary is `4a9fccb74e31ac760b92e008a67103b1e3e6edf03e1663cfa3dcd2953c886847` (SHA-256). [Installation receipt](verification/v0.2.7/ubuntu-installation.json).

| Check | Result |
| --- | --- |
| Ordinary workspace tests / compiled viewer-only tests | 27 / 2 passed |
| Linux host/viewer and MSVC host/viewer Clippy | Passed with warnings denied |
| Actual 8 MiB tmpfs disk-full and read-only startup | 2 passed; previous export/account/trust preserved |
| Secure LAN / isolated Ubuntu service faults | 3 / 5 passed; eight capture cycles retained 33 FDs / 11 threads |
| Installed X11 GUI, no WAN route | Full workflow passed; 473 outgoing IPv4 destination references allowed |
| Installed X11 GUI, existing default route | Full workflow passed; 482 outgoing IPv4 destination references allowed |
| Forced GUI-host kill and restart, both modes | Integrity OK; saved durations/account/identity retained; unfinished attendance Interrupted; no automatic listener/capture |
| Offline Ubuntu 0.2.6 → 0.2.7, repair, profile switch, purge | Passed in isolated Ubuntu Base; protected fixture unchanged |

Both GUI runs exercised setup, logout/login, adapter selection, mDNS discovery, fingerprint comparison/approval, named request/host approval, explicit window preview, moving VP8/WebRTC video, pause/resume, a signaling cut and reconnect to the same trusted host, CSV export, SIGKILL, restart/login, recovered export and graceful UI shutdown. Each exported one participant with reconnect intervals and only saved connected time; the recovered CSV status was Interrupted. Both restarted hosts had no owned signaling/media ports, and both normal final exits returned zero.

Across the two final GUI traces, **955 IPv4 destination references** matched the allowlist. No public, port-53 DNS or IPv6 destination was observed. Allowed destinations were the selected private address (including the owned transparent TLS reconnect proxy), IPv4 mDNS multicast and internal high-port loopback notifications. No desktop network route or firewall rule was changed. The route-present check establishes the existing default route, not independent public internet reachability.

Detailed receipts: [WAN absent](verification/v0.2.7/installed-gui-absent.json), [route present](verification/v0.2.7/installed-gui-route-present.json), [kernel faults](verification/v0.2.7/kernel-storage-faults.txt), [service faults](verification/v0.2.7/ubuntu-fault-regressions.txt), [offline package workflow](verification/v0.2.7/offline-upgrade-repair-switch-purge.txt).

## Changes

Four injected-failure regressions failed on 0.2.6 and passed after repair:

- Attendance intervals now publish their in-memory timing changes only after the SQLite transaction commits. Retrying a rolled-back admission or disconnect preserves one correct interval and its duration.
- CSV export writes a new owner-private temporary file beside the destination, flushes and syncs it, closes it, and replaces the destination only after success. Query/write/full-volume failures preserve an existing report and clean up the temporary file. An abrupt kill may leave an unreferenced `.lancast-export-*.tmp` beside the report; it contains attendance and can be deleted after closing LANCast.
- Saving a retention choice and applying its purge are one transaction. A failed purge preserves the old policy.

Additional fixes make startup recovery transactional, create SQLite journals with owner-only modes, restore private modes on existing rotated logs, retain a pairing prompt when saving trust fails, and report incomplete identities without silently replacing them.

An attendance write failure stops capture, clears media and the host UI, closes the listener and removes its advertisement. An error saving final history cannot skip shutdown. A failed lobby save also stops its newly opened listener. The host-handle drop path aborts an abandoned listener task as a fallback. The notice explains that the session stopped and asks the user to free space/repair storage and restart. Only successfully committed attendance can be recovered; unsaved time is not reconstructed.

## Evidence and scope

The storage suite includes admission/disconnect rollback/retry, export preservation, retention rollback, private bounded log rotation, history deletion preserving account/trust, and refusal to reset corrupt or newer-version databases. Identity tests preserve existing bytes for incomplete/corrupt identities. Kernel faults use an 8 MiB tmpfs inside a private mount namespace; no desktop disk is filled or remounted.

The service fault regression uses real X11 capture, VP8 and WebRTC in an isolated network/display: a persistence error clears both images, tears down capture/listener, and allows an explicitly created lobby after repair. This is separate from the installed-GUI audit.

The installed-GUI audit uses `/usr/bin/lancast`, system libraries, fresh explicit test profiles and an owned Xvfb. One topology has no default route and only a namespace-local veth; a second has the desktop's existing LAN and default route. Desktop networking is not changed. App processes and children are traced separately from development tools and unrelated OS processes. Route presence is not a public connectivity probe. The X11 GUI exercise does not establish physical Wayland or two-device traffic acceptance.

## Reproduction

Build with the locked offline toolchain using the repository build environment. Run ordinary workspace and viewer-only tests and Clippy. `scripts/verification/storage-faults.sh` requires a new user/mount namespace and the caller's mount namespace in `LANCAST_ORIGINAL_MOUNT_NS`. `scripts/verification/ubuntu-edge-cases.sh` runs the service regressions in its own user/network/mount/PID namespace. Never execute its interface/firewall setup in the desktop network namespace.

`scripts/verification/installed-gui-audit-session.sh absent` requires a private user/network/mount namespace and `LANCAST_ORIGINAL_NET_NS`; `route-present` leaves desktop routes untouched. Only operate its explicitly profiled windows through `gui-x11.py`. Neither helper is a product remote-control facility. Archive previous test output before repeating: the GUI session helper intentionally refuses an existing ready marker. Start its owner in one shell, wait for its ready file, then run `python3 scripts/verification/gui-audit-workflow.py absent all --tag final` (or `route-present`) in a second shell. Use the owner’s `final` tag as well.

## Limits

This tests process crashes and controlled I/O failures, not physical power loss, filesystem corruption recovery or hardware guarantees. Back up the protected data directory with LANCast closed before deliberate storage repair. Do not delete the certificate/key to work around an error: doing so changes the trusted host identity. Native Windows storage fault/ACL, lifecycle and performance acceptance, clean graphical OS installation, physical DPI/monitor cases and physical multi-machine capacity remain pending.

## Final packages

Both Ubuntu profile packages contain the exact final binaries checked here; the installed host matches its package. Both Windows MSVC installers passed archive CRC, all 1,374 payload hashes per profile, and seven executable/setup icon images. [Artifact identities](verification/v0.2.7/application-binaries.json), [Windows packaging receipt](verification/v0.2.7/windows-installer-verification.json). These Ubuntu-side archive/build checks do not establish native Windows acceptance. Final verification reports are supplied in the repository and outer offline bundle; package-internal documents were captured at build time.

The first installed 0.2.7 test candidate exposed a further crash-reporting defect: its session recovered as Interrupted but a connected participant retained the Connected label. A failing regression reproduced this. Final recovery now marks unfinished participant states Interrupted in the same transaction, preserving already-final Left/Removed/Rejected states and saved durations. The final build is distinguished by its binary/package hashes; the first candidate was not published as the release.
