# Implementation plan and milestone status

The parent `LAN_Screen_Sharing_Complete_Agent_Prompt.md` is the product specification. This isolated native project preserves all sibling projects.

| Milestone | Current evidence | Remaining gate |
| --- | --- | --- |
| 1. Feasibility/media | Toolchain provisioned locally; official APIs checked; dependencies locked; real X11 → VP8 → TLS → separate-process decoder → iced demonstrated | Physical Wayland and native Windows; measure renderer/latency |
| 2. Authentication/sessions | Admin/password change; compiled viewer-only gate; service lifecycle; name/code/approval/cap/lock/revocation; pinned TLS | Broader hostile/prolonged integration; credential renewal |
| 3. Discovery/participants | Selected physical subnet; scoped mDNS discover/unregister test; manual numeric endpoint; heartbeats/reconnect/removal | Windows interface verification; optional presence intentionally omitted |
| 4. Broadcasting | Local preview then explicit broadcast; pause/resume/stop/end; generation/image clearing; fit/zoom/fullscreen; X11 sustained video path | Physical backend edge cases; smooth viewer profiling; preferred WebRTC not implemented |
| 5. Records/diagnostics | Schema migrations; interrupted recovery; transition-timed intervals; safe CSV; retention; fixed-code rotating logs; truthful metrics | Additional physical crash/resource/retention privacy audit |
| 6. Distribution | Ubuntu full/viewer development packages; native Windows build/installer configuration; guides and verification | Windows artifacts, offline runtime bundles, disconnected clean machines and full acceptance matrix |

The MVP remains **in progress**. Completion requires the specification's physical interoperability, 30-minute lab, offline network audit and clean offline package tests. A Linux compile or local-process load check cannot satisfy those gates.
