# Ubuntu 26.04 amd64 offline distribution

Version 0.2.11 raises the session limit to 25 viewers. Both role packages and the complete offline archive are in `dist/`. See [installation instructions and verification scope](../../docs/PARTICIPANT_CAPACITY.md).

Current 0.2.8 adds [protocol stress fixes](../../docs/PROTOCOL_STRESS.md) and passed a disconnected 0.2.7→0.2.8 upgrade, missing-binary repair, profile switch and purge with fixture data preserved.

Current 0.2.7: [storage, crash recovery and installed-GUI offline verification](../../docs/STORAGE_AND_OFFLINE_AUDIT.md), including a disconnected 0.2.6→0.2.7 upgrade, repair, explicit profile switch and purge with fixture data preserved. Clean graphical GNOME installation remains a separate pending check.

The offline archive includes both compiled app profiles and a manifest of 472
matching Ubuntu runtime packages. Use a compatible Ubuntu GNOME desktop; it is
not an operating system image. Installation never downloads a dependency.

Extract the archive, then run `sudo ./install.sh host` or `sudo ./install.sh viewer`.
The script checks OS/architecture and SHA-256, creates a private local APT cache,
disables external sources/indexes, and uses `--no-download --no-remove`.
To switch profiles, explicitly remove `lancast`/`lancast-viewer` first. Reinstall
and ordinary upgrades preserve the per-user database, credentials and host identity.
No firewall changes are made. The app and archive are unsigned. A newer or incompatible installed package baseline may require a refreshed dependency bundle; the installer refuses automatic removals/downgrades.

Build-time staging needs internet and a matching Ubuntu APT configuration:

```bash
python3 packaging/ubuntu/stage-offline.py --help
# Resolve against an empty status plus the official Ubuntu Base baseline.
python3 packaging/ubuntu/stage-offline.py --app dist/lancast_0.2.6~dev1_amd64.deb \
  --baseline-status /path/to/base/var/lib/dpkg/status --output .build/offline-ubuntu
cargo build --release --locked -p lancast
cp target/release/lancast .build/lancast-host
cargo build --release --locked -p lancast --features viewer-only
cp target/release/lancast .build/lancast-viewer
packaging/ubuntu/build-deb.sh "$PWD/.build/lancast-host" host
packaging/ubuntu/build-deb.sh "$PWD/.build/lancast-viewer" viewer
python3 packaging/ubuntu/make-offline.py --cache .build/offline-ubuntu \
  --host dist/lancast_0.2.6~dev1_amd64.deb \
  --viewer dist/lancast-viewer_0.2.6~dev1_amd64.deb --output dist
```

The workspace-local toolchain uses `source scripts/env.sh` and
`export RUSTUP_TOOLCHAIN=stable` before these build helpers. A normally installed
toolchain uses the version pinned by `rust-toolchain.toml`.

Disconnected verification uses a freshly extracted official Ubuntu Base 26.04.1
amd64 rootfs (SHA-256
`a496a960472ce474a59590b8987d3a1135d3cbef1991f3b1abe8cacfea8bf85a`):

```bash
unshare --user --map-auto --map-root-user --net --mount --pid --fork \
  /bin/bash scripts/verification/offline-root-test.sh \
  "$PWD/.build/fresh-root" "$PWD/.build/offline-release"
```

The test runs in private user/mount/PID/network namespaces, installs host,
removes the app binary, verifies an offline repair reinstall restores its exact hash, explicitly switches to viewer-only, checks `--version`,
`--diagnose` and `dpkg --audit`. No network interfaces/routes are provided.
Subordinate UID/GID mappings are required for package service users. This is
dependency/install verification; repeat on a clean physical GNOME desktop
for portal/display integration and actual user upgrade/uninstall acceptance.

Ubuntu archives install their copyright notices under `/usr/share/doc`.
`dependency-manifest.json` identifies package versions, repositories and hashes.
Rust license/notice files and a locked dependency manifest are included separately.

For upgrade/data-preservation verification, supply a previous immutable bundle and a populated temporary profile as the third/fourth arguments to `offline-root-test.sh`. The 0.2.2 run used the official Base root, installed 0.2.0 first, upgraded/ repaired/switched/purged offline, and retained the profile byte-for-byte. See [the Ubuntu report](../../docs/UBUNTU_VERIFICATION.md).

The installer now generates a temporary file-only APT source from the bundled `Packages` index, and requests only the chosen application. Compatible installed dependencies remain unchanged and new dependencies are marked automatic. It no longer requests all 472 archives as explicit installs. `./install.sh host --simulate` previews the plan without administrator authentication. No remote APT sources or normal OS index paths are used; installation still uses `--no-download --no-remove`. The index is generated at build time by `repository-index.py`.
