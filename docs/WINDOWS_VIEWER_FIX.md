# Windows viewer reconnect fix — 0.2.4

The first user-operated Windows viewer test reached the Ubuntu 0.2.3 host but repeatedly reconnected when video was requested. Ubuntu diagnostics showed the required media components present and no retained host transport error.

## Confirmed code defect

The locked `webrtc-util` 0.17.2 Windows implementation (`ifaces/ffi/windows/mod.rs`, `map_adapter_addresses`) reports an empty interface name for each IPv4/IPv6 address. LANCast selects its physical adapter using `if-addrs` 0.15.0, whose Windows implementation returns the friendly name, such as `Wi-Fi`. Comparing those names rejected every Windows ICE candidate.

Admission/TLS could therefore succeed while video negotiation failed. The viewer then displayed the generic reconnect message. An ordinary peer close was not retained as a host transport error, which explains why the Ubuntu diagnostics panel could have no useful media-failure line.

The fix permits the pinned library's unnamed Windows adapter metadata. It retains exact selected-IPv4 filtering, the OS interface-bound UDP socket, strong-host checks, and peer-IP/port/SDP restrictions. Linux still requires the selected interface name. No public ICE servers, alternate-interface fallback or media-over-TLS path was added.

The regression exercises the actual WebRTC candidate-address enumerator with Windows-shaped unnamed interfaces and unrelated private, public, loopback and IPv6 addresses. The old name check produces no candidates; the corrected policy yields only the selected IPv4 address. This is deterministic source-level reproduction, not a substitute for native Windows playback acceptance.

The viewer now retains its latest underlying connection error in **Settings & diagnostics → Latest viewer transport error**, including during reconnect attempts. It does not log credentials or screen content.

## Replacement installer

Use **LANCast-0.2.4-Windows-x64-viewer-only-Setup.exe** on the Windows laptop. Close the old Windows viewer, install into the same location, then reopen and join the Ubuntu host. Installation preserves per-user identity/trust/settings/history. The Ubuntu 0.2.3 host does not need updating: both use protocol 2 and this change adds no wire-message fields.

The installer remains unsigned. Its private GStreamer/CRT runtime and sources/notices are bundled; it does not download dependencies or change firewall rules. The host-and-viewer Windows installer remains the historical 0.2.0 artifact; this revision specifically replaces the viewer-only build.

## Validation and native result

The [candidate enumeration regression](verification/v0.2.4/candidate-regression.txt), [19 ordinary workspace tests](verification/v0.2.4/workspace-tests.txt), [workspace Clippy](verification/v0.2.4/clippy.txt), and [Windows-target viewer Clippy](verification/v0.2.4/windows-clippy.txt) passed with warnings denied where applicable. [Real LAN TLS/discovery/media-generation checks](verification/v0.2.4/live-network-tests.txt) passed three tests in 10.40 seconds. The [Windows MSVC build](verification/v0.2.4/windows-build.txt) and NSIS compilation succeeded. [Installer verification](verification/v0.2.4/installer-verification.json) checked CRC and all 1,292 embedded payload hashes against the stage manifest, including exact compiled EXE identity. These are build/static checks, separate from the subsequent user-operated test.

On 2026-10-31, after receiving the replacement installer, the user confirmed: “The windows viewer is now working perfectly.” This records functional playback from the Ubuntu 0.2.3 host to the separate Windows laptop using viewer-only 0.2.4. [Native confirmation](verification/v0.2.4/native-viewer-confirmation.json). The delivered installer is unchanged.

This user-confirmed playback check does not establish a measured duration/latency, clean offline installation, Windows-host capture, storage ACL enforcement, lock/sleep resilience or the full mixed-device acceptance matrix. If a future connection fails, the Windows viewer now exposes the latest underlying error in diagnostics.
