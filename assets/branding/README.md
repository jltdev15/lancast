# LANCast artwork

The blue monitor/cast mark identifies the host-and-viewer application. The purple
monitor/play mark identifies the restricted LANCast Viewer application.

- `lancast.svg` / `lancast-viewer.svg`: scalable icon masters.
- `*-16.png` through `*-512.png`: transparent raster icons for desktop launchers.
- `*.ico`: Windows icons containing seven sizes, 16–256 pixels.
- `*-128.rgba`: 128 × 128 straight-alpha RGBA bytes embedded by iced.
- `*-logo.svg` / `*-logo.png`: horizontal logos for light backgrounds.
- `*-logo-dark.svg` / `*-logo-dark.png`: light lettering for dark backgrounds.
- `branding-preview.png`: a contact sheet showing both roles.

The original artwork is covered by the project's MIT license. Wordmark paths
were outlined from DejaVu Sans; its notice is in `TYPEFACE-NOTICE.txt`. SVG logos
do not require an installed font. Regenerate with `python3 scripts/generate-branding.py`
on a development machine with Cairo, librsvg, DejaVu Sans and Pillow. None of
these asset-generation tools is an added application runtime dependency.

Ubuntu desktop filenames, icon names and the running window's app ID must agree:
`org.lancast.LANCast` or `org.lancast.LANCast.Viewer`. Windows embeds the matching
ICO in the executable and uses it for the installer, uninstaller and shortcut.
