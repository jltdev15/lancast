#!/usr/bin/env python3
"""Build an offline-only APT index; retain compatible installed dependencies."""
import argparse
import hashlib
from pathlib import Path
import subprocess
from urllib.parse import quote

p = argparse.ArgumentParser()
p.add_argument('bundle', type=Path)
a = p.parse_args()
paragraphs = []
for path in sorted([*a.bundle.glob('apps/*.deb'), *a.bundle.glob('packages/*.deb')]):
    control = subprocess.check_output(['dpkg-deb', '--field', str(path)], text=True).strip()
    relative = quote(path.relative_to(a.bundle).as_posix(), safe='/')
    digest = hashlib.file_digest(path.open('rb'), 'sha256').hexdigest()
    paragraphs.append(f'{control}\nFilename: {relative}\nSize: {path.stat().st_size}\nSHA256: {digest}\n\n')
(a.bundle / 'Packages').write_text(''.join(paragraphs))
print(f'Indexed {len(paragraphs)} local package archives.')
