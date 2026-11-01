# Verification report — 2026-10-31, LANCast 0.2.0 / protocol 2

The current [0.2.7 storage and installed-GUI offline audit](STORAGE_AND_OFFLINE_AUDIT.md) records the latest Ubuntu installation, crash recovery and WAN-absent/default-route-present X11 GUI checks. Earlier version evidence below remains historical.

For 0.2.6 frame-ingestion fixes, same-machine multi-viewer measurements and final regressions, see the [performance report](PERFORMANCE.md).

For current basic Windows/Ubuntu playback results in both hosting directions, see the [2026-11-01 user confirmations](verification/v0.2.5/native-host-viewer-confirmation.json). The platform-pending statements below describe the earlier 0.2.0 evidence.

For the subsequent Ubuntu 0.2.1 fixes and offline/edge-case checks, see [the Ubuntu continuation report](UBUNTU_VERIFICATION.md). This report retains the exact earlier build evidence, including Windows 0.2.0 archive inspection and the 30-minute run.

LANCast 0.2.0 is a working development build. WebRTC, real Wayland/X11 media, and Ubuntu disconnected dependency installation have concrete evidence below. Native Windows and mixed-device release acceptance remain pending. Historical protocol-1 results are archived in [the previous report](verification/protocol-1-report.md) and do not validate protocol 2.

## Environment and checks

Ubuntu 26.04.1 amd64, physical GNOME Wayland session, Intel i5-1245U, 15,524,012 KiB RAM, physical Wi-Fi adapter `wlp0s20f3`, 192.168.100.68/24. Linux runtime: GStreamer 1.28.2, software VP8; iced/tiny-skia software rendering. Rust 1.99.1. Development dependencies were provisioned under `.build`, without installing packages on the user's OS.

Successful checks:

```bash
source scripts/env.sh
cargo +stable fmt --all --check
cargo +stable test --workspace --offline --locked
cargo +stable clippy --workspace --all-targets --offline --locked -- -D warnings
cargo +stable clippy -p lancast --features viewer-only --all-targets --offline --locked -- -D warnings
cargo +stable test -p lancast --features viewer-only --offline --locked
cargo +stable build --release -p lancast --offline --locked
cargo +stable build --release -p lancast --features viewer-only --offline --locked
cargo +stable test -p lancast-network --test secure_session --offline --locked -- --ignored --test-threads=1
env -u WAYLAND_DISPLAY DISPLAY=:94 cargo +stable test -p lancast --offline --locked \
  real_capture_session_preview_pause_resume_stop_and_attendance -- --ignored --nocapture
```

The regular workspace suite passed 16 tests; five live tests are intentionally excluded by default and were run explicitly. Coverage includes host/admin/viewer-only boundaries, password verification/cooldown, Unicode names, lifecycle/admission/cap/lock/revocation, expiry/reconnect, subnet/manual IP, strict version/field/size handling, SDP/candidate policy, VP8 loss/size bounds, aspect-ratio scaling, storage/recovery and safe CSV attendance.

All three live network tests passed, including rejection of an unapproved paired peer attempting SDP negotiation, mDNS unregister, pinned TLS/approval/WebRTC/revocation, and eight fresh media generations that release UDP ports and reject late imagery. Back-to-back service tests exposed and repaired a Unix TIME_WAIT port-reuse issue: a new lobby can now open immediately after End while an already active listener remains exclusive. The real desktop service test passed preview without broadcast, approval, GoLive, pause/image clearing, resume/new generation, stop/capture release, end and attendance. The small transport fixtures in network tests are not decoder/render evidence; the real capture tests below supply that evidence.

## Physical Wayland source test

The user chose an actual application window in Ubuntu's ScreenCast permission dialog. The final native-source/scaling split fixed an observed PipeWire negotiation overflow. A real PipeWire source produced **1280×720 at 12 FPS**. Host: **776 encoded frames over 65.38 seconds, 11.87 FPS, 0.184 Mbps encoded payload**. A separate iced viewer ran 40.03 seconds: **447 encoded frames received, 433 decoder callbacks, 91 displayed updates**. This was an unoptimized debug build. PipeWire logged empty-buffer drops and teardown messages; the pipeline completed successfully. A second user-authorized physical Wayland test exercised the real application service: local-only preview, admitted WebRTC delivery, pause and late-frame clearing, fresh-generation resume, capture release, session end and attendance export all passed in 11.25 seconds. [Captured lifecycle result](verification/v0.2/wayland-lifecycle.txt). This is not a smoothness, permission-denial, window-closure or physical second-device acceptance claim.

Reproduce with `cargo build -p lancast --example media_probe`, then `media_probe --host /tmp/lancast-info.json 65 --window` in the Wayland session. Select a window, and run a separate `media_probe --viewer /tmp/lancast-info.json 40`. The test fixture creates random temporary admin credentials, supplies its test pin explicitly, and approves only its named same-address fixture viewers. It is separate from the installed application's normal setup/pairing/approval flow.

## Optimized separate-process WebRTC probes

An isolated Xvfb :94 desktop (1280×800×24, no TCP X server) displayed a moving test window; LANCast captured the actual screen through ximagesrc, encoded once, sent WebRTC, decoded and displayed in separate iced processes. Output **1152×720** preserves aspect ratio. Host and viewers shared the same isolated display, so the source includes the viewer windows and a recursive mirror effect. The [captured live viewer](verification/webrtc-viewer.png) demonstrates actual decode/iced rendering; this is not a controlled presentation/video-content benchmark. The host uses an eight-second startup/teardown margin. Encoded bitrate is one shared elementary stream, excluding SRTP/network overhead and per-viewer fan-out. CPU percentages use one core as 100%; RSS is sampled every 250 ms. Background build/test work was concurrent, so these are diagnostic observations rather than controlled capacity ratings.

| Local viewers | Duration per viewer | Host FPS / payload Mbps | Received per viewer | Decoded / displayed per viewer | Host mean CPU / peak RSS | Viewer mean CPU / peak RSS |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 20 s | 11.90 / 0.362 | 231 | 230 / 230 | 16.3% / 67,512 KiB | 16.0% / 82,924 KiB |
| 5 | 20 s | 11.94 / 0.330 | 226–228 | 217–224 / 155–170 | 58.2% / 73,016 KiB | 18.4–19.6% / up to 88,032 KiB |
| 10 | 20 s | 11.51 / 0.345 | 176–188 | 169–182 / 120–136 | 61.8% / 75,040 KiB | 15.2–16.7% / up to 88,040 KiB |

All processes completed and every viewer received/decoded/displayed real media. The ten-viewer results demonstrate reduced displayed FPS under this same-machine load; they do not promise 10 physical clients at full profile FPS. A further optimized check of the repaired two-pipeline capture path received 230 frames, decoded 230 and displayed 229 in 20.03 seconds (host 11.91 FPS, 0.381 Mbps; host mean CPU 29.6%, peak RSS 69,136 KiB; viewer 19.0%, peak RSS 85,812 KiB). The optimized one-viewer run eliminated the large decode/display discrepancy seen in debug builds. No end-to-end latency or ≤500 ms claim is made.

```bash
cargo +stable build --release -p lancast --examples --offline --locked
DISPLAY=:94 LANCAST_PROBE_BINARY="$PWD/target/release/examples/media_probe" \
  python3 scripts/run-media-probe.py 20 5
# Repeat with 1 / 10. Dedicated long run:
bash scripts/verification/soak-x11.sh 1800 2
```

Initial long-run attempts are not counted as passes: the bare HostHandle fixture did not consume attendance events, so the bounded queue correctly ended the session; the first attempt also lost its shared X server. The production actor already persists those events. The fixture now saves events through the real Store, reports capture/reception/iced counters every 30 seconds and exits immediately on worker/session failure. The corrected dedicated-server run **passed 30 minutes**: both viewers ran 1,800.03 seconds and each received/decoded **21,590 frames**; iced updated **21,580 / 21,582** times. Host: **21,698 frames over 1,808.38 seconds, 12.00 FPS, 0.529 Mbps encoded payload** (extra eight-second host margin). Mean CPU (one core = 100%): host **23.76%**, viewers **22.94% / 23.21%**; peaks **91.70% / 55.70% / 55.30%**. Peak RSS: host **71,800 KiB**, viewers **87,972 / 87,612 KiB**. All three processes exited successfully with no observed media/session failure. These are same-machine, software VP8 results under concurrent build/test load, not a physical classroom capacity or latency rating. [Raw result](verification/v0.2/soak-30minute.json), [250 ms CPU/RSS samples](verification/v0.2/soak-30minute-resources.csv), [frame progress and completion log](verification/v0.2/soak-30minute.txt). The initial single-viewer measurement and interrupted soak used an earlier WebRTC binary. The 5/10-viewer probes, final single-viewer check and dedicated-server rerun used the repaired source pipeline; separate lifecycle tests exercised publication gating and UDP cleanup. Neither result substitutes for a physical multi-device soak.

## Offline runtime and packaging

The WebRTC media workflow was traced with `strace -f -e trace=connect,sendto,sendmsg`. All **479 observed IPv4 destination references** were the selected numeric 192.168.100.68 address; no public IP, public DNS or public STUN/TURN/HTTP service destination appeared. UNIX/Netlink IPC is separate. The trace was made with WAN available, and does not cover every main-app setup/discovery/export/reconnect path. SDP/socket tests independently reject public, relay, hostname and alternate-interface candidates. A separate 8.49-second two-engine service workflow then passed setup/logout/login, scoped discovery, rejection of an unpaired join, inspection/comparison/approval of the known host pin, access-code join/approval, preview, actual WebRTC decoding, pause/resume/stop/end, CSV export/deletion and shutdown. Tracing the test executable directly (excluding build tools) observed 73 destination references to the selected address, 11 to mDNS 224.0.0.251:5353 and 14 loopback wakeups internal to mdns-sd. The latter send only small command notifications to the library's local polling socket; real commands use in-process channels. No public destination, port-53 DNS or IPv6 destination was observed. See [the endpoint summary](verification/v0.2/service-network-summary.json). Reconnect traffic, a complete physical WAN-disconnected workflow, native Windows and mixed-device audits remain pending.

The Ubuntu offline archive supplies 472 matching verified dependency archives (186.9 MB before app/archive compression), both optimized app profiles, licenses/notices and checksums. A freshly extracted official Ubuntu Base 26.04.1 rootfs was installed in private user/mount/PID/network namespaces with no interfaces/routes. Host install, deliberate removal of `/usr/bin/lancast`, offline repair restoring the exact binary SHA-256, explicit removal/profile switch to viewer-only, version/protocol checks, runtime diagnostics (`missing_elements=[]`) and `dpkg --audit` passed. [Captured disconnected install/repair result](verification/v0.2/ubuntu-offline-clean.txt). Installation used only the supplied files with `--no-download --no-remove` and no configured sources/indexes. No host OS packages/firewall rules were modified. This proves dependency closure, not a physical GNOME installation or a complete OS image.

Windows networking/storage code was checked with real `x86_64-pc-windows-msvc` compilation using cargo-xwin, LLVM 22 and Microsoft CRT/SDK. Exact original runtime download hashes are recorded in [Windows inputs](verification/v0.2/windows-inputs.json). This includes hardware-interface/strong-host checks, constrained TCP/UDP, WebRTC, SQLite and private DACL code. Both optimized desktop profiles cross-built successfully, and Windows Clippy passed with warnings denied. NSIS compiled both unsigned installers with `-WX` (warnings are errors). Each supplies six plugins and 21 runtime DLLs; 7-Zip checked their archive integrity, and all embedded payload files in each matched the staged SHA-256 manifest. The final archive inspection verified 1,215 payload files per installer, including the exact final application binary. [Payload verification result](verification/v0.2/windows-installer-payloads.json) and [application binary hashes](verification/v0.2/application-binaries.json) identify this check. This is static archive verification, not execution of installation/uninstallation. The full desktop cross build and installer artifacts are documented in [Windows packaging](../packaging/windows/README.md). Native installation/capture/ACL/lock/upgrade tests cannot be established by cross-compilation. Project installers are unsigned.

## Remaining acceptance

| Host | Viewer | Evidence / remaining gate |
| --- | --- | --- |
| Windows | Windows / Ubuntu | Native hardware tests pending |
| Physical Ubuntu Wayland window | Local Ubuntu iced process | Real portal→PipeWire→VP8→WebRTC→decode/display passed; separate-device lifecycle still pending |
| Ubuntu Wayland | Windows | Native Windows viewer pending |
| Virtual X11 | 1/5/10 local iced processes | Real WebRTC media and service lifecycle passed; physical X11/mixed-device acceptance pending |

Still required: denied/cancelled permission, source closure/minimization/protected content, display/DPI/hotplug changes, lock/UAC/sleep/wake, blocked multicast/manual-IP and blocked UDP behavior on physical machines, all OS pairings, clean physical installer/upgrade/uninstall tests, measured physical latency/text quality and a 30-minute multi-device lab test. Run each with WAN absent, then trace the full workflow again with WAN present. Attribute traffic to the app, excluding unrelated OS activity. Record actual hardware/topology, CPU/RSS, codec/profile, bitrate, decode/display FPS and a synchronized visual latency method. No unsupported capacity or completion claim is made.
