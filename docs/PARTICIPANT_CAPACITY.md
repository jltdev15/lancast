# LANCast 0.2.11 — 25-viewer sessions

Built on 2026-11-03. The host accepts a configured limit from 1 to 25 viewers; the host itself is not counted. The default remains 5. Enter **25** in **Host session → Open a session lobby → Participant limit** before creating the lobby.

Session validation, the form label and validation messages use one shared maximum. Host approval and automatic admission enforce the configured cap. Reconnecting viewers retain their reserved slot, and removing a viewer frees a slot. Protocol 2 is unchanged.

## Installation

Close LANCast before upgrading. Existing accounts, host identity, settings and attendance use the same data location.

- **Ubuntu 26.04 amd64:** extract `dist/LANCast-0.2.11-Ubuntu26.04-amd64-offline.tar.gz`, enter the extracted `LANCast-offline` folder, and run `sudo ./install.sh host`. The archive includes both profiles and the existing verified runtime dependency set. The standalone `dist/lancast_0.2.11~dev1_amd64.deb` is suitable when its declared dependencies are already installed. The viewer package is `lancast-viewer_0.2.11~dev1_amd64.deb`.
- **Windows x64:** run `dist/LANCast-0.2.11-Windows-x64-host-and-viewer-Setup.exe` on the host. The matching student installer is `LANCast-0.2.11-Windows-x64-viewer-only-Setup.exe`.
- **Prepared Ubuntu workspace:** the rebuilt host is `.build/release-profiles/lancast-host`; the restricted profile is `.build/release-profiles/lancast-viewer`.

This rebuild updates the installers and workspace binaries. It does not install over the desktop's existing system package. Verify the new version in **Settings & diagnostics** after upgrading. File checksums are in `dist/SHA256SUMS-0.2.11.txt`.

## Verification scope

The admission regressions cover 25 viewers, refusal of a 26th, manual and automatic approval, reconnect reservation and releasing a slot. The isolated signaling stress suite admits exactly 25 of 32 competing approvals after 48 concurrent join requests. Host/viewer formatting, Clippy and ordinary workspace tests passed for the capacity change.

The release passed 46 ordinary workspace tests and 2 viewer-profile tests, plus host/viewer Clippy and formatting. The packaged Ubuntu host created a lobby showing **0 of 25 admitted** on an owned virtual display and isolated network. Both packaged Ubuntu profiles started and closed cleanly with no missing required media elements. A disconnected Ubuntu 0.2.10→0.2.11 upgrade, missing-binary repair, explicit viewer switch and purge passed; a synthetic profile remained byte-for-byte unchanged. The complete Ubuntu archive passed all 1,705 file hashes, and each Windows installer passed CRC, all 1,465 manifest hashes and role icon checks.

[Release package checks and binary hashes](verification/v0.2.11/release-verification.json) and [packaged lobby screenshot](verification/v0.2.11/packaged-lobby-25.png) record the results. Final receipts were added after installer assembly; the verified installer bytes were retained. The source archive includes the final receipts. Native Windows execution and physical 25-device streaming performance remain unmeasured. Existing [performance measurements](PERFORMANCE.md) cover up to ten same-machine viewers; existing [display acceptance limits](WAYLAND_DISPLAY.md) still apply.
