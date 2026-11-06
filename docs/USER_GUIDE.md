# Using LANCast

## Present a screen

1. Open **Host session**. On the first run, create your local administrator username and password; later, log in with that account.
2. Select a physical Ethernet/Wi-Fi adapter. Check that its address/subnet is the classroom network.
3. Enter a session title, optional description, participant limit (1–25 viewers) and quality profile. The default is 5; enter 25 for a larger class. This is an admission cap; physical 25-device streaming performance has not been measured. Leave host approval on for classroom use. Optionally generate a separate session access code.
4. Create the lobby. Share the numeric LAN address/port with viewers if discovery is blocked. Show the host fingerprint so viewers can compare it independently.
5. Approve the expected people in the participant list. Their full names and computer/OS details are self-reported; a short participant identifier distinguishes matching names.
6. Choose **Select source & preview**. On Wayland, use the OS screen/window chooser and grant permission. On X11, desktop capture is available; application capture requires its X11 window ID (decimal or standard `0x` hexadecimal). Windows currently offers the primary monitor path in source, with native acceptance still pending.
7. Inspect the local preview for private content. If the shared area contains LANCast, a mirror effect can occur. Choose whether the pointer is shown where the backend supports it. Click **Start broadcasting** only when ready.
8. **Pause** clears viewers and stops screen forwarding. **Resume** starts a fresh media generation. **Stop sharing** releases capture but keeps the lobby/participants. To change source, stop, select and preview again.
9. Lock admission to prevent new joins. Valid admitted reconnects can still return within the grace period. Remove a participant to revoke their existing credential immediately.
10. **End session** deliberately ends capture, disconnects viewers and finalizes attendance. Export records from History & attendance if needed.

A source closing, permission being revoked, detected desktop locking, network address change or system suspension can stop sharing. Select the source explicitly again; capture is never restored automatically after a crash/restart.

## Watch a presentation

1. Choose **Join a session** and select your physical LAN adapter.
2. Select a discovered session or enter the host's numeric `IPv4:port` (normally port 47100). A code alone cannot locate a host.
3. Inspect the host identity. Compare the entire fingerprint with the host through a separate trusted channel. Approve it only when it matches. A changed identity needs a new deliberate comparison.
4. Enter your full name and the session access code if one is required. A single-word or Unicode name is supported; names are not verified identity.
5. Request admission. Wait for approval. An admitted viewer waits for the host to start sharing.
6. Use Fit, Zoom and Fullscreen; Escape exits fullscreen. You cannot control the host's mouse, keyboard, clipboard or files. Leave when finished.

When the host pauses/stops, the picture is cleared and a neutral message appears. Frames older than two seconds are not displayed. Connection loss clears the picture and triggers a bounded retry against the same approved host/session. After retries expire, the app returns to the session browser with an explanation. A removed viewer cannot reuse the revoked credential; a new request is subject to host policy.

## Troubleshooting

- **No adapter / no network:** connect Ethernet or Wi-Fi with a private IPv4 address, then refresh adapters. VPNs and virtual adapters are not eligible.
- **No sessions / discovery unavailable:** verify that the host opened a lobby. Try numeric IP/port if multicast alone is blocked.
- **Connection refused / timeout:** confirm the address, open host lobby and narrow firewall rule. Manual IP cannot bypass client isolation or VLAN separation.
- **Approval pending:** the host must approve your request. Pending requests expire after two minutes.
- **Full or locked:** the host must raise the safe cap, free a slot or unlock new admission.
- **Capture denied / source unavailable:** cancel safely, select again and grant the OS permission. Missing portal/PipeWire/codec elements are reported in diagnostics; the app does not install them online.
- **Too many control messages:** the offending connection is closed. Use matching official LANCast builds and submit a new join request; other viewers can continue.
- **Unsupported/incompatible protocol:** use matching LANCast builds with VP8 support. This development version does not negotiate alternate codecs.
- **Host identity changed:** inspect the old/new fingerprints and investigate with the host before reapproving.
- **Attendance could not be saved / storage unavailable:** sharing stops safely. Free disk space or repair access to the protected data folder, then restart LANCast and create a new session. History retains only activity saved before the error. An unsuccessful CSV export preserves the previous report.
- **Cannot start / incomplete identity:** close LANCast and restore a protected backup or seek deliberate repair. Do not delete existing identity or account files to bypass the error.
- **Poor playback:** try Low bandwidth and a wired LAN. Current virtual-desktop tests do not establish a physical performance rating.

Settings & diagnostics shows the local version/profile, adapter/subnet, capture backend, missing elements, TLS signaling and WebRTC UDP 49152–49215 policy, the latest peer transport error, and actually observed media throughput when available. No latency or connection-quality values are invented.

History timestamps use this computer's local timezone, including its offset. CSV timestamps remain UTC for consistent records across devices. For an interrupted session, the recovery end timestamp records when interruption was detected at startup; connected time remains the last saved duration. Narrow windows wrap sharing/viewer actions so Stop, Leave and confirmation controls remain reachable.

On Ubuntu Wayland, using the system's **Stop Screen Sharing** control ends that source permission, including while LANCast is paused. Select and preview a source again before broadcasting. Unlocking or waking Ubuntu also requires an explicit new source selection; sharing does not resume automatically.
