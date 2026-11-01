# Protocol and authorization

Protocol 2 is native-client-only. Local control/SDP uses TLS 1.3 with ALPN `lancast/2`, bound to the selected private IPv4 address (default TCP 47100). Screen content uses WebRTC DTLS-SRTP on UDP 49152–49215, with admitted same-subnet host candidates only. Protocol 1 is incompatible.

## Framing and media

Signaling packets are `kind:0 u8 | length:u32 big-endian | JSON payload`, at most 16 KiB. Any TLS media packet is rejected before payload allocation. A bounded dedicated reader owns partial packets across heartbeat/timer cancellation. Envelopes contain `version:2`, a session UUID (null only for summary), and a strictly typed payload. Unknown fields/types, duplicate JSON fields (including nested credentials/configuration) and incompatible versions fail closed. The bounded envelope version is checked before interpreting a future payload schema; version errors receive a bounded best-effort compatibility reply. The viewer also validates the summary envelope/session agreement.

After admission, the host sends `WebRtcOffer {generation,width,height,fps,sdp}` only in Sharing. The viewer accepts one matching offer, creates a receive-only peer and replies `WebRtcAnswer {generation,sdp}` over the same pinned TLS connection. Both descriptions contain complete gathered candidates and a SHA-256 DTLS fingerprint; no public/trickle signaller is involved. Answers from pending/revoked connections or different generations are rejected.

Only a single VP8 video m-line over UDP/TLS/RTP/SAVPF is accepted. Dimensions are bounded at 1920×1080, frame rate at 30, assembled frames at 2 MiB. A single effective send-only/receive-only direction is enforced. Duplicate/conflicting directions or values on property attributes are rejected; one media-level direction may override one session default. Every numeric IPv4 host candidate must match the admitted TLS peer address and bounded UDP ports. Audio, application/data channels, TCP, IPv6, hostname, relay, srflx and alternate-interface candidates are rejected. Required ICE and RTCP feedback remains bidirectional. ICE connectivity checks use STUN messages directly between the admitted LAN peers; no external STUN/TURN server is configured. A lost/reordered/incomplete VP8 frame is discarded; subsequent delta frames wait for a fresh keyframe.

## Connection phases

| Phase | Accepted client messages | Server behavior |
| --- | --- | --- |
| Fingerprint inspection | No application data | TLS possession proof, then inspection connection closes |
| Pinned TLS, pre-join | Summary with null session | Returns active summary; first-message deadline 5 seconds |
| Intended session selected | Join or Reconnect with exact session ID | Validates name/code/lock/cap/credentials; join deadline 10 seconds |
| Pending approval | Heartbeat, Leave | No credential or media; pending timeout 120 seconds (also checked when approving) |
| Admitted | Heartbeat, Leave, one matching WebRtcAnswer | State; authorized WebRtcOffer and DTLS-SRTP only in Sharing/current generation |
| Revoked/ended | None | Removed/Ended status followed by connection closure |

Server messages: Summary, Pending, Accepted, State, WebRtcOffer, Removed, Ended and structured Error. The client never sends frames. The LAN vocabulary contains no host setup/login/password-change, start-capture, remove-others, or end-session command.

## Credentials and limits

Local admin passwords use Argon2id v19, m=65536 KiB, t=3, p=1, 32-byte output and a random salt. Five failed login attempts impose a 30-second cooldown. Host actions require an in-process, nonserializable `AdminPermit`; the viewer-only service cannot mint it. Current-password verification protects password changes.

A join request validates a visible Unicode name (up to 120 characters), strips redundant whitespace, and rejects control characters. Computer name and OS are truncated client-reported metadata, never a device identity. Duplicate names get distinct random participant IDs. Session title limits are 100 characters, description 500, participant cap 1–10. Pending requests are capped at 32 and stored participant entries at 1024 per session. Host approvals hold the same mutex as admission checks, enforcing the cap atomically.

Access codes are independent random 64-bit hex secrets, stored only as an in-memory SHA-256 digest. Credentials use 256-bit OS-random bearer tokens, hashed in host memory and compared in constant time. They are bound to one participant/session/connection, expire after 2 hours, and are never restored across restart. Session end/removal revokes them immediately. There is no persistent ban based on names, IPs or installation identifiers.

Peer handshakes are limited to 64 concurrent connections and 20 connection attempts per peer IP per 30-second window. Admission code guessing must traverse this connection budget. Joined peers additionally have a control-message token bucket of 32 messages, refilling eight per second; an excessive sender is disconnected with a best-effort RateLimited error. Normal media is carried separately over UDP and is not part of this signaling budget. Heartbeats are every 2 seconds, with host stale detection at 12 seconds and client detection at 8 seconds. Reconnect retries back off 1/2/4/8 seconds with a 25-second retry budget and bounded connection-attempt timeouts. Actual received media, or eight seconds of admitted healthy Lobby/Paused control traffic, refreshes that budget; repeated acceptance without video in Sharing does not. The host allows a valid disconnected admission to reconnect for 30 seconds, even when locked. Expiry/revocation/end overrides that grace period; expired credentials also release a reserved reconnect slot when the expiry sweep runs. Pending approvals do not reconnect as admitted identities.

## Lifecycle

Allowed transitions: Created→Lobby; Lobby→Sharing; Sharing↔Paused; Sharing/Paused→Lobby; any non-ended state→Ended. Locking is an independent flag. Every media transition increments a generation; old-generation frames are rejected. Source capture can run only as an explicit local preview until Start broadcasting. A viewer clears imagery on pause, stop, removal, end or loss; the UI also refuses frames older than 2 seconds.

LAN scope is the directly connected selected private/link-local IPv4 subnet excluding network/broadcast/multicast/loopback destinations. Numeric manual entry uses the same policy. Binding/listening never uses `0.0.0.0` or IPv6. Adapter/address changes fail closed and never silently migrate a session.

Trust establishes a host installation identity, not an institution-approved teacher. The owning user can modify per-user installation/data, and an OS administrator can replace software/configuration. View-only rules cannot prevent an authorized viewer from recording or independently relaying their screen.

The mDNS library also uses ephemeral UDP loopback sockets solely to wake its own local polling thread. Those notifications are local IPC, not a LAN service or media channel; administrative commands remain in-process.

The [0.2.8 protocol stress report](PROTOCOL_STRESS.md) records deterministic mutation/framing tests, live malformed traffic, concurrent caps, connection saturation, deadline cases and the Linux verification scope.
