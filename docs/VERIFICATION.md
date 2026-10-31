# Verification report — 2026-10-31

Status: **development build verified on this machine; MVP acceptance incomplete**. No physical mixed-OS or clean-machine offline results are claimed.

## Environment

- Ubuntu 26.04.1 LTS amd64; physical desktop session is Wayland.
- Intel Core i5-1245U; `/proc/meminfo` reported 15,524,012 KiB total RAM.
- Rust/Cargo 1.99.1, locally provisioned under `.build`; rustfmt and Clippy installed locally.
- GStreamer system runtime 1.28.2; VP8 software codec. Development headers/pkg-config were extracted into `.build/sysroot` because the original machine had no Rust or development headers.
- Isolated Xvfb display `:94`, 1280×800×24, TCP X-server access disabled. A moving GStreamer test window was rendered into that X11 desktop, then the real X11 screen was captured by LANCast. This is not a screenshot slideshow or a substituted video source in the application.
- Host/viewer TCP sockets used the physical Wi-Fi interface `wlp0s20f3`, 192.168.100.68/24. Both endpoints were on this same machine; traffic need not traverse a radio/switch. This is not a two-device LAN measurement.
- iced used the tiny-skia software renderer. No GPU acceleration or latency measurement was claimed.

## Automated checks

The following commands completed successfully with the locally installed compiler (`cargo +stable` selects exactly Rust 1.99.1 here):

```bash
source scripts/env.sh
cargo +stable fmt --all --check
cargo +stable clippy --workspace --all-targets --offline --locked -- -D warnings
cargo +stable test --workspace --offline --locked
cargo +stable clippy -p lancast --features viewer-only --all-targets --offline --locked -- -D warnings
cargo +stable test -p lancast --features viewer-only --offline --locked
cargo +stable build -p lancast --offline --locked
cargo +stable build -p lancast --features viewer-only --offline --locked
```

Default workspace tests cover the actual service's unauthenticated host denial, admin setup/current-password verification/password change; Argon2 verification and cooldown; viewer-only permit denial; Unicode name validation; name/code/lobby/lock/cap rules; connection-bound credentials; removed/expired/ended credential rejection; locked-session reconnect; subnet/manual-endpoint policy; strict protocol version/field/size rejection; forbidden viewer media; schema/trust/crash recovery; CSV injection protection; and monotonic attendance intervals excluding reconnect gaps.

The regular suite intentionally skips three tests that require an explicitly allowed LAN/X11 environment. They were also run explicitly here:

```bash
cargo +stable test -p lancast-network --test secure_session --offline --locked -- --ignored --nocapture
env -u WAYLAND_DISPLAY DISPLAY=:94 cargo +stable test -p lancast \
  --offline --locked real_capture_session_preview_pause_resume_stop_and_attendance \
  -- --ignored --nocapture
```

Both network integration tests passed: scoped mDNS discovery/unregister, and TLS fingerprint inspection/mismatch denial, approval-gated media, pause clearing and removal. The actual desktop service integration passed explicit admin setup, lobby, viewer approval, real source preview without broadcasting, GoLive, pause/clearing, fresh-generation resume, source release, end, and attendance CSV. The source/lifecycle test runs a real X11 capture pipeline, not callback stubs. See the captured [network](verification/secure-session.txt) and [service](verification/live-lifecycle.txt) results.

These checks are not exhaustive fuzzing, every malformed-packet permutation, Windows validation, or long-session race/resource certification. Protocol 1 deliberately has no client-originated host-command variants.

## Separate-process real media probes

Reproduction with the locally extracted test tools:

```bash
source scripts/env.sh
Xvfb :94 -screen 0 1280x800x24 -nolisten tcp -ac
# In another terminal:
cargo +stable build -p lancast --examples --offline --locked
DISPLAY=:94 python3 scripts/run-media-probe.py 20 1
DISPLAY=:94 python3 scripts/run-media-probe.py 15 5
DISPLAY=:94 python3 scripts/run-media-probe.py 15 10
```

The runner creates a visible moving fixture on X11, a real capture/encode/TLS host process, and separate iced viewer processes. It checks process results and received/displayed media. Developer examples are separate from the installed application. The probe's random ephemeral admin/password and direct supplied test pin are fixture setup, not an app default account or production trust bypass.

| Run | Capture/encode observation | Viewer observation | Sampled peak RSS |
| --- | --- | --- | --- |
| 1 viewer, initial 20 s | 337 frames over 28.32 s including host startup/teardown margin; 11.90 FPS; 0.273 Mbps encoded payload | 242 received; 52 iced display updates | Host 68,960 KiB; viewer 89,840 KiB |
| 5 viewers, 15 s | 277 frames over 23.32 s; 11.88 FPS; 0.229 Mbps encoded payload | All five processes completed; about 171 received/viewer; 23–24 display updates | Host 69,592 KiB; viewers up to 89,880 KiB |
| 10 viewers, 15 s | 269 frames over 23.31 s; 11.54 FPS; 0.213 Mbps encoded payload | 161–162 received/viewer; 157–161 decoder callbacks; 16–17 display updates | Host 73,900 KiB; viewers up to 89,752 KiB |
| 1 viewer, traced 10 s | 217 frames over 18.32 s; 11.84 FPS; 0.241 Mbps; **1152×720** output preserved the 1280×800 source aspect ratio | 122 received; 121 decoded; 28 display updates | Host 68,264 KiB; viewer 89,660 KiB |

The host runs for an additional eight seconds, so its denominator differs from the viewer's. Bitrate is encoded payload per host stream, not all viewers' network throughput or TLS overhead. RSS was sampled every 250 ms and is not a leak proof. CPU utilization was not measured. These simple moving fixtures do not establish text readability, worst-case bitrate or real network capacity. Decoder callbacks and displayed updates are intentionally distinguished. Display counts can include startup/visibility/render scheduling effects; the cause has not been isolated.

The first ten-viewer fixture accidentally retained a cap of five. Excess requests were correctly denied; that run is **not** counted as a ten-viewer pass. The fixture cap was corrected to ten and the successful run above repeated. Structured [local results](verification/local-media-results.json) retain the successful observations.

## UI and runtime traffic inspection

The native welcome window was rendered and visually inspected using iced's own-window screenshot API in a separate QA example. [Screenshot](verification/welcome.png). No browser replacement or web asset was used.

A short separate-process X11 media workflow was traced with:

```bash
DISPLAY=:94 strace -f -e trace=connect,sendto -s 80 \
  -o .build/runtime-network.trace python3 scripts/run-media-probe.py 10 1
```

The filtered trace contained a connection to the selected numeric LAN address only; no public IP/DNS/STUN/TURN/HTTP connection was observed in that sample. [Endpoint summary](verification/network-trace-summary.txt). Local UNIX/Netlink connections are distinct from IP traffic. This was run with WAN available, not physically disconnected. It does not cover all main-app setup/discovery/reconnect/export workflows and is not a complete offline traffic certification.

## Packaging checks

Full and viewer-only Linux binaries were compiled separately and packaged by `packaging/ubuntu/build-deb.sh`. Package metadata/file contents were inspected and binaries linked against the available system runtimes. They are unsigned development packages targeting Ubuntu 26.04 amd64. No OS install or firewall change was performed on the user's machine. The packages have no maintainer script that downloads dependencies.

A complete offline dependency bundle and a disconnected clean-machine installation were **not** produced/tested. Windows installer configuration is present but no Windows binary/installer was built or signed here.

## Physical acceptance matrix

| Host | Viewer | Result |
| --- | --- | --- |
| Windows | Windows | Pending: no native Windows device/toolchain/runtime |
| Windows | Ubuntu | Pending |
| Ubuntu Wayland | Windows | Pending |
| Ubuntu Wayland | Ubuntu | Pending: interactive source permission and physical viewers |
| Physical Ubuntu X11 | Windows/Ubuntu | Pending |
| Virtual X11 on this Ubuntu machine | Separate local iced processes | Real media/lifecycle checks passed; not physical interoperability |

Still pending: denied/cancelled portal permission; windows/monitor source closure/minimization/protected content; monitor/DPI/resolution changes; lock/sleep/wake; blocked multicast with manual IP working; blocked direct media; alternate-interface/firewall edge cases; multi-device capacity; long resource cleanup cycling; and clean-machine packaging.

## Required 30-minute and offline procedures

For each physical OS pairing, install the matching runtime/package with WAN disconnected. Create/pair/join/approve a named viewer and verify actual screen content. Exercise pause/resume/stop, lock/full/removed states, disconnect during approval and after admission, revocation, host restart, and stale-image clearing. Repeat source/session cycles while sampling CPU/RSS/thread count. Confirm no accumulating listeners, PipeWire sessions, tasks or frame queues.

Then run at least 30 minutes with 1, 5 and 10 **separate devices** as equipment permits. Record OS/desktop/CPU/GPU/NIC, topology/link speed, codec/profile, acceleration status, per-process CPU/RSS, actual bitrate, decoded/displayed FPS and errors. Use a documented synchronized screen clock or high-speed camera method for end-to-end latency; do not infer it from encode FPS or a socket timeout. If testing larger classes, report those separate measured limits rather than extrapolating local process counts.

For offline verification, capture traffic attributable to the app while exercising startup, discovery, local setup/login/password change, pairing/join/approval, sharing, reconnect, export, history deletion and shutdown. Run once with WAN disconnected and once with WAN available. Separate unrelated OS background traffic. Verify only selected-subnet TCP and selected-interface mDNS; no public DNS/STUN/TURN/HTTP, public relay or runtime asset/plugin fetch. Finally install/upgrade/uninstall on clean, disconnected target images using only the supplied bundle. These required acceptance items remain pending.
