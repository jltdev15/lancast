# LANCast — Complete Development Prompt

Copy this entire document into your coding agent. The instructions below are for building the application, not merely designing a mockup.

## 1. Your role and assignment

Act as a senior Rust desktop engineer with experience in iced, real-time video, Windows capture, Ubuntu Wayland/X11, local networking, and desktop packaging.

Build a functional cross-platform desktop application for **Windows and Ubuntu** that lets an authenticated administrator host a session and broadcast their screen to multiple computers on the same LAN. Clients enter their full names, join an active session, and watch. They cannot control the host computer.

Use **Rust + iced** for application logic and native UI. Use proven media libraries rather than writing codecs or encryption from scratch. The application must work with the internet disconnected and must not contact internet services during normal operation or installation from the supplied offline package.

App name: **LANCast**. Keep branding configurable so the name can change later.

Do the implementation in the repository provided. If starting from an existing repository, inspect its structure and preserve unrelated work. If starting from an empty directory, create the project. Do not replace this desktop application with a browser app, Electron, Tauri, GTK UI, or a cloud service.

## 2. Product purpose and boundaries

Primary scenario: a teacher or presenter shares a monitor or application window with students or viewers in a computer laboratory. Windows and Ubuntu computers may be mixed in the same room.

Core product rules:

1. One host broadcasts to multiple viewers.
2. The host computer also runs the local session server; no separate server appliance is required.
3. Hosting requires local administrator authentication.
4. A session must exist before anyone can join it.
5. Clients discover active sessions automatically or connect using the host's LAN IP and port.
6. Every participant must supply a full name before admission.
7. The host sees participant names and computer connection details.
8. Clients only view the shared screen. Do not implement remote keyboard, mouse, shell, clipboard, or filesystem control.
9. All application discovery, signaling, authentication, and media traffic stays within the configured LAN scope.
10. Authentication, storage, session operation, and playback work offline.
11. Both operating systems can host and view. Ubuntu must support Wayland and X11 within an explicitly tested compatibility matrix.

Do not add microphones, cameras, recording, file transfer, client screen monitoring, multi-presenter conferencing, or a web viewer to the first release. Keep interfaces extensible for future additions without implementing them prematurely.

## 3. Working approach

Work autonomously on routine implementation choices. Ask only when a missing decision prevents correct implementation or would materially change scope. Record reasonable assumptions in the project documentation and proceed.

Before choosing dependencies, verify current stable releases and APIs using official crate documentation, project repositories, GStreamer documentation, Microsoft documentation, and XDG Desktop Portal/PipeWire documentation. Pin a compatible dependency set and commit Cargo.lock. Do not invent crate APIs or assume examples from a different iced release will compile.

The first major technical milestone is a **real screen capture → encode → LAN transport → decode → iced display** prototype. Resolve this before investing heavily in visual polish.

Implement in runnable increments. Continue beyond planning and scaffolding. Do not label simulated video, screenshot slideshows, mock participants, or placeholder callbacks as complete features. If a platform or hardware test cannot run in the current environment, state exactly what was and was not verified and provide reproducible verification steps.

Keep a concise implementation plan and update it as work progresses. Do not repeatedly ask for confirmation between milestones already authorized by this prompt.

## 4. Roles and deployment

Use one codebase and a unified application with two entry actions:

- **Host Session** — requires an existing local admin account and login.
- **Join Session** — does not require creating an admin account.

Provide a supported **viewer-only deployment profile** for student computers. Hide host setup in that profile and enforce the restriction in the application/service layer, not only in navigation. Do not use a freely editable UI preference as the only protection against accidental host activation.

Be explicit about the trust boundary: local admin authentication protects hosting on an installation. It does not prove that a host is an institution-approved teacher. A user with OS administrator access can replace software or alter local configuration. Institution-wide host authorization would require additional provisioning and is outside the MVP.

Normal operation must not require running the app as root or Windows Administrator. Installation and narrowly scoped firewall setup may require OS elevation through the normal installer workflow.

Initially allow **one active hosted session per application instance**. Multiple hosts may independently advertise sessions on the same LAN. Disable hosting and joining another session simultaneously in the initial release to keep lifecycle handling predictable.

## 5. User experience

Design a clean, readable interface with clear primary actions, generous spacing, a large usable viewer area, and minimal decorative cards or shadows. Use normal desktop window controls, keyboard navigation, accessible contrast, high-DPI scaling, and clear error messages. Bundle fonts/assets or use system resources; never load web assets.

Required views:

1. Welcome / role selection.
2. Local admin setup, when hosting is enabled and no account exists.
3. Admin login.
4. Host dashboard with local address, selected adapter, available app clients, and session controls.
5. Create session form.
6. Source selection and preview.
7. Active host session with participant list and stream controls.
8. Session browser and manual-IP connection.
9. Join form with full name and conditional access code.
10. Waiting room / waiting for screen share.
11. Viewer with fullscreen, fit, zoom, and leave controls.
12. Settings and diagnostics.
13. Local session history and attendance export.

Explicit UI states must include: loading, no network, no sessions, discovery unavailable, connection refused, approval pending, access denied, session full, session locked, sharing paused, sharing stopped, reconnecting, removed by host, session ended, capture permission denied, unsupported codec, and incompatible protocol version.

Use readable user-facing explanations. Place detailed diagnostic information in an expandable panel or log, not the main user flow. Never show a frozen frame as if it were still live.

## 6. Admin authentication

- Create the first local admin account through an explicit setup flow. There must be no default admin password.
- Store salted **Argon2id** password hashes with documented parameters; never plaintext or reversible password storage.
- Support login, logout, and password change with current-password verification.
- Rate-limit repeated login attempts and avoid revealing sensitive credentials in logs.
- Keep host privileges behind a service-layer authorization boundary.
- Do not expose administrator login/setup/password-change routes to LAN clients. Prefer in-process admin commands; if a local IPC/API is used, secure it independently and restrict its exposure.
- Keep secrets and private keys in OS-appropriate protected application storage with appropriate file permissions/ACLs.
- No online account, email verification, email recovery, or internet authentication provider.
- Do not add an insecure password-reset endpoint. Document the consequence of losing local credentials and a deliberate local recovery/reprovisioning procedure, including any data loss or loss of trust it causes.
- A session access code is different from the admin password. Never reuse or transmit the admin password as a session secret.

## 7. Network scope and strict offline operation

Let the host select a physical LAN interface when multiple adapters exist. Show adapter name, local address, and subnet. Prefer a suitable Ethernet/Wi-Fi interface; do not silently advertise on VPN, virtual, public, or unrelated adapters.

For the MVP, define the allowed network scope as the selected directly connected LAN subnet. Support IPv4 first if that reduces risk. Explicitly disable/reject unsupported IPv6 paths instead of leaving a bypass. If implementing IPv6, correctly handle interface scope and apply equivalent allowlist rules.

Requirements:

- Bind the local session service to the selected LAN address rather than all interfaces.
- Restrict incoming peers and outgoing media destinations to the allowed interface/subnet. Apply equivalent constraints to discovery, signaling, and media.
- For clients, verify the selected host address is reachable through an allowed local interface; manual-IP entry must not bypass LAN policy.
- Constrain ICE gathering and candidate acceptance to the selected LAN scope. Do not assume disabling STUN alone prevents VPN or alternate-interface candidates.
- Disable all public STUN/TURN settings and public relay fallbacks. Audit GStreamer element defaults: some WebRTC elements may have a public STUN server preconfigured.
- Use local signaling only. Do not enable a bundled external signaller, demo web server, or remote-control channel accidentally.
- Do not implement UPnP/NAT-PMP, automatic router port forwarding, telemetry, crash uploads, internet update checks, license activation, external time lookup, or external asset fetching.
- Operate using numeric LAN addresses and local service discovery without requiring public DNS.
- Use a documented, bounded media port range when supported. If the selected backend cannot enforce it, document actual behavior and provide precise firewall guidance rather than claiming fixed ports.
- Detect adapter loss/address changes. Stop or explicitly restart hosting with invalidated connections and a refreshed advertisement. Never continue on another interface silently.

Use encrypted signaling and encrypted media even on LAN. Generate a local host certificate and private key. Support offline trust establishment through a user-confirmed fingerprint or equivalent pairing workflow. For first-time connections, show the fingerprint on both host and client so it can be compared out of band. Remember approved host identities. A changed certificate must prompt a clear trust-change warning and require deliberate reapproval; never silently disable certificate verification.

Discovery metadata is unauthenticated and cannot establish host trust. Authenticate the connection before accepting session claims or granting media access. A displayed or advertised fingerprint alone is not independent verification.

Document the threat-model limit: LAN restrictions govern this application's communication. They cannot prevent an authorized viewer from recording their display or a separate device/software from relaying content elsewhere.

## 8. Discovery and available computers

Use **mDNS/DNS-SD**, preferably through `mdns-sd`, to advertise host services and discover sessions. A proposed service type is `_lancast._tcp.local.`; verify valid naming and length restrictions.

Host service metadata may include protocol version, app version, host display name, session identifier, session title, state, and whether a code/approval is required. Keep metadata small and public-safe. Do not advertise passwords, session access tokens, or participant full names.

Only sessions in joinable lifecycle states should be presented as available. Locked sessions can appear with an explicit locked status but must not accept new joins. Remove stale records using TTL/liveness handling and explicitly unregister when a session ends. A service can advertise a locked/read-only state during a session; discovery is never authorization.

Clients running the app may optionally announce limited presence on the selected LAN so the host can show **Available app clients** before they join. Presence must be scoped to the app/network, bounded by a liveness timeout, and configurable. This feature must not trigger screenshots or monitoring of client desktops.

Distinguish available app clients from admitted participants. Do not claim to list every network device. Computers without the app, asleep, or isolated by the network may be invisible. Do not add broad subnet scanning as a substitute.

Provide **Connect using IP address and port** when multicast discovery is blocked. Support ordinary host:port input and show clear validation. A session code by itself is not a globally resolvable address; discovery or a host address is still needed.

Explain that guest Wi-Fi isolation, VLAN boundaries, firewalls, or blocked multicast can prevent discovery or direct streaming. Manual IP helps when discovery alone is blocked; it cannot bypass client isolation or a blocked media path.

## 9. Session lifecycle and joining

Host inputs:

- Session title, required, with a reasonable length limit.
- Optional description.
- Optional randomly generated session access code.
- Approval required toggle; default on for classroom use.
- Configurable maximum participants, subject to measured device/network limits.
- Initial stream quality profile.

Recommended lifecycle:

`Created → Lobby → Sharing ↔ Paused → Lobby → Ended`

Locking is an independent admission flag, not a replacement for media state. Define allowed transitions explicitly in code and documentation.

- A created session becomes discoverable when the host opens its lobby.
- Admission is possible in Lobby, Sharing, or Paused unless locked/full.
- Admitted users see a waiting screen until the host starts sharing.
- Creating a session must never begin capture automatically.
- Start sharing requires an intentional source selection and any OS permission.
- Pause immediately replaces the viewer image with a neutral paused screen and stops forwarding screen content. Drop pending frames that could leak while paused.
- Resume must not replay a backlog of old frames; request fresh/key frames as needed.
- Stop sharing releases capture resources, clears viewers, and returns to Lobby while keeping the session alive.
- End session stops capture/media, invalidates admissions/tokens, disconnects clients, closes session listeners as appropriate, finalizes attendance, and removes advertisements.
- Closing/logging out of the host while a session is active must offer a deliberate end-session workflow. Host crash/power loss is handled by client timeouts.
- On restart after a crash, previous sessions are marked interrupted; never automatically resume screen capture or admit old tokens.

Client joins:

1. Discover or manually locate the host.
2. Establish/verify host trust over encrypted signaling.
3. Select the intended active session.
4. Enter full name and conditional access code.
5. Submit a join request.
6. Wait for host approval when enabled.
7. Receive a short-lived, session-scoped admission credential.
8. Negotiate and receive media only after admission.

Validate names without assuming every person has exactly two space-separated words. Support Unicode, trim whitespace, reject empty/control-character-only values, enforce a reasonable maximum, and safely render untrusted names. Full name entry is self-reported identity, not verified identity.

Handle duplicate display names by showing a short participant identifier or computer name. Do not merge two people merely because their names match.

Rate-limit code attempts and pending join requests. Keep session codes out of discovery advertisements and ordinary logs. Require server-side checking on every admission path.

## 10. Participants and reconnection

Show participants with full name, computer name, LAN IP, OS if supplied, join time, current status, and available connection-quality information. Mark computer name/OS as client-reported metadata; they are not a trustworthy hardware identity.

Support:

- Approve/reject requests.
- Remove participant and immediately revoke their media/signaling access.
- Lock/unlock new admission.
- Enforce the participant limit atomically under concurrent joins.
- Heartbeats and stale/disconnected detection.
- Automatic reconnection with bounded exponential backoff and cancellation.
- A short reconnect grace period that preserves identity only with a valid reconnect credential.

Generate a local random installation identifier if useful, but do not collect MAC addresses or hardware fingerprints. Installation IDs are not proof of identity and can be changed. Do not promise permanent bans based solely on an ID/IP/name. A removed viewer must not reconnect using the revoked token; a new admission request remains subject to host policy.

Locking blocks new admissions; it may permit previously admitted clients to reconnect within their grace period if their token remains valid. Document that rule. Revocation, expiration, or ending a session always overrides reconnect eligibility.

When the host disappears, show Reconnecting and clear stale imagery with a visible connection-lost state. After the bounded retry window, return to the session browser with a useful explanation. Never silently connect to a different host with a similar session title.

## 11. Screen capture

Create a capture abstraction with platform-specific backends.

**Windows:** use Windows.Graphics.Capture or an appropriate supported high-performance desktop capture backend. Support monitor capture first, then application-window capture where verified. Handle source closure, permissions, minimized windows, unsupported/protected content, DPI, and display changes gracefully.

**Ubuntu Wayland:** use XDG Desktop Portal ScreenCast with PipeWire. Respect the OS source selection/permission flow and portal lifecycle. The OS chooser may be the authoritative monitor/window selector. Do not assume X11 capture works through XWayland or silently require switching to X11. Use available portal interface versions/features; do not assume every desktop supports the newest API.

**Ubuntu X11:** use an appropriate X11 capture backend with the same application-level interface.

Do not choose a screenshot-only library as the production video strategy without demonstrating sustained capture, permission handling, acceptable latency, and stable CPU/memory use on the target desktops.

Expose supported capture capabilities accurately. If a backend cannot capture individual windows, disable that option with an explanation instead of pretending support.

Host controls: select source, preview, start, pause, resume, stop, and optionally switch source. If source switching cannot be seamless, implement an explicit stop/select/restart sequence.

Preserve aspect ratio. Make cursor visibility configurable where supported. Show a clear sharing indicator and an always-reachable Stop Sharing action. Warn when the shared display contains the viewer/preview window and may produce a mirror effect; avoid large recursive previews by default.

When a source disappears or permission is revoked, clear viewers and enter an explicit stopped/error state rather than streaming another source automatically. On OS lock/suspend, stop/clear sharing where the platform allows detection and require an explicit safe resume policy.

## 12. Media architecture

Preferred starting stack:

| Concern | Preferred choice |
| --- | --- |
| Native UI | iced |
| Async orchestration | Tokio |
| LAN session service | Axum with authenticated TLS WebSockets |
| Discovery | mdns-sd |
| Capture, encode/decode, transport plumbing | GStreamer through Rust bindings |
| Media transport | WebRTC with local host candidates and local signaling |
| Local persistence | SQLite through a suitable Rust crate |
| Password hashing | Argon2id |
| Structured diagnostics | tracing and local rolling logs |

Verify interoperability and packaging before finalizing dependency versions. Prefer GStreamer `webrtcbin` when custom admission/signaling control is needed, or a proven `webrtcsink` integration that preserves all authentication, offline, and view-only constraints. Do not expose a demo signaling server that bypasses the app's join flow.

Use a negotiated codec supported by both installations. Evaluate H.264 and VP8 using actual plugin availability, hardware acceleration, CPU load, screen text quality, licensing, and redistribution requirements. Include a tested software fallback. Do not require one GPU vendor or download a codec at runtime.

Preferred pipeline:

Host: selected screen/window → capture → optional scale/color conversion → encode → authorized per-viewer encrypted media transport.

Client: authorized encrypted transport → decode → bounded latest-frame delivery → iced rendering.

Capture once where possible. Share encoded output when the chosen transport/quality strategy supports it; do not assume a multi-consumer sink automatically uses one encoder. Measure actual encoder/session behavior. If encoding separately for every viewer, document resource growth and enforce a measured limit.

WebRTC transport is bidirectional for connection negotiation and feedback even though screen content is one-way. Permit required ICE/RTCP/acknowledgment traffic. Prevent client-originated media and remote-control functionality at the application boundary.

Do not enable remote navigation/control data channels or input injection. A viewer may only send narrowly defined session/health messages.

Use bounded queues and discard stale frames under load. A slow viewer must not stall the capture loop or every other viewer. Avoid accumulating latency through unbounded frame queues. Late joins/rejoins need a decodable fresh keyframe. Handle packet loss, decoder errors, codec changes, and renegotiation cleanly.

Drive iced updates from appropriate subscriptions/tasks/channels compatible with the pinned version. Start with a correct frame rendering path and optimize to GPU textures/custom primitives only when measurement justifies it. A shader-only solution must include a practical fallback or accurately state renderer requirements. Do not block the UI thread with capture, hashing, encoding, decoding, database work, or synchronous network I/O.

## 13. Performance and capacity

Initial proposed profiles, to be tuned from real tests:

| Profile | Resolution limit | Frame rate | Intended use |
| --- | --- | --- | --- |
| Low bandwidth | 1280×720 bounding box | 10–15 FPS | Slides and modest LANs |
| Balanced, default | 1280×720 bounding box | 15–20 FPS | Classroom presentations |
| High clarity | Up to 1920×1080 | 20–30 FPS | Stronger hosts and wired networks |

These are targets, not capacity promises. Preserve source aspect ratio and avoid unnecessary upscaling. Make bitrate bounded and configurable through sensible profiles; do not lock requirements to an untested number.

Aim for readable text and interactive presentation latency. Set a provisional target of roughly 500 ms or less in Balanced mode on a healthy wired LAN, then report measured results with the actual hardware/network. Do not claim a target is met without measurement.

Direct unicast bandwidth scales with viewers: 30 clients at 2 Mbps each is about 60 Mbps of host outgoing video traffic before overhead. CPU/GPU costs may also grow per client. Gigabit Ethernet is preferred for a lab. Do not advertise unlimited viewers or guaranteed 30/50-client capacity.

Benchmark 1, 5, and 10 viewers first; then test larger counts as equipment allows. Distinguish real separate-device tests from multiple local client processes and headless simulations. A configurable cap is not a tested capacity rating.

Keep multicast media, SFU/relay deployment, and advanced shared-encoding optimization as future scaling options, not MVP prerequisites. mDNS multicast discovery does not imply multicast video transport.

## 14. Protocol and authorization

Define versioned Rust protocol types shared by host/client. Use a compact, bounded serialization format suitable for control messages. JSON is acceptable for the first version if messages are validated and size-limited.

Specify envelopes with protocol version, message type, request ID when useful, session ID, and typed payload. Proposed message groups:

- Host/session summary request and response.
- Join request, pending, accepted, rejected.
- Session-scoped admission and reconnect credentials.
- WebRTC offer, answer, and ICE candidate exchange.
- Heartbeat and connection health.
- Sharing started, paused, stopped, source unavailable.
- Participant removed, session locked, session ended.
- Structured errors with stable error codes and readable explanations.

Define which messages are accepted before trust establishment, before admission, and after admission. Do not distribute SDP/media access to unapproved clients. Bind signaling and media negotiation to the same admitted participant/session. Do not let a client choose an arbitrary participant ID to impersonate someone else.

Control messages must be length-limited, validated, rate-limited where appropriate, and handled without panics. Reject unsupported versions with an explicit compatibility message. Never log secrets or full private SDP/candidate payloads unnecessarily.

Keep host administration in-process or in a separate authenticated local channel. LAN client protocol must not include usable methods for changing admin settings, starting capture, removing others, or ending sessions.

## 15. Local data and privacy

Store data under OS-standard per-user app directories, not the installation directory. Use schema migrations and a documented data layout. SQLite is local storage, not a network-shared database.

Suggested persistent entities:

- Admin account: ID, username, password hash, created/updated timestamps.
- Host identity: installation ID and protected certificate/key references.
- Trusted hosts: host identity, approved fingerprint, last seen.
- Session history: ID, title, host display name, start/end timestamps, final status, chosen profile.
- Participants: session ID, participant ID, display name, reported computer metadata, first admission.
- Connection intervals: participant ID, connected/disconnected timestamps and reason, supporting reconnects without duplicate attendance rows.
- Settings: deployment role/profile, adapter preference, stream profile, participant cap, presence setting, local retention choice.

Keep live admission/reconnect secrets in memory unless there is a justified protected persistence requirement. Ending/restarting a session must invalidate them regardless of stored history.

Use UTC timestamps internally and local display formatting. Use monotonic time for heartbeat deadlines and active duration measurement. Document how wall-clock adjustments affect history timestamps. Persist accumulated attendance intervals safely enough to mark interrupted sessions honestly.

The host can export attendance to CSV: session title/ID, participant full name, computer name, IP if retained, first join, last leave, connected duration, and final status. Avoid double-counting overlapping intervals. Properly quote CSV and neutralize spreadsheet formula injection from untrusted names/fields.

Support deleting local history and explain retained participant information. Do not store screen frames, video recordings, or participant names in general diagnostic logs. Rotate logs and redact secrets. Attendance records are intentional local records and should follow the configured retention policy.

## 16. Diagnostics and resilience

Diagnostics should show:

- App/protocol version and deployment profile.
- Selected LAN adapter/address/subnet.
- Discovery status.
- Session signaling address/port and actual media port policy.
- Capture backend and permission status.
- Selected codec and acceleration/fallback status.
- Viewer count and measured FPS/bitrate/latency when available.
- Actionable failures such as blocked discovery, blocked direct media, missing runtime/plugin, or unsupported capture backend.

Only report measurements you actually collect. Do not render invented quality bars or latency values.

Handle port collisions, missing plugins, unavailable hardware encoder, denied capture, source closure, a full session, malformed input, repeated join attempts, host crash, disconnect/reconnect, OS sleep/wake, and network changes.

Apply cancellation and graceful shutdown across background tasks. Release portal sessions, GStreamer pipelines, sockets, mDNS registrations, database handles, and worker threads. Repeated start/stop and join/leave cycles must not leak resources.

## 17. Architecture and repository organization

Use a modular Cargo workspace if helpful, without needless fragmentation. A suggested shape:

```text
apps/desktop/             iced UI and application composition
crates/core/              IDs, settings, state machines, domain errors
crates/protocol/          versioned control messages and validation
crates/network/           discovery, LAN scope, TLS, signaling, admission
crates/media/             capture interfaces, GStreamer, encoding/decoding
crates/storage/           SQLite migrations and repositories
packaging/windows/       installer configuration and runtime bundling
packaging/ubuntu/        package configuration and runtime bundling
docs/                    architecture, protocol, build and verification guides
```

Adapt to existing repository conventions. Separate pure lifecycle/admission logic from OS/media integration so important invariants can be tested. Avoid a single huge UI file with embedded networking and platform capture logic.

Use typed IDs, structured errors, bounded channels, explicit timeouts, and clear task ownership. Prefer `Result` propagation over panics. Avoid unsafe code unless required by a platform boundary and carefully isolated/documented. Keep platform-specific dependencies behind target configuration.

## 18. Development milestones

### Milestone 1 — Feasibility and media foundation

- Inspect the environment and current repository.
- Document target OS versions, desktop sessions, architecture, and dependencies actually available.
- Build a minimal iced window and working platform capture path.
- Stream a real selected screen to a second application instance/device using the intended LAN media stack and local signaling.
- Verify a workable offline host-trust design; development shortcuts must not enter the release path.
- Display live decoded frames inside iced.
- Exercise Windows and Ubuntu paths when environments are available; document pending physical tests explicitly.
- Record the chosen backend/codec/packaging strategy and evidence.

### Milestone 2 — Authentication and sessions

- Local admin setup/login/password change.
- Viewer-only deployment profile.
- Session creation and explicit lifecycle.
- Full-name join flow, access code, waiting room, approval, cap, lock, and revocation.
- Secure signaling and admission-gated media negotiation.

### Milestone 3 — Discovery and participant management

- Automatic active-session discovery and manual-IP fallback.
- Optional available-app-client presence.
- Live participant list, heartbeats, reconnect grace, and host removal.
- Network scope enforcement and multiple-adapter handling.

### Milestone 4 — Usable broadcasting

- Source preview/selection and supported monitor/window capture.
- Reliable pause/resume/stop/end with client image clearing.
- Fullscreen, fit, zoom, stream status, and useful failure states.
- Quality profiles and bounded low-latency queues.
- Tested software codec fallback and repeated lifecycle cleanup.

### Milestone 5 — Records and diagnostics

- SQLite migrations, interrupted-session handling, local settings/history.
- Attendance intervals and safe CSV export.
- Local rolling logs and truthful network/media diagnostics.
- Retention/deletion controls.

### Milestone 6 — Cross-platform hardening and distribution

- Mixed-OS interoperability testing.
- Real multi-client load measurement.
- Windows installer and Ubuntu package/offline deployment bundle.
- Clean-machine, disconnected-internet installation and operation checks.
- User guide, admin deployment guide, known limitations, and exact verification report.

Continue through all milestones within the available environment. Do not stop after writing the plan. If a real external blocker prevents completion, deliver the working portions and clearly identify the blocker instead of claiming completion.

## 19. Verification requirements

Automate meaningful tests for pure logic and protocol boundaries. Use integration tests for authorization and local networking where possible. Use real-device/manual checks for capture, rendering, platform permissions, and media performance.

Required coverage:

| Area | Required checks |
| --- | --- |
| Authentication | Hash verification; incorrect password; rate limit; host actions denied without admin state |
| Admission | No session; empty name; Unicode name; wrong code; approval required; concurrent cap enforcement |
| Authorization | Viewer cannot invoke host actions, negotiate media before admission, impersonate a participant, or reuse revoked credentials |
| Lifecycle | Pause/resume/stop/end, stale-frame clearing, source loss, end-session token invalidation |
| Reconnection | Valid reconnect, expired token, removed viewer, locked-session policy, host restart |
| Network scope | Correct adapter, disallowed subnet rejection, alternate-interface ICE rejection, manual-IP validation |
| Protocol | Unsupported version, oversized messages, malformed fields, bounded pending requests |
| Attendance | Rejoins without duplicate people, interval duration, interrupted sessions, safe CSV fields |
| Resource cleanup | Repeated capture and session cycles; no growing task/thread/queue leak |
| Offline | Full workflow with WAN unavailable; no app-triggered public DNS/STUN/TURN/HTTP traffic |

Run the appropriate formatting, lint, build, and test checks for the repository, normally `cargo fmt --check`, appropriate `cargo clippy` checks, and workspace tests. Distinguish CI/headless builds from desktop capture tests. Do not claim Windows-specific code was validated only because a Linux build passes.

Cross-platform acceptance matrix:

| Host | Viewer | Required result |
| --- | --- | --- |
| Windows | Windows | Discover, pair, join, approve, view, pause/resume, leave/end |
| Windows | Ubuntu | Same |
| Ubuntu Wayland | Windows | Same, including portal permission flow |
| Ubuntu Wayland | Ubuntu | Same |
| Ubuntu X11 | Windows and Ubuntu | Same on supported X11 installations |

Also test denied portal permission, firewall blocked, mDNS unavailable with manual IP working, direct media blocked, host source/window closed, mixed DPI/aspect ratios, screen resolution change, session locked, maximum capacity reached, and disconnect while awaiting approval.

Conduct a sustained multi-viewer session of at least 30 minutes on available equipment. Record host/viewer CPU and memory, network bitrate, frame rate, latency method, hardware, codec, acceleration, OS versions, client count, and observed issues. If equipment is unavailable, mark this acceptance item pending with a runnable procedure. Never fabricate benchmark results.

For offline network verification, inspect app-process connections/logs and capture traffic while exercising startup, discovery, setup/login, join, sharing, reconnect, export, and shutdown. Separate unrelated OS background traffic from app-originated traffic. Test with WAN disconnected and, separately, when WAN is present to confirm the app does not opportunistically contact public services.

## 20. Packaging and offline installation

Produce a Windows installer such as MSI or a suitable EXE installer and an Ubuntu package or deployment bundle appropriate to the tested distribution. Select packaging based on actual runtime compatibility rather than promising a universal standalone binary.

- Include needed GStreamer libraries, codecs/plugins, local assets, and their redistribution notices when legally appropriate.
- If Ubuntu relies on system packages, provide an explicit offline dependency bundle for the supported Ubuntu version/architecture, or otherwise state that installation is not yet fully offline. A list of `apt install` commands alone is not an offline installer.
- Document external platform services such as PipeWire and the desktop portal and how missing capabilities are detected.
- Do not fetch runtimes, fonts, plugins, or codecs from the internet during first launch.
- Keep Windows runtime/plugin search paths deterministic so unrelated installed GStreamer versions do not silently change behavior.
- Scope any installer firewall rule to the app and intended LAN/private network, with a documented removal path. Do not disable the firewall globally.
- Document code-signing status honestly; do not claim an unsigned installer is signed.
- Preserve user settings/history on normal upgrades and provide an explicit uninstall data-retention choice or instructions.
- A native target-platform build is preferred when cross-compiling platform/media dependencies is unreliable.
- Document internet/build-time dependency needs separately from runtime and offline installation. The developer may need internet to obtain crates/toolchains; the user-facing app must not require it.

## 21. Required deliverables

1. Working Rust + iced source code and locked dependencies.
2. Real host and viewer functionality with supported Windows/Ubuntu capture backends.
3. Installer/package configurations and artifacts for platforms that can actually be built here.
4. README with setup, run, build, and basic usage instructions.
5. Architecture and decision record explaining capture, codec, media transport, rendering, and shared/per-viewer encoding choices.
6. Protocol and authorization documentation.
7. Admin deployment guide covering viewer-only installations, local credentials, trust pairing, adapters, firewall rules, and offline installation.
8. End-user guide for creating/joining sessions, entering a name, sharing, pausing, and leaving.
9. Test/verification report with commands run, actual results, platform matrix, benchmarks, and unverified items clearly separated.
10. Known limitations and a small future roadmap.

## 22. Definition of done

The MVP is complete only when a user can install the supported offline packages, authenticate as host, create a discoverable session, admit named viewers, share a real screen across the supported Windows/Ubuntu combinations, manage participants, pause/stop/end safely, and export accurate local attendance—without requiring internet access or granting viewers control of the host.

Security and lifecycle behavior must be implemented at the service/protocol layer, not just represented by UI controls. Host authentication, trust pairing, admission gating, LAN scope, token revocation, and stale-frame clearing are part of the MVP, not optional polish.

Do not mark the release complete while required platform tests or offline packages remain unavailable. Deliver an honest progress report with working capabilities and precise remaining steps.

## 23. Future modules — document, do not build yet

- Host microphone/system audio broadcast.
- Presentation pointer highlighting and annotations.
- Host announcements displayed to all viewers.
- Student ID and roster-based attendance matching.
- Optional institution-provisioned trusted host identities.
- Session recording with explicit local consent/settings.
- Advanced scaling using a local relay or carefully engineered multicast media.
- Optional browser viewer only if it can preserve offline trust, admission, and LAN restrictions.

## 24. Reference starting points

Verify current APIs and support status directly; these links are references, not permission to use public services at runtime.

- iced: https://github.com/iced-rs/iced and https://docs.iced.rs/
- GStreamer Rust bindings: https://gitlab.freedesktop.org/gstreamer/gstreamer-rs
- GStreamer WebRTC: https://gstreamer.freedesktop.org/documentation/webrtc/
- GStreamer rswebrtc: https://gstreamer.freedesktop.org/documentation/rswebrtc/
- mdns-sd: https://docs.rs/mdns-sd/latest/mdns_sd/
- Windows capture: https://learn.microsoft.com/en-us/windows/apps/develop/media-authoring-processing/screen-capture
- XDG ScreenCast portal: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html
- PipeWire: https://docs.pipewire.org/
- Tokio: https://tokio.rs/
- Axum: https://docs.rs/axum/latest/axum/

## 25. Start now

Inspect the repository and environment, write a concise implementation plan, verify dependency compatibility, and implement the first real media prototype. Continue through the remaining milestones. Report concrete changes and evidence as you work. Do not respond only with architecture advice, mockups, or another prompt.
