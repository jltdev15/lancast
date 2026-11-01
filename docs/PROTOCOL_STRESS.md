# Protocol stress and admission hardening — 0.2.8

Verified on Ubuntu on 2026-11-01. Version **0.2.8 is installed** on the existing desktop; only LANCast upgraded, with APT manual selections and the default profile preserved. System-runtime diagnostics report no missing elements. The installed startup window closed with status zero on an owned Xvfb. This startup smoke is separate from the full 0.2.7 GUI traffic audits. Protocol 2 is unchanged. Native Windows testing remains pending. [Installation receipt](verification/v0.2.8/ubuntu-installation.json).

| Check | Result |
| --- | --- |
| Ordinary workspace / compiled viewer-only checks | 38 / 2 tests passed |
| Linux host/viewer Clippy | Passed with warnings denied |
| Deterministic codec mutations | 50,000 inputs; no panic; 905 valid mutations round-tripped |
| Fragmented framing under cancellation | 1,000 packets; 32,000 cancelled waits; no framing loss |
| Live TLS stress scenarios | 6 passed in 33.22 seconds |
| Concurrent join/approval pressure | 48 joins → 32 pending; 32 approvals → configured cap of 3 |
| Connection limits and cleanup | 20 attempts/IP and 64 slots enforced; process FDs 10 → 138 → 10 |
| Process network trace | 222 allowed private IPv4 destination references; no public/DNS/IPv6 destination |
| Normal encrypted transport/media regression | 3 secure-session tests passed |
| Disconnected Ubuntu 0.2.7→0.2.8 upgrade/repair/profile-switch/purge | Passed; protected fixture retained byte-for-byte |
| Ubuntu capture/reconnect/storage/lifecycle regressions | 5 passed in 131.23 seconds; eight capture cycles retained 33 FDs / 11 threads |

[Live results](verification/v0.2.8/protocol-stress.txt), [mutation/framing/core tests](verification/v0.2.8/workspace-tests.txt), [traffic receipt](verification/v0.2.8/protocol-network-audit.json).

## Reproduced issues and fixes

The initial regressions exposed gaps in the 0.2.7 implementation:

- An admitted peer could send an unlimited stream of valid heartbeats. Each joined connection now has a token bucket allowing a burst of 32 control messages and refilling eight per second. Exceeding it closes that connection, with a best-effort RateLimited response; healthy peers and the listener remain usable. Media uses its separate encrypted UDP path and is not counted as signaling.
- Nested credentials accepted unknown fields despite the strict protocol contract. Credentials, summaries and session configurations now reject unknown fields; original JSON is still used for typed decoding so duplicate keys are rejected.
- An unknown future-version payload was reported as malformed, and a version mismatch closed TLS without a useful response. The decoder checks the bounded envelope version before decoding its payload. The host makes a bounded best-effort compatibility reply, and the viewer displays initial Error replies instead of replacing them with a generic summary error. A contradictory summary/envelope session ID is also rejected.
- Pending approval depended on the periodic expiry sweep. Admission now independently checks the pending request's 120-second deadline.
- A two-hour-expired credential in Reconnecting could continue reserving capacity until its 30-second grace expired. The expiry sweep now releases that reservation and revokes its token immediately on detecting expiry.
- Conflicting SDP direction properties could pass the pre-WebRTC validator. Each SDP level now permits at most one direction property, and its effective direction must remain view-only. Valid media-level overrides of a session default are retained, following [RFC 8866 section 6.7](https://www.rfc-editor.org/rfc/rfc8866.html#section-6.7).

Seven failing regression cases were recorded before the corresponding fixes. These are validation, availability and deadline defects; no unauthorized screen delivery was demonstrated. Normal protocol-2 message shapes, trust pairing, selected-LAN ICE restrictions and view-only behavior are preserved.

## Stress coverage

The deterministic codec corpus mutates 50,000 bounded control inputs, including truncation, insertion, invalid bytes, trailing data and oversize lengths. It checks panic freedom and valid-message round trips. Explicit tests cover duplicate fields, nested unknown fields and unsupported versions. This is a reproducible mutation corpus, not a claim of exhaustive fuzzing.

The framing test transfers 1,000 three-byte-fragmented packets while repeatedly cancelling receive waits. Another test checks that invalid/oversized headers are rejected before waiting for a payload. Core tests exercise 1,000 reconnect replacements, forged tokens, stale connection callbacks, removal/end and controlled expiry boundaries. Two-hour and pending expiry tests backdate private fixture timestamps; no two-hour wall-clock soak is claimed.

The live test executable uses production TLS, framing, host and viewer code, protected temporary identities and fixture administrator permits. Its six scenarios cover:

1. 48 simultaneous joins bounded to 32 pending, then 32 competing approvals bounded to a configured cap of three.
2. 20 connection attempts per IP, saturation of all 64 connection slots, continued healthy control traffic and recovery after the stalled sockets close.
3. An excessive heartbeat sender being disconnected while an existing healthy viewer and a subsequent join remain usable.
4. Explicit incompatible-version replies.
5. 77 malformed live TLS packets, partial-header/body deadlines and an unaffected concurrent join.
6. Viewer compatibility messages and rejection of a summary/session contradiction.

The runner creates its own user/network/mount/PID namespaces. It uses an isolated veth named after an inherited physical-interface marker, nine fixture addresses on 10.77.0.0/24 and no default route. This declared topology exercises scope enforcement without changing desktop adapters, routes or firewall rules. It does not establish physical LAN capacity. Attendance snapshots are drained at fixture phase boundaries; installed-app attendance integration is covered separately.

## Reproduction

Use the prepared local toolchain or equivalent supported dependencies:

```bash
source scripts/env.sh
export RUSTUP_TOOLCHAIN=stable
cargo +stable test --workspace --offline --locked -- --nocapture
cargo +stable test -p lancast-network --test protocol_stress --offline --locked --no-run --message-format=json
# Select target protocol_stress with profile.test=true from compiler-artifact output.
unshare --user --map-root-user --net --mount --pid --fork \
  bash scripts/verification/protocol-stress.sh /absolute/test-executable /absolute/new-output
```

Run the live suite with one test thread, as the runner does. Each fixture owns its listener, peers and temporary identity. Formatting, host/viewer Clippy and the existing normal TLS/WebRTC/Ubuntu lifecycle regressions accompany the stress checks.

## Limits

This checks selected deterministic inputs and bounded local stress, not a security certification or protection against every LAN denial-of-service attack. The TLS-slot test's descriptor counts include both client and server fixtures in one process. Native Windows protocol/fault/ACL acceptance, physical mixed-device load/latency, clean graphical OS installation and the remaining Wayland/display checks are still separate pending items. Session credentials still require rejoining after expiry; seamless renewal is not introduced.

## Release artifacts

Both Ubuntu profile packages match their optimized builds; the installed host SHA-256 is `e2f046a7505fed680c833d9ee78a14b5ae00628adadb3442a7c71a7d2c91dcbc`. Both Windows profiles were cross-built and their installer CRCs, payload manifests and role icons checked on Ubuntu; this is not native Windows testing. [Binary/package identities](verification/v0.2.8/application-binaries.json), [archive checks](verification/v0.2.8/windows-installer-verification.json), [offline workflow](verification/v0.2.8/offline-upgrade-repair-switch-purge.txt). Final reports are in the repository/outer offline bundle; package-internal documents are retained as captured at build time.
