# LANCast 0.2.5 branding

LANCast now has a blue monitor/cast icon and LANCast Viewer has a purple
monitor/play icon, with matching scalable wordmarks and PNG/ICO exports.
See [the assets and formats](../assets/branding/README.md).

The generic Ubuntu running-window icon came from a missing platform application
ID. The window now sets the exact desktop-file ID through iced's Linux platform
settings; the global application settings ID alone does not set the Wayland
`app_id`. Both desktop profiles install SVG and PNG hicolor icons and matching
`StartupWMClass` values. The app also embeds a role-specific window icon for
X11/Windows and displays the mark in its sidebar.

Windows builds embed an ICO resource using the SDK resource compiler (or
`llvm-rc`). The offline installer uses the same role-specific ICO for setup,
uninstall, the Start menu shortcut and the installed-app entry. Building on
Windows now requires the Windows SDK resource compiler, normally supplied with
the C/C++ build tools; `RC` can select its path.

Subsequent [user confirmations](verification/v0.2.5/native-host-viewer-confirmation.json) establish basic Windows-host→Ubuntu-viewer playback. They do not explicitly confirm icon/shortcut appearance. Subsequent distribution cleanup retains only the latest release essentials.

This update changes branding, window identity and packaging. Protocol 2 and the
working Windows 0.2.4 ICE fix are retained. It does not establish new Windows
hosting or broader interoperability acceptance. Earlier release artifacts were preserved during the branding build; older files
were subsequently removed from `dist` at the user's request.

Ubuntu host 0.2.5 was installed through the offline installer. The reviewed and
actual package changes contained only `lancast` (0.2.3 → 0.2.5). APT manual flags
and the existing profile's file hashes were unchanged. The installed binary,
launcher and icon match the verified package; Ubuntu processed its hicolor icon
cache and desktop-menu triggers.

Verification is limited to the affected paths: host/viewer Linux Clippy, release
builds, own-window visual checks, Wayland app IDs, desktop/icon package contents,
Windows resource embedding, and installer payload integrity. Native Windows
0.2.5 icon/shortcut appearance still needs confirmation on Windows.
Both Windows installers passed archive CRC checks and all 1,298 manifest file
hashes per profile. Each executable and setup contains all seven matching ICO
images. Receipts and own-window screenshots are in [verification/v0.2.5](verification/v0.2.5).

After upgrading, close and reopen LANCast to apply its window identity and icon.
An already pinned launcher may need to be unpinned and pinned again if the desktop
retains its previous cached icon.
