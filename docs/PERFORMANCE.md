# Multi-viewer performance and stability — 0.2.6

Measured on 2026-11-01. The sustained candidate run passed; final shipping-build
regressions and distribution receipts are recorded separately below. The 0.2.5
installers remained unchanged throughout the measurements.

## Reproduced issue and fix

The production desktop service previously ingested encoded frames only on its
40 ms housekeeping timer. At the High profile's 25 FPS, scheduling drift skipped
frames in the latest-value channel. VP8 then waited for the next complete keyframe.
A 30-second High run encoded 1,051 frames over the host's 42.31-second lifetime
(including its shutdown margin), but its viewer supplied only 365 UI updates.
A direct-ingestion control supplied 724 UI updates and 727 decoder callbacks.
The first 10-viewer service runs also stopped on greater-than-two-second stalls.

Version 0.2.6 wakes the service when encoded media changes, while retaining
housekeeping, cancellation, admission/state checks and bounded latest-frame
channels. Error paths acknowledge unread wake notifications before retrying,
avoiding a busy loop after an early housekeeping failure while retaining the
latest frame value. Closed media channels return to normal status/timeout handling. Missed
housekeeping ticks are skipped. The UI refresh interval is now 30 ms, shared by
the application and probes, so the UI can follow the 25 FPS profile.

The matched High service rerun supplied 722 UI updates and 728 decoder callbacks,
with a maximum UI update gap of 90 ms. A subsequent 60-second, ten-viewer Balanced
service run passed: 17.04–17.66 UI updates/s after startup; source-to-UI-update p95
150–158 ms. The earlier polling version supplied approximately 12.5 UI updates/s
in the one-viewer High test; the corrected version supplied approximately 24.8.

## Sustained result

The Balanced run completed with **ten viewers for 1,800 seconds each**, including
one intentionally slow UI consumer. The complete runner lasted 1,813.92 seconds,
including the host margin and cleanup. All eleven media processes exited zero.

| Measurement | Result |
| --- | --- |
| Nine normal viewers, UI updates/s after startup | 17.88–17.95 (18 FPS profile) |
| Normal-viewer decoder callbacks | 32,368–32,393 each |
| Normal source-to-UI-update delay, p95 | 123–127 ms |
| Longest normal-viewer UI frame gap | 960 ms; other viewers 133–162 ms |
| Slow UI consumer | 3.30 UI updates/s, 32,393 decoder callbacks, 436 ms p95 delay |
| Host encoded output | 32,617 frames / 1,812.31 s; 18.00 FPS; 1.075 Mbps payload |
| Host streaming-process mean CPU / steady-state peak RSS | 32.69% of one CPU / 79.72 MiB |
| Normal-viewer mean CPU / steady-state peak RSS | 58.95–61.66% of one CPU / 97.56–101.07 MiB |
| Slow-viewer mean CPU / steady-state peak RSS | 26.42% of one CPU / 101.08 MiB |
| Viewer threads / file descriptors, first→last steady windows | 29→29 / 39→39 for every viewer |
| Host threads / file descriptors | 9→9 / 38→38 |
| Owned UDP media socket drops in the primary samples | 0 |

RSS first/last-window increases were 0.42–7.22 MiB per viewer and 2.10 MiB for
the host; this is an observed 30-minute resource envelope, not a proof of no
possible memory leak. Late samples continued to fluctuate within the same band.
The helper also retains bounded timing samples, which contribute a small amount
to its RSS. The slow UI did not reduce the other viewers' throughput or create a
render backlog. These results do not claim ten separate physical machines.

The secondary socket-inode observer saw zero drops and zero new media sockets
after its initial snapshot. It stopped on a transient `/proc` permission error
as a viewer exited and saved its data. The primary sampler and soak completed;
the helper now skips transient process-teardown errors. See [observer notes](verification/v0.2.6/observer-notes.json).

[Full sustained result](verification/v0.2.6/soak-30minute-result.json),
[one-second resources](verification/v0.2.6/soak-30minute-resources.csv),
[socket observations](verification/v0.2.6/soak-30minute-socket-observations.json).

The sustained probe identifies its exact binary SHA-256. A subsequent
error-path-only unread-wake safeguard leaves successful ingestion unchanged;
final builds and shorter performance/fault regressions validate that final
source separately. No exact shipping-binary 30-minute claim is inferred.

## Final build regressions

The final source, including the unread-wake error safeguard, passed 19 ordinary
workspace tests, two viewer-profile tests, host/viewer Clippy, three real-LAN
network tests and four isolated fault tests. Eight capture cycles retained the
same 33 file descriptors / 11 threads. The disconnected workflow/fault trace
observed 1,235 allowed IPv4 references and no forbidden destination.

The final build's High service check supplied 728 UI updates and 728 decoder
callbacks in 30 seconds. Its separate 60-second ten-normal-viewer Balanced check
passed at 17.88–17.93 UI updates/s. These shorter checks use the exact final
production actor and the shared UI cadence after the error safeguard was added.
Both Windows profiles cross-built and their installer CRC, manifest hashes and
role-specific icon resources passed inspection. Native Windows 0.2.6 performance
remains unmeasured. [Final receipts and binary hashes](verification/v0.2.6/summary.json).

Ubuntu 0.2.6 was subsequently installed after the user completed administrator
authentication. Only `lancast` was added; existing dependencies and their manual
flags were unchanged. The installed binary, launcher and icon match the verified
package, and runtime diagnostics report no missing media elements. The default
profile directory was absent before and after installation; no local account or
test data was created. [Installation receipt](verification/v0.2.6/ubuntu-installation.json).
Published release archives and installers retain their original checksums.

## Measurement scope

Hardware: Intel Core i5-1245U, 12 logical CPUs, approximately 15 GiB RAM; Ubuntu
26.04.1 amd64. The pipeline uses software VP8 and iced's tiny-skia renderer. The CPU governor
remained `powersave`; no power or network configuration was overridden.

Each viewer is a separate process using the actual desktop `Backend`, including
adapter selection, fixture-fingerprint comparison, trust, admission, network
reception and decoder. Its developer iced window uses the application's UI
cadence and the same RGBA image-handle path. It is not the complete normal GUI.
The host uses production Capture, HostHandle, authorization and Store APIs; its
resource figures exclude the normal host GUI/local-preview decoder.

The runner owns a private source Xvfb server and an independent Xvfb server for
each viewer. The source is a generated presentation with text and moving geometry,
painted at 30 Hz. No user desktop or private content is captured. All peers use
the same machine's selected private IPv4 address; traffic remains local to that
machine. These are genuine WebRTC/capture/decode tests, but they do not establish
physical network throughput, Wi-Fi/Ethernet capacity or Windows performance.

Two inverse rows of black/white cells encode a 48-bit epoch-ms timestamp. Viewers
read the timestamp after updating their decoded iced image handle. This measures
**source paint → decoded UI-handle update** on one clock, excluding display
scanout. It does not establish the specification's physical wired-LAN latency
target. The runner records wall/monotonic clock drift and rejects insufficient
valid timestamp coverage. UI-update counts do not prove physical display refresh.

CPU uses 100% for one logical CPU. One-second samples contain current RSS,
threads, file-descriptor counts and owned UDP media socket drops, including
the source/Xvfb infrastructure. A separate inode-based observer during the
sustained run also tracks media transport replacements after its initial snapshot.
Steady-state first/last resource windows exclude startup and planned teardown.
Encoded payload Mbps excludes RTP/SRTP overhead and should not be read as total
wire bitrate; independent per-viewer transport adds overhead and fan-out.

The first baseline probes used a freshness-only pass criterion; their raw
`passed` field does not assert the profile FPS target. The High baseline failed
the performance target as described above. Final probes require normal viewers
to achieve at least 90% of the selected profile's FPS after
startup, supply valid visual timestamps for at least 95% of UI updates and avoid
UI-frame gaps greater than two seconds. The optional slow consumer deliberately
spends 300 ms handling each UI frame; its UI FPS is exempt from the normal target,
while the other viewers must remain healthy. This injection is developer-only.

## Reproduction

```bash
source scripts/env.sh
export RUSTUP_TOOLCHAIN=stable
cargo +stable build --release -p lancast --example media_probe --offline --locked
python3 scripts/verification/performance-run.py --seconds 60 --viewers 5 \
  --quality balanced --service --system-runtime --output .build/my-balanced-five
python3 scripts/verification/performance-run.py --seconds 1800 --viewers 10 \
  --quality balanced --service --slow-viewer 10 --slow-ms 300 --system-runtime \
  --output .build/my-ten-viewer-soak
```

Use fresh output directories; existing results are preserved. The runner needs
local Xvfb/X11 test tools and normal LAN socket access. It never changes firewall,
adapter or user profile configuration. Generated profiles and owned processes
are cleaned after the run. The `--shared-viewer-display` option exists only to
reproduce the earlier shared-X-server diagnostic setup.

Physical multi-device capacity, full platform/fault acceptance and clean offline
installation/traffic audits remain separate release gates. The user's basic
Windows/Ubuntu playback confirmations in both directions remain valid and do not
need repeating for this benchmark.
