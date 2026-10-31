# Ubuntu continuation — LANCast 0.2.1, 2026-10-31

Historical report. The subsequent [0.2.2 installed-app walkthrough](GUI_WALKTHROUGH.md) records desktop installation, installer dependency-selection fixes and the latest GUI/Wayland checks.

This development revision fixes two bugs found by Ubuntu fault tests and extends the offline workflow evidence. Protocol remains 2. The Windows 0.2.0 artifacts are unchanged; no new Windows build, native test or mixed-device acceptance is claimed. The [0.2.0 report](VERIFICATION.md) retains the earlier 30-minute two-local-viewer run and Windows archive checks.

## Changes found by real tests

- Closing a captured X11 window terminated the process through Xlib's default BadWindow handler. Explicit window capture now uses a local Unix `x11rb` connection feeding GStreamer's bounded appsrc. A closed, invalid or unmapped window produces a capture error, releases the source and clears the viewer. It never substitutes the root window. Desktop capture continues to use ximagesrc; Wayland continues to use the portal and PipeWire.
- The first client heartbeat was sent immediately after Join. A host closing after a useful denial could then produce BrokenPipe before the client read that denial. The first heartbeat is now delayed by its normal two-second interval. Incorrect-code, capacity and locked-session rejection messages passed live TLS checks.
- Ubuntu package assembly now derives its version from Cargo and rejects a binary with the wrong version or role. Offline assembly also checks package version and architecture. The UI footer derives its version from the compiled package.

X11 window capture requires a local Unix display and standard 24/32-bit TrueColor RGB masks. Native images are bounded to 64 MiB before encoding. XFixes supplies the optional pointer. Occluded-window behavior varies with the X server/compositor and is not guaranteed. A hidden/minimized source requires an explicit new preview and broadcast after it becomes available.

## Service and media edge cases

The tests run the real desktop Engine, local Store, pinned TLS, admission logic, capture, WebRTC and VP8 decoder. Decoded RGBA/image-clearing assertions do not measure iced presentation latency. Each fixture uses temporary profiles and its own random host identity. Installed builds contain no automatic test admission or network-policy override.

Checks exercised:

| Case | Observed behavior |
| --- | --- |
| Multicast blocked | No discovered session; numeric-IP inspection, pin approval, code join and host admission still work |
| Incorrect code / full / locked | A specific denial arrives without media access |
| Leave while pending | Pending request becomes Left; no admission/image |
| TCP blocked after a healthy lobby | Viewer detects loss, host reserves admission, same participant reconnects to the locked lobby |
| UDP blocked | Decoded image clears; retries terminate; no media-over-TLS fallback; explicit rejoin restores real video after unblocking |
| Selected link down | Session ends, capture releases, adapter selection and both images clear |
| Broken TLS transport during live sharing | Same pinned identity/session/participant reconnects, decodes fresh media, and does not duplicate attendance people |
| X11 window resize | 640×360 source resizes to 900×500 and the receiver decodes the new dimensions |
| X11 unmap/close/invalid XID | Capture stops and imagery clears; invalid XID does not capture the desktop |
| Repeated capture | Eight preview/share/pause/resume/stop cycles; 33 descriptors / 11 threads before and after all eight cycles |
| Desktop lock signal | A controlled ScreenSaver service on a private D-Bus stops capture; unlocking does not resume it automatically |
| Suspension/time gap | An injected eight-second wall-clock gap stops sharing and requires explicit source selection |

The D-Bus and clock tests are controlled inputs to the production guards. They do not substitute for physically locking or suspending Ubuntu. X11 unmap uses an isolated Xvfb without a window manager; physical compositor/minimization and DPI cases remain pending.

The user separately cancelled an actual GNOME Wayland sharing request, selected the temporary test window in the next request, and let the fixture close it after receiving decoded video. Cancellation returned safely to the lobby; source closure released capture and cleared the viewer. This passed in **12.99 seconds**. It ran immediately before the 0.2.1 version bump and X11-specific replacement; the Wayland capture path was unchanged. [Physical result](verification/v0.2.1/wayland-cancel-close.txt).

## Offline and WAN-route traffic checks

The disconnected workflow runs inside private user/network/mount/PID namespaces with a veth at **10.77.0.1/24** and no default route. It inherits the host's sysfs view and reuses a physical adapter's name for the namespace-local veth so the existing adapter check is exercised without adding a production bypass. This is a declared virtual test topology, not a physical LAN or interface-isolation acceptance result. Host interfaces, routes and firewall rules are unchanged.

The normal-network workflow uses the actual selected **192.168.100.68** adapter, with a default route present. A fixture-owned, interface-bound TCP proxy breaks existing connections without changing host network settings. Both modes exercise setup/login, discovery, fingerprint comparison/approval, code join, admission, local preview, real video, reconnect, pause/resume/stop/end, export/deletion and logout. The fault suite additionally blocks multicast/UDP/TCP and drops its private link.

`strace -f -e trace=connect,sendto,sendmsg` traces the test executable and its children, excluding build tools and unrelated OS traffic. The audit accepts the selected numeric LAN address, mDNS 224.0.0.251:5353, and mdns-sd's internal loopback notification sockets. Public destinations, port-53 DNS and IPv6 destinations fail the check. Raw traces stay under `.build`; committed summaries contain endpoint counts and route evidence. A default route establishes WAN availability for this test, not an app-originated public connectivity probe.

The consolidated suite passed **4 tests in 108.33 seconds**. The disconnected audit counted **1271 IPv4 destination references**; the normal-network workflow counted **143**. Neither recorded a public, port-53 DNS or IPv6 destination.

Results: [disconnected endpoint audit](verification/v0.2.1/offline-network-audit.json), [normal-network endpoint audit](verification/v0.2.1/wan-network-audit.json), [workflow result](verification/v0.2.1/offline-workflow.txt), [fault/cleanup results](verification/v0.2.1/ubuntu-edge-cases.txt), [normal-network workflow](verification/v0.2.1/wan-workflow.txt).

## Build and installation checks

Rust formatting, workspace tests, Clippy with warnings denied, and the restricted viewer profile are checked offline against Cargo.lock. Captured logs are under [verification/v0.2.1](verification/v0.2.1). The ordinary workspace suite passed **16 tests**; platform fixtures are ignored by default and run explicitly by the scripts.

The Ubuntu installer supplies both optimized roles and the same 472 verified dependency archives used by 0.2.0. The disconnected clean-root procedure additionally supports installing the previous bundle first, preserving a populated test-profile snapshot through upgrade, repairing a removed binary, switching profiles and purging the application. It checks the saved profile files byte-for-byte and retains private directory/database modes. The fresh official Base 26.04.1 root passed an actual **0.2.0 → 0.2.1 upgrade**, missing-binary repair, explicit viewer profile switch and application purge, with networking unavailable (`lo` down, empty routing table). A populated service-fixture profile retained its exact file hashes and 0700/0600 modes throughout. Host/viewer diagnostics reported `missing_elements=[]`; package audits passed. This establishes dependency/package behavior, not a clean graphical GNOME desktop acceptance result. [Captured installation result](verification/v0.2.1/offline-install-upgrade.txt), [test inputs](verification/v0.2.1/install-test-inputs.json), [binary hashes](verification/v0.2.1/application-binaries.json), [packaging procedure](../packaging/ubuntu/README.md).

## Reproduction and remaining physical gates

Build the desktop test executable with `cargo test -p lancast --offline --locked --no-run --message-format=json` and take the `compiler-artifact` executable for target `lancast` with `profile.test=true`. Run:

```bash
unshare --user --map-root-user --net --mount --pid --fork \
  bash scripts/verification/ubuntu-edge-cases.sh /absolute/test-executable .build/ubuntu-offline
bash scripts/verification/ubuntu-wan-workflow.sh /absolute/test-executable .build/ubuntu-wan
python3 scripts/verification/audit-network-trace.py \
  --trace .build/ubuntu-offline/workflow.trace --trace .build/ubuntu-offline/edge-cases.trace \
  --lan-address 10.77.0.1 --routes .build/ubuntu-offline/routes.json \
  --wan absent --output .build/ubuntu-offline/audit.json
```

The runner finds a physical sysfs marker automatically; `LANCAST_TEST_INTERFACE` can select one explicitly. `LANCAST_TEST_DISPLAY` chooses an unused Xvfb display. It refuses the host network namespace and preserves existing displays. Rootless namespaces, iproute2, nftables, Xvfb, D-Bus, xmessage, xwininfo and strace are test prerequisites, not app runtime dependencies.

Pending: physical second-device Ubuntu traffic/media acceptance, clean graphical GNOME installation, real lock/suspend/hotplug/DPI/protected-content/permission-revocation cases, monitor capture and additional compositors, controlled latency/text-quality/capacity measurements, and native Windows/mixed-OS tests. The previous 30-minute desktop run remains historical evidence for 0.2.0, not a new X11-window performance claim. All project installers remain unsigned development artifacts.
