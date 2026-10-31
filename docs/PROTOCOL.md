# Protocol and authorization

Protocol 1 is native-client-only. All application bytes travel through TLS 1.3 with ALPN `lancast/1`. The host listens at the explicitly selected private IPv4 address, default TCP 47100. There is no HTTP server, WebSocket endpoint, WebRTC ICE agent, STUN/TURN service, UDP media range, remote-control data channel or external signaller.

## Framing

Each packet is `kind:u8 | length:u32 big-endian | payload`. Control kind 0 is at most 16 KiB of JSON. Media kind 1 is at most 2 MiB plus a 29-byte header. Unsupported kinds, dimensions, frame rates, directions and oversized declarations are rejected before payload allocation. A dedicated bounded reader task owns partial packets across heartbeat/timer cancellation.

Control envelope: `{ "version": 1, "session": UUID-or-null, "payload": { "type": "…", ... } }`. Unknown fields/message types are rejected. No participant-supplied ID is accepted as authority; the connection's server-issued credential determines its identity.

The frame header is generation:u64, sequence:u64, width:u32, height:u32, FPS:u32 and keyframe:u8, all integers in network order, followed by one encoded VP8 frame. Dimensions are bounded at 1920×1080 and FPS at 30. VP8 support is fixed by protocol 1; alternate codecs require a future capability/version negotiation. No arbitrary source/pipeline command is accepted from a viewer.

## Connection phases

| Phase | Accepted client messages | Server behavior |
| --- | --- | --- |
| Fingerprint inspection | No application data | TLS possession proof, then inspection connection closes |
| Pinned TLS, pre-join | Summary with null session | Returns active summary; first-message deadline 5 seconds |
| Intended session selected | Join or Reconnect with exact session ID | Validates name/code/lock/cap/credentials; join deadline 10 seconds |
| Pending approval | Heartbeat, Leave | No credential or media; pending timeout 120 seconds |
| Admitted | Heartbeat, Leave | State messages; media only in Sharing and current generation |
| Revoked/ended | None | Removed/Ended status followed by connection closure |

Server messages: Summary, Pending, Accepted, State, Removed, Ended and structured Error. The client never sends frames. The LAN vocabulary contains no host setup/login/password-change, start-capture, remove-others, or end-session command.

## Credentials and limits

Local admin passwords use Argon2id v19, m=65536 KiB, t=3, p=1, 32-byte output and a random salt. Five failed login attempts impose a 30-second cooldown. Host actions require an in-process, nonserializable `AdminPermit`; the viewer-only service cannot mint it. Current-password verification protects password changes.

A join request validates a visible Unicode name (up to 120 characters), strips redundant whitespace, and rejects control characters. Computer name and OS are truncated client-reported metadata, never a device identity. Duplicate names get distinct random participant IDs. Session title limits are 100 characters, description 500, participant cap 1–10. Pending requests are capped at 32 and stored participant entries at 1024 per session. Host approvals hold the same mutex as admission checks, enforcing the cap atomically.

Access codes are independent random 64-bit hex secrets, stored only as an in-memory SHA-256 digest. Credentials use 256-bit OS-random bearer tokens, hashed in host memory and compared in constant time. They are bound to one participant/session/connection, expire after 2 hours, and are never restored across restart. Session end/removal revokes them immediately. There is no persistent ban based on names, IPs or installation identifiers.

Peer handshakes are limited to 64 concurrent connections and 20 connection attempts per peer IP per 30-second window. Admission code guessing must traverse this connection budget. Heartbeats are every 2 seconds, with host stale detection at 12 seconds and client detection at 8 seconds. Reconnect retries back off 1/2/4/8 seconds within 25 seconds. The host allows a valid disconnected admission to reconnect for 30 seconds, even when locked. Expiry/revocation/end overrides that grace period. Pending approvals do not reconnect as admitted identities.

## Lifecycle

Allowed transitions: Created→Lobby; Lobby→Sharing; Sharing↔Paused; Sharing/Paused→Lobby; any non-ended state→Ended. Locking is an independent flag. Every media transition increments a generation; old-generation frames are rejected. Source capture can run only as an explicit local preview until Start broadcasting. A viewer clears imagery on pause, stop, removal, end or loss; the UI also refuses frames older than 2 seconds.

LAN scope is the directly connected selected private/link-local IPv4 subnet excluding network/broadcast/multicast/loopback destinations. Numeric manual entry uses the same policy. Binding/listening never uses `0.0.0.0` or IPv6. Adapter/address changes fail closed and never silently migrate a session.

Trust establishes a host installation identity, not an institution-approved teacher. A person with OS administrator privileges can replace this software/configuration. View-only rules cannot prevent an authorized viewer from recording or independently relaying their screen.
