#!/usr/bin/env python3
"""Check app-process strace destinations, not unrelated machine-wide traffic."""
import argparse
import collections
import ipaddress
import json
from pathlib import Path
import re

p = argparse.ArgumentParser()
p.add_argument('--trace', type=Path, action='append', required=True)
p.add_argument('--lan-address', type=ipaddress.IPv4Address, required=True)
p.add_argument('--routes', type=Path, required=True)
p.add_argument('--wan', choices=['absent', 'route-present'], required=True)
p.add_argument('--scope', choices=['service', 'installed-gui'], default='service')
p.add_argument('--output', type=Path, required=True)
a = p.parse_args()
routes = json.loads(a.routes.read_text())
has_default = any(r.get('dst') == 'default' for r in routes)
if (a.wan == 'absent') == has_default:
    raise SystemExit('Route evidence does not match the stated WAN mode')
counts = collections.Counter()
violations = []
for path in a.trace:
    for line in path.read_text().splitlines():
        if 'sa_family=AF_INET6' in line:
            violations.append('Unexpected IPv6 destination')
        for port, address in re.findall(r'sin_port=htons\((\d+)\), sin_addr=inet_addr\("([\d.]+)"\)', line):
            ip = ipaddress.IPv4Address(address)
            port = int(port)
            counts[(address, port)] += 1
            if ip == a.lan_address and port != 53:
                continue  # The TCP fault fixture also has a private proxy port.
            if ip.is_loopback and port >= 1024:
                continue  # mdns-sd's internal polling-thread notification socket.
            if address == '224.0.0.251' and port == 5353:
                continue
            violations.append(f'Unexpected destination {address}:{port}')
report = {
    'method': f'strace -f outgoing connect/sendto/sendmsg/sendmmsg of {"installed GUI" if a.scope == "installed-gui" else "test executable"} and children; excludes build tools and unrelated OS traffic',
    'scope': a.scope,
    'wan': a.wan,
    'routes': routes,
    'selected_lan_address': str(a.lan_address),
    'ipv4_destination_references': sum(counts.values()),
    'destinations': [{'address': ip, 'port': port, 'references': n} for (ip, port), n in sorted(counts.items())],
    'violations': sorted(set(violations)),
    'limits': f'Same-machine {"installed X11 GUI" if a.scope == "installed-gui" else "service/decoder"} workflow; private veth for WAN-absent mode. A default route is route availability, not a public connectivity probe. No physical two-device or Wayland traffic audit is inferred.',
}
a.output.write_text(json.dumps(report, indent=2) + '\n')
if not counts or violations:
    raise SystemExit('Network audit failed; inspect the report')
print(f'Network audit passed: {sum(counts.values())} IPv4 destination references, no public/DNS/IPv6 destination; WAN {a.wan}.')
