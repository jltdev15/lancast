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

## ADR-001: initial media transport

The implementation uses **VP8 elementary frames over a bounded TLS 1.3 TCP connection**, with versioned local signaling in the same connection. The specification lists WebRTC/Axum WebSockets as a preferred starting stack. This development implementation deliberately uses a different transport, so it must not be described as WebRTC.

Reason: the capture/encode/decode/display path can be tested with one shared encoder and explicit per-socket adapter confinement, without ICE gathering or a risk of alternate-interface/STUN/TURN candidates. Linux applies `SO_BINDTODEVICE` to both listening and outgoing sockets as well as binding the selected IPv4 address. Windows source uses the OS interface index, `IP_UNICAST_IF`, hardware adapter flags, and a fail-closed check for strong-host send/receive. Windows behavior remains unverified.

Tradeoff: TCP has head-of-line blocking. A 500 ms stalled host write closes that viewer's connection instead of accumulating unbounded application queues. This is not proof of a 500 ms end-to-end latency target. Kernel buffers and real LAN packet loss still need measurement. WebRTC/DTLS-SRTP remains the preferred future option if its ICE agent can be verified to enforce exactly the same interface/subnet rules. It is not implemented in this version.

One capture pipeline and one software VP8 encoder serve all viewers. Per-viewer traffic and TLS work grow with viewer count; encoded output is shared. The experimental cap is 10, default 5. Neither is a physical classroom capacity guarantee.

## Capture and rendering

- Ubuntu Wayland: ashpd ScreenCast create/select/start/open-PipeWire flow; monitor/window capabilities are queried; the OS chooser is authoritative. Cursor modes are queried where portal v2 supports them. No persistent restore token is requested. Keep the portal session and remote FD alive until stop.
- Ubuntu X11: continuous `ximagesrc`, desktop or an explicitly entered numeric XID. It is never used as an automatic Wayland fallback.
- Windows source: GStreamer `d3d11screencapturesrc capture-api=wgc`, primary monitor and D3D11 download. Windows window capture is disabled pending verification.
- Scale/color conversion/framerate limiting precede a low-latency software `vp8enc`. Profiles specify bounding boxes rather than promised capacity/latency.
- The receiver uses `appsrc → vp8dec → videoconvert → RGBA appsink`; stride-aware row copies feed iced's image handle. Tiny-skia provides a software renderer without a vendor-specific GPU requirement.
- Encoded and decoded delivery use latest-value watch channels. Source queue/appsink limits are one frame. Decoder input is bounded. Sequence gaps trigger waiting for a keyframe. Keyframes occur at most one nominal second apart. A late viewer starts at a fresh keyframe.

The local-process probe measured decoding substantially ahead of iced display updates. Font/window initialization, software rendering and virtual-desktop visibility may contribute; this is an inference, not a diagnosed cause. Smooth steady-state playback still needs profiling.

Pause gates encoder output and tears the running pipeline down to NULL, clearing transport/decoded imagery. Resume rebuilds the pipeline state with a new media generation and does not replay a queue. Stop closes the source/portal and returns to the same lobby. End invalidates every credential, closes peer tasks and removes discovery. Source EOS/error stops sharing. Linux ScreenSaver D-Bus state is checked when available; detected desktop locking, suspension/time jumps stop sharing and require explicit source selection. Windows lock/suspend detection requires further work/tests.

## Offline identity

A locally generated ECDSA certificate/private key is stored under protected per-user data. A first-time **inspection-only** TLS connection validates proof of private-key possession and returns the certificate fingerprint, then closes without sending application data. This inspection is unauthenticated and cannot establish trust itself.

The user compares the entire SHA-256 fingerprint with the host through a separate trusted channel. Only explicit approval persists a pin. All actual summary/join/media connections reconnect with that exact pin and verify TLS handshake signatures using rustls's ring provider. Changed pins fail; a separate inspection shows previous/current fingerprints and requires explicit approval. Certificate date/CA/DNS validation is replaced by this locally approved exact-identity pin, with no online revocation or public CA dependency. Discovery is not trusted.

## Storage and timing

SQLite schema version 2 creates admin, trust, sessions, participants, intervals and settings tables. A newer schema is rejected, not downgraded. UNIX data directories are mode 0700; secret files/database/CSV/logs are mode 0600. Windows currently relies on inherited per-user profile ACLs and needs an explicit ACL audit.

Attendance boundary snapshots carry monotonic instants and UTC timestamps. Approval/disconnection/reconnection/removal changes are queued under the same session mutex, then persisted by the actor before periodic checkpoints. Reconnect gaps create separate nonoverlapping intervals for the same participant ID. Durations use monotonic time; wall-clock changes can affect displayed/exported timestamps. On crash the last saved duration is retained and the session is marked interrupted, never silently extended to restart time.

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
