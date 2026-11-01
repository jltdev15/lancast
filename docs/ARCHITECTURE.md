# Architecture and decisions

## Process composition

`apps/desktop` composes the native iced UI and a background service actor. The UI sends bounded commands and reads snapshots/latest RGBA frames. Capture, password hashing, SQLite work and socket operations run away from the UI thread. A separate Tokio runtime owns network tasks. The runtime has no host administrator endpoints on the LAN.

| Module | Responsibility |
| --- | --- |
| core | Typed session/participant IDs; admin permits; Argon2; state machine; admission, expiry, reconnect and LAN policy |
| protocol | Strict versioned control messages and length limits |
| network | Adapter selection, interface binding, TLS pairing, framed transport, mDNS, peer lifecycle |
| media | Capture backends, portal/PipeWire lease, VP8 encoder and decoder, latest-frame delivery |
| storage | SQLite migrations, credential hash, trust pins, sessions, attendance, retention and local logs |
| desktop | Application service commands, views, source preview, diagnostics and shutdown |

A process lock prevents concurrent users of one data directory. A second instance requires a distinct directory. Starting the app marks unclosed stored sessions/intervals interrupted; it never restores admissions or capture.

## ADR-002: WebRTC media and local pinned signaling

Protocol 2 replaces the initial development TLS media transport with **VP8 over WebRTC DTLS-SRTP**. Pinned TLS 1.3 carries only bounded, typed local signaling; there is no public signaller, HTTP server, remote-control data channel or media-over-TLS fallback. Older protocol-1 clients are incompatible.

`webrtc` 0.17.1 provides ICE, DTLS, SRTP and RTP/RTCP. This retains GStreamer's proven capture/codec path while exposing the actual UDP socket through a small constrained `Conn` implementation. The compatible transitive SCTP version is locked at 0.17.1 because 0.17.2 adds a configuration field incompatible with this release. Newer WebRTC versions exist; this is a deliberate compatible pin.

Only operationally up physical adapters are eligible; the liveness poll checks link state as well as address/subnet. Both TCP and UDP bind the selected private IPv4 address/interface. Linux uses `SO_BINDTODEVICE`; Windows uses hardware-adapter filtering, strong-host checks and `IP_UNICAST_IF`. ICE is UDP4/host-only, mDNS ICE is disabled, the server list is empty, and UDP allocation is bounded to 49152–49215. SDP validation also rejects every remote candidate outside the exact admitted TLS peer IP and this range, including other private interfaces, hostnames, relays and server-reflexive candidates. Public DNS/STUN/TURN is unnecessary. ICE/RTCP feedback is allowed; viewer-originated video, audio and data channels are forbidden.

Admission and Sharing authorize one send-only host / receive-only viewer peer per participant and media generation. The pinned TLS exchange binds its SHA-256 DTLS fingerprint to that participant/session. Pause/stop/removal/end drop the media peer; stale-generation delivery is gated before publishing. RTP loss or reordering discards the incomplete VP8 frame and waits for a keyframe. A peer does not accumulate video queues. Actual UDP reception/transmission is restricted again at the socket boundary.

One capture source and one software VP8 encoder serve all viewers. Shared encoded frames fan out to per-viewer RTP/SRTP transports. Bandwidth/encryption grow with viewer count. The experimental cap is 10, default 5; neither is a physical classroom capacity guarantee. No measured end-to-end latency claim is made.

## Capture and rendering

- Ubuntu Wayland: ashpd ScreenCast create/select/start/open-PipeWire flow; monitor/window capabilities are queried; the OS chooser is authoritative. Either a nonempty `WAYLAND_DISPLAY` or `XDG_SESSION_TYPE=wayland` selects this backend, including an XWayland UI in a Wayland session. Explicit X11 test displays set their session type accordingly. Cursor modes are queried where portal v2 supports them. No persistent restore token is requested. Keep the portal session and remote FD alive until stop.
- Ubuntu X11: `ximagesrc` for the desktop; a local Unix `x11rb` window reader feeds bounded GStreamer appsrc for an explicit numeric XID. Typed X11 failures stop window capture on close/unmap without Xlib process termination or root-window substitution. Standard 24/32-bit TrueColor RGB masks are required; other visuals are rejected. XFixes supplies the optional embedded pointer. It is never used as an automatic Wayland fallback.
- Windows source: GStreamer `d3d11screencapturesrc capture-api=wgc`, primary monitor and D3D11 download. Basic native Windows hosting with Ubuntu playback is user-confirmed; Windows window capture is disabled pending verification.
- Native source negotiation is isolated from scaling by a bounded appsink/appsrc bridge; fixed output dimensions are calculated from real source caps, preserving aspect ratio without upscaling. This avoids PipeWire negotiation overflow from unbounded aspect ratios. Scale/color conversion/framerate limiting precede a low-latency software `vp8enc`. Profiles specify bounding boxes rather than promised capacity/latency.
- The receiver uses `appsrc → vp8dec → videoconvert → RGBA appsink`; stride-aware row copies feed iced's image handle. Tiny-skia provides a software renderer without a vendor-specific GPU requirement.
- Encoded and decoded delivery use latest-value watch channels. Source queue/appsink limits are one frame. Decoder input is bounded. Sequence gaps trigger waiting for a keyframe. Keyframes occur at most one nominal second apart. A late viewer starts at a fresh keyframe.

In 0.2.6, encoded-frame watch changes wake the desktop actor immediately; the 40 ms timer remains for housekeeping. Polling media only on that timer skipped VP8 deltas at 25 FPS and caused keyframe waits. The shared 30 ms UI cadence leaves headroom for the 25 FPS profile. Admission/state/generation checks and latest-frame bounds still apply. [Current performance measurements and scope](PERFORMANCE.md).

Optimized one-viewer X11 playback displayed 230 of 230 decoded frames in a 20-second run; debug builds update iced substantially more slowly. Benchmark evidence is in the verification report. Physical latency/text-readability and larger-device performance still require measurement.

Pause gates encoder output and tears the running pipeline down to NULL, clearing transport/decoded imagery. Resume rebuilds the pipeline state with a new media generation and does not replay a queue. Stop closes the source/portal and returns to the same lobby. End invalidates every credential, closes peer tasks and removes discovery. Source EOS/error stops sharing. Linux ScreenSaver D-Bus state is checked when available; detected desktop locking, suspension/time jumps stop sharing and require explicit source selection. Windows queries the input desktop and stops on a secure/inaccessible desktop; suspension/time jumps also stop sharing. These Win32 paths compile but need native lock/UAC/sleep tests.

On Linux, portal Session `Closed` is monitored independently of pipeline errors. The subscription is established before source selection/start; revocation also releases a paused capture whose NULL pipeline cannot report PipeWire loss. Resume rejects a revoked lease. The listener belongs to the portal lease and is aborted on stop, cancellation or drop. This fixes the paused-state cleanup failure found by the physical Ubuntu revocation test in 0.2.2.

## Offline identity

A locally generated ECDSA certificate/private key is stored under protected per-user data. A first-time **inspection-only** TLS connection validates proof of private-key possession and returns the certificate fingerprint, then closes without sending application data. This inspection is unauthenticated and cannot establish trust itself.

The user compares the entire SHA-256 fingerprint with the host through a separate trusted channel. Only explicit approval persists a pin. All actual summary/join/media connections reconnect with that exact pin and verify TLS handshake signatures using rustls's ring provider. Changed pins fail; a separate inspection shows previous/current fingerprints and requires explicit approval. Certificate date/CA/DNS validation is replaced by this locally approved exact-identity pin, with no online revocation or public CA dependency. Discovery is not trusted.

## Storage and timing

SQLite schema version 2 creates admin, trust, sessions, participants, intervals and settings tables. A newer schema is rejected, not downgraded. UNIX data directories are mode 0700; secret files/database/CSV/logs are mode 0600. Windows installs a protected DACL for the current token user, LocalSystem and Administrators, with inheritable directory permissions and explicit protection on private files/database. Failures stop storage initialization. A native ACL audit remains required.

In 0.2.7, interval timing changes are staged until database commit, event acknowledgements follow successful writes, recovery and retention-policy changes are transactional, and CSV replacement follows a complete private temporary-file write. Attendance write errors stop capture and close the session independently of final persistence. Startup refuses corrupt/incomplete identities or databases without resetting them. [Fault tests and GUI audit](STORAGE_AND_OFFLINE_AUDIT.md).

Attendance boundary snapshots are bounded to 256 queued events; a backlog ends the session rather than silently continuing without records. The owning service actor drains and saves them continuously. Low-level integration callers must do the same. Snapshots carry monotonic instants and UTC timestamps. Approval/disconnection/reconnection/removal changes are queued under the same session mutex, then persisted by the actor before periodic checkpoints. Reconnect gaps create separate nonoverlapping intervals for the same participant ID. Durations use monotonic time; wall-clock changes can affect displayed/exported timestamps. On crash the last saved duration is retained and the session is marked interrupted, never silently extended to restart time.

General diagnostic logs contain fixed event codes and UTC only. Two 1 MiB archives rotate locally. They do not contain participant names, frames, passwords, tokens or access codes. Attendance is intentional local personal data with a configurable manual/30/90-day retention policy. CSV values are quoted and spreadsheet formulas neutralized.

## Dependency evidence

Official documentation was reviewed on 2026-10-31, and Cargo resolved the compatible set recorded in Cargo.lock. GStreamer runtime on the development machine is 1.28.2; newer upstream stable releases exist, so runtime and Rust-binding versions are distinguished.

- [iced 0.14 application API](https://docs.rs/iced/0.14.0/iced/application/index.html)
- [GStreamer Rust bindings](https://docs.rs/gstreamer/0.25.4/gstreamer/)
- [ashpd ScreenCast API](https://docs.rs/ashpd/0.13.13/ashpd/desktop/screencast/index.html)
- [Windows GStreamer capture properties](https://gstreamer.freedesktop.org/documentation/d3d11/d3d11screencapturesrc.html)
- [Microsoft IPv4 socket options](https://learn.microsoft.com/en-us/windows/win32/winsock/ipproto-ip-socket-options)
- [mdns-sd](https://docs.rs/mdns-sd/0.21.6/mdns_sd/)
- [Argon2 0.5.3](https://docs.rs/argon2/0.5.3/argon2/)

Additional official references: [WebRTC Rust](https://docs.rs/webrtc/0.17.1/webrtc/), [SettingEngine](https://docs.rs/webrtc/0.17.1/webrtc/api/setting_engine/struct.SettingEngine.html), [Microsoft token API](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-gettokeninformation), [input desktop API](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-openinputdesktop), [official Windows GStreamer MSI distribution](https://gstreamer.freedesktop.org/data/pkg/windows/1.26.11/msvc/).

The X11 window boundary was changed after an actual close-window test terminated the process in Xlib. [Upstream ximagesrc source](https://raw.githubusercontent.com/GStreamer/gstreamer/1.28.2/subprojects/gst-plugins-good/sys/ximage/gstximagesrc.c) also shows a missing-XID path that can select the root window. The window reader checks the chosen drawable every frame, caps native buffers at 64 MiB, propagates unavailable/unmapped errors, and never chooses another drawable. The X11 desktop and Wayland pipelines retain their existing capture backends.
