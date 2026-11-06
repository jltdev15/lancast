# Windows x64 offline packages

Version 0.2.11 raises the session limit to 25 viewers and includes the shared fixes through 0.2.10. Both profile installers are in `dist/`. See [installation instructions and verification scope](../../docs/PARTICIPANT_CAPACITY.md).

Version 0.2.8 includes shared [protocol stress fixes](../../docs/PROTOCOL_STRESS.md). Cross-build and archive-integrity checks are separate from native Windows testing, which remains pending. Protocol 2 compatibility is retained.

Version 0.2.7 carries the shared [storage/crash hardening](../../docs/STORAGE_AND_OFFLINE_AUDIT.md). Both MSVC profile builds and Clippy checks passed on Ubuntu; both NSIS archives passed CRC and all 1,374 payload hashes per profile; native Windows storage failures, ACLs and broader acceptance remain pending. Protocol 2 and the working viewer ICE path are unchanged.

Version 0.2.6 updates the shared media actor to ingest frames on arrival and refreshes the UI at a cadence suitable for the 25 FPS profile. [Ubuntu service benchmarks](../../docs/PERFORMANCE.md) measure this fix; Windows 0.2.6 performance remains unmeasured on native hardware. Both 0.2.6 installer profiles passed MSVC builds, archive CRC and all payload-manifest hashes per profile.

The 0.2.5 installers add role-specific executable, setup, uninstall and shortcut icons. They retain the 0.2.4 viewer ICE adapter-name fix. See [the reconnect fix report](../../docs/WINDOWS_VIEWER_FIX.md) and [branding checks](../../docs/BRANDING.md). The user confirmed playback using Ubuntu 0.2.3 and Windows viewer 0.2.4, then reported successful Ubuntu reinstallation and basic playback in both Ubuntu→Windows and Windows→Ubuntu directions in the 0.2.5 installer context. [Latest user reports and scope](../../docs/verification/v0.2.5/native-host-viewer-confirmation.json). Protocol 2 is unchanged; native Windows 0.2.5 appearance and broader native acceptance remain pending.

The native application uses MSVC, GStreamer MSVC x64 and Windows Graphics Capture
through `d3d11screencapturesrc`. Monitor capture is exposed; application-window
capture remains disabled pending native verification. Use a supported Windows
10/11 x64 desktop with WGC/D3D11 capability. Basic native Windows hosting with Ubuntu playback is user-confirmed; remaining Windows lifecycle, fault and security acceptance is pending.

Separate `host-and-viewer` and `viewer-only` NSIS installers use the same codebase.
The latter enforces host denial in the application service, not a UI preference.
Installers are unsigned and install per user without downloads or firewall changes.
They bundle six required GStreamer plugins, their audited DLL import closure, the
needed app-local Microsoft CRT DLLs, Rust notices, official GStreamer distribution
notices and corresponding LGPL runtime sources/build recipes. Windows system DLLs
remain OS prerequisites. `runtime-manifest.json` records files, hashes and imports.

Use the installed shortcut / `lancast.cmd`: the launcher sets its private DLL,
plugin and scanner paths rather than inheriting another GStreamer installation.
The executable lives beside its private DLLs in `runtime/bin`; the scanner uses
that working directory and a separate per-user LANCast plugin registry.
Packaged direct EXE launches apply the same private paths at process entry.
Launch the GUI as a normal user. Upgrade replaces the private runtime so obsolete
plugins cannot survive. Close the app first. Normal uninstall preserves per-user
identity/settings/history; deliberate data removal is documented in the admin guide.

For a native build, install Rust MSVC 1.99.1, a C/C++ build toolchain including
the Windows SDK resource compiler (`rc.exe`), Python, NSIS
and the verified official GStreamer 1.26.11 MSVC runtime/development MSI pair.
Build-time dependency downloads are separate from offline installation/runtime.
Stage authorized app-local x64 Microsoft CRT redist DLLs and their license terms;
review Microsoft's distributor terms before public redistribution. The official
v14 redist download used here is version 14.51.36247. No debug CRT or Windows SDK
files are redistributed.

```powershell
.\packaging\windows\build.ps1 -GStreamerMsvcRoot C:\gstreamer\1.0\msvc_x86_64 `
  -CrtRedistRoot C:\staging\crt-x64 -RuntimeNotices C:\staging\runtime-notices
# Repeat with -ViewerOnly for student machines.
```

`RuntimeNotices` should include provenance/license terms and the corresponding
LGPL source archives. `stage-runtime-sources.py --cerbero PATH --output PATH`
downloads those archives **at build time**, verifies hashes from official Cerbero
1.26.11 recipes and includes those recipes/patches. The runtime builder rejects
missing non-system imports and unsupported PE architectures.

This Linux workspace also cross-builds against the actual MSVC target using
cargo-xwin 0.23.1, LLVM 22, Microsoft CRT 14.44/SDK 10.0.26100 and the same verified
GStreamer MSI files. Release LTO is disabled for that cross build; optimization
remains enabled. A cross build and NSIS compilation are not native installation,
capture, codec initialization, ACL, strong-host or mixed-OS interoperability tests.

Native clean-machine acceptance must install each profile with WAN disconnected,
run the installed shortcut without a global GStreamer/CRT installation, check
diagnostics, create/pair/join/approve/view, pause/resume/stop/end, test UAC/lock/sleep,
inspect current-user-only storage DACLs and selected-interface UDP/TCP, then
upgrade/reinstall/uninstall while retaining data. Repeat traffic attribution with
WAN present. No native Windows result is inferred from Wine; the workspace Wine
runtime could not initialize and did not validate these artifacts.

Official inputs:

- [GStreamer MSI distribution and SHA-256 files](https://gstreamer.freedesktop.org/data/pkg/windows/1.26.11/msvc/)
- [Cerbero build recipes](https://github.com/GStreamer/cerbero/tree/1.26.11)
- [Microsoft v14 redistributable](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)
- [Microsoft redistribution terms](https://learn.microsoft.com/en-us/cpp/windows/redistributing-visual-cpp-files)
- [cargo-xwin](https://github.com/rust-cross/cargo-xwin)
