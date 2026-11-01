# Implementation plan and milestone status

The parent `LAN_Screen_Sharing_Complete_Agent_Prompt.md` is the product specification. This isolated native project preserves all sibling projects.

| Milestone | Current evidence | Remaining gate |
| --- | --- | --- |
| 1. Feasibility/media | Toolchain provisioned locally; official APIs checked; dependencies locked; real X11/physical Wayland → VP8 → WebRTC → separate-process decoder → iced demonstrated; basic Ubuntu→Windows and Windows→Ubuntu playback user-confirmed | Windows→Windows, remaining physical compatibility/lifecycle matrix and latency measurements pending |
| 2. Authentication/sessions | Admin/password change; compiled viewer-only gate; service lifecycle; pinned TLS; 0.2.8 deterministic protocol stress, control-rate isolation, concurrent join/approval limits, independent pending and credential-expiry checks | Native Windows and remaining physical/platform acceptance; seamless credential renewal is future work |
| 3. Discovery/participants | Selected physical subnet; scoped mDNS discover/unregister test; manual numeric endpoint; heartbeats/reconnect/removal; native Windows host and viewer playback user-confirmed | Windows interface-isolation enforcement and remaining discovery/fault acceptance pending; optional presence omitted |
| 4. Broadcasting | Local preview then explicit broadcast; pause/resume/stop/end; generation/image clearing; fit/zoom/fullscreen; X11 sustained video path | 0.2.6 media-wakeup fix; five High service viewers near 25 FPS and 30-minute ten-viewer candidate soak passed (nine normal/one slow UI); final builds/regressions documented separately; physical capacity/latency pending |
| 5. Records/diagnostics | 0.2.7 transaction rollback/retry; atomic CSV and retention; real ENOSPC/EROFS; private journal/log rotation; installed-GUI SIGKILL recovery with preserved saved duration/account/trust and truthful Interrupted status | Native Windows storage/ACL acceptance pending; physical power-loss durability is not inferred |
| 6. Distribution | Ubuntu 0.2.8 installed with matching binary and system runtime; disconnected 0.2.6→0.2.7 upgrade/repair/profile switch/purge; full installed X11 GUI workflows and traffic audits with WAN absent/default route present; Windows profiles cross-built | Clean graphical OS installation and native Windows lifecycle/security/upgrade checks; physical Wayland/two-device traffic acceptance and remaining physical matrix |

The MVP remains **in progress**. Completion requires the remaining physical interoperability, multi-machine lab, platform traffic/security audits and clean graphical offline installation checks. A Linux compile or local-process load check cannot satisfy those gates.

The tested Ubuntu 0.2.8 host-and-viewer package is installed. The [protocol stress report](PROTOCOL_STRESS.md) records its fixes, live tests and remaining scope. Its binary hash
matches the final build and diagnostics report no missing runtime elements.
[Installation verification](verification/v0.2.8/ubuntu-installation.json).

The [2026-11-01 user confirmations](verification/v0.2.5/native-host-viewer-confirmation.json)
close basic playback in both Windows/Ubuntu directions. The [0.2.8 protocol stress report](PROTOCOL_STRESS.md) records extended Linux malformed-input, flood, concurrency and expiry tests. The [0.2.7 storage and installed-GUI audit](STORAGE_AND_OFFLINE_AUDIT.md) closes controlled Ubuntu storage/crash checks and the two X11 GUI traffic samples. The [0.2.6 performance report](PERFORMANCE.md) records the completed same-machine sustained run and frame-rate fix. Next priorities are
physical multi-device capacity/latency, remaining platform/fault behavior
and clean-machine offline verification. Do not repeat the two basic playback
tests without a regression or another specific reason.


Ubuntu 0.2.9 fixed compact-window control clipping, unsupported portal pointer
modes and recovery after quick source resizes. Physical testing then found an
ignored PipeWire crop rectangle, fixed in the now-installed 0.2.10 build.
See [Wayland/display verification](WAYLAND_DISPLAY.md) and the
[installation receipt](verification/v0.2.10/ubuntu-installation.json).
Window crop/resize/minimize/restore and monitor pause/resume were exercised.
Actual 125% scaling recovered video after a brief dimension-change reconnect,
then restored the original 100% layout. Physical hotplug remains unverified
because Ubuntu exposed no disconnect during user-confirmed cable attempts;
reliable visible-pointer acceptance is also open. Additional compositors,
hardware/DPI variants, clean graphical installation and Windows release gates
remain pending. Published dist remains the sealed 0.2.8 set.
