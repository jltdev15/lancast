# Administrator and deployment guide

## Installation profiles and trust boundary

Use the full `lancast` build for presenter computers and the separately compiled `lancast-viewer` package for student machines. `cargo build -p lancast --features viewer-only` compiles the restriction into the application service: setup and host permits are denied even if a UI command is invoked directly. It is not a writable settings toggle. The packages install the same executable name and conflict with each other.

A local administrator account authorizes hosting on that installation. It does not certify an institution-approved teacher. OS administrators can replace the binary or change local data; institution-wide provisioning is future work. Run normal sessions as the logged-in desktop user, never as root/Windows Administrator.

## Local credentials and recovery

The first host account is created through an explicit setup screen; there is no default account/password. Choose a unique password of 12–256 bytes. Hashes use Argon2id with a fresh salt, 64 MiB memory, three iterations, one lane and a 32-byte output. Login is rate limited after five failures. Password change requires the current password. None of these commands are exposed to LAN clients.

There is no password-reset server or online recovery. If credentials are lost, close LANCast, deliberately move the entire per-user data directory to a protected backup, then launch with a fresh directory and create a new account. This reprovisions the host identity and loses the active installation's history/trusted-host list. Preserve/export needed records first if possible. Viewers must compare and explicitly approve the new certificate. Do not edit a database row to bypass authentication or silently replace a trusted certificate.

Normal data directories come from OS per-user conventions (`ProjectDirs`), typically `~/.local/share/lancast` on Linux and a per-user Local AppData location on Windows. Settings shows the exact path. `--data-dir` supports isolated test/deployment profiles. One instance holds an exclusive lock on that directory.

The directory contains `lancast.sqlite3` (+ SQLite WAL/SHM), `host-cert.der`, `host-key.der`, `instance.lock` and rotating diagnostic logs. Back up the database consistently while the app is closed. Protect the private key and database together. UNIX directory/file modes are 0700/0600. Windows inherited per-user ACLs still need the native security audit listed in the verification report.

## Host pairing

Viewers inspect the host certificate before a join. Compare the entire SHA-256 fingerprint against the host dashboard through an independent trusted channel: visually on the teacher's screen, in person, or another trusted institutional channel. An mDNS title/IP/fingerprint is not proof of identity.

Inspection alone does not save trust and sends no application messages. Explicit user approval stores an endpoint-associated pin. A changed pin blocks joining and shows both fingerprints on inspection. Investigate an unexpected change; deliberate reapproval is required. A moved host at a new endpoint must be paired again. The app does not silently follow an identically named session.

## LAN adapters and firewalls

Select the Ethernet/Wi-Fi interface explicitly. The app shows its IPv4 address and subnet. Linux permits only physical interfaces with a device backing entry and excludes virtual/VPN naming patterns. Windows source queries hardware/type flags; that path is pending native tests. Public addresses, IPv6, broadcast/network destinations, DNS hostnames and other subnets are rejected.

The app binds TCP 47100 to that selected IPv4 address and confines Linux sockets to the selected device. Windows requires strong-host mode and sets the outgoing interface index. Adapter removal or address change ends the session. Recreate it after selecting the correct adapter; there is no silent interface migration.

For the selected private interface/subnet only, permit:

- TCP 47100 inbound to the host executable, from viewers on that subnet; return traffic is required.
- UDP 5353 mDNS/DNS-SD on the selected interface to `224.0.0.251` when automatic discovery is desired.
- No public STUN/TURN, relay, UPnP, NAT-PMP or router forwarding. TLS media shares the TCP service port; this version has no separate UDP media port range.

Apply firewall changes using the OS's normal elevated administrator workflow. Scope rules to the app, selected local address/subnet/interface and Windows Private profile. Record their names so they can be removed later. Do not disable the firewall globally. The development packages intentionally install no firewall rules automatically.

Guest Wi-Fi isolation or VLAN separation can prevent both discovery and the direct connection. Manual numeric IP helps only when multicast discovery alone is blocked. The selected subnet is a policy boundary, not a mechanism to defeat network isolation.

## Offline packaging and deployment status

The Ubuntu development packages contain the application and local icon/docs, with explicit system runtime dependencies. They do not fetch anything. They are **not complete clean-machine offline installers**, because the matching dependency closure has not been bundled and validated on a disconnected clean Ubuntu image. The machine-local `.build/sysroot` is a compiler aid, not a redistribution bundle, and contains unused/missing optional plugin dependencies.

Before an offline release, obtain the matching Ubuntu 26.04 amd64 dependency closure on a connected staging machine, include package checksums and redistribution notices, and test installation with WAN disconnected. PipeWire, the desktop's ScreenCast portal/backend and a functioning graphical session remain external OS services. Do not replace this with an `apt install` command and call it offline packaging.

Windows NSIS and native build configurations are provided. Stage a matching MSVC GStreamer runtime and notices before packaging. The launcher supplies deterministic runtime/plugin paths. No Windows installer has been built, signed or tested here. Audit inherited ACLs, strong-host behavior, capture permissions, plugin search paths and firewall installation/removal on Windows before release. There is no signing certificate/configured signing process in this workspace.

## Records, upgrades and removal

Attendance retains full names, reported computer names, LAN IPs, join/leave timestamps, connected duration and status. Names are self-reported. Rejoins with a valid reconnect credential reuse the participant ID; duplicate names remain distinct. Exported CSV quotes fields and prefixes possible spreadsheet formulas. Handle exported files under your institution's data policy.

Settings provides manual retention or automatic deletion of ended records after 30/90 days. Retention is applied at startup and when changed. Deleting history removes session/attendance tables and compacts the database; it does not delete administrator credentials or host identity. General diagnostics contain event codes rather than participant names or screen content.

Normal package upgrades and uninstall preserve per-user data. To remove all local data, close LANCast and deliberately delete the exact directory shown in settings after backing up/exporting needed records. Private backups and exported CSVs are not deleted by the app. Removing/reprovisioning identity changes trust and requires reapproval by viewers.
