#!/usr/bin/env python3
"""Collect locked Rust dependency metadata and supplied license/notice files.

Run after cargo fetch. This records upstream declarations, not a legal opinion.
Includes all lock-resolved platforms so one notice set covers both app profiles.
"""
import argparse
import json
import pathlib
import shutil
import subprocess

parser = argparse.ArgumentParser()
parser.add_argument('output', type=pathlib.Path)
args = parser.parse_args()
project = pathlib.Path(__file__).resolve().parents[1]
metadata = json.loads(subprocess.check_output(
    ['cargo', 'metadata', '--offline', '--locked', '--format-version', '1'], cwd=project))
output = args.output.resolve()
output.mkdir(parents=True, exist_ok=True)
manifest = []
for package in sorted(metadata['packages'], key=lambda p: (p['name'], p['version'])):
    if package['source'] is None:
        continue
    root = pathlib.Path(package['manifest_path']).parent
    name = package['name'] + '-' + package['version']
    files = set()
    for pattern in ('LICENSE*', 'LICENCE*', 'COPYING*', 'NOTICE*', 'COPYRIGHT*',
                    'license*', 'licenses/*', 'LICENSES/*'):
        files.update(p for p in root.glob(pattern) if p.is_file())
    if package.get('license_file'):
        files.add(root / package['license_file'])
    notices = []
    for file in sorted(files):
        relative = file.relative_to(root)
        destination = output / 'rust' / name / relative
        destination.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(file, destination)
        notices.append(destination.relative_to(output).as_posix())
    manifest.append({key: package.get(key) for key in
                     ('name', 'version', 'license', 'repository', 'source')} |
                    {'notice_files': notices})
(output / 'rust-dependencies.json').write_text(json.dumps(manifest, indent=2) + '\n')
(output / 'README.txt').write_text(
    'Third-party Rust dependency notices\n\n'
    'rust-dependencies.json records the locked crates and upstream license declarations.\n'
    'Supplied license, copyright and notice files are reproduced under rust/.\n'
    'A crate may declare its license in package metadata without shipping a separate\n'
    'notice file. Corresponding crate sources are available by exact name/version\n'
    'from https://crates.io/ and the recorded upstream repositories.\n'
    'GStreamer and OS runtime notices are supplied separately by their distributors.\n')
print(f'Collected metadata for {len(manifest)} locked third-party crates in {output}')
