#!/usr/bin/env python3
"""Build-time source staging for the LGPL parts of GStreamer 1.26.11.

Use the official Cerbero 1.26.11 source checkout/archive. Recipe hashes verify
the exact corresponding upstream tarballs; Cerbero supplies patches/recipes.
This script is never invoked by an installer or the running application.
"""
import argparse
import concurrent.futures
import hashlib
import json
import pathlib
import re
import shutil
import subprocess
import tarfile

parser = argparse.ArgumentParser()
parser.add_argument('--cerbero', type=pathlib.Path, required=True)
parser.add_argument('--output', type=pathlib.Path, required=True)
args = parser.parse_args()
args.output.mkdir(parents=True, exist_ok=True)
items = []
for recipe, component, version, url in [
    *[(p + '-1.0', p, '1.26.11', f'https://gstreamer.freedesktop.org/src/{p}/{p}-1.26.11.tar.xz')
      for p in ('gstreamer', 'gst-plugins-base', 'gst-plugins-good', 'gst-plugins-bad')],
    ('glib', 'glib', '2.80.5', 'https://download.gnome.org/sources/glib/2.80/glib-2.80.5.tar.xz'),
    ('proxy-libintl', 'proxy-libintl', '0.4', 'https://codeload.github.com/frida/proxy-libintl/tar.gz/refs/tags/0.4'),
]:
    text = (args.cerbero / 'recipes' / (recipe + '.recipe')).read_text()
    checksum = re.search(r"tarball_checksum\s*=\s*'([a-f0-9]{64})'", text).group(1)
    extension = '.tar.gz' if component == 'proxy-libintl' else '.tar.xz'
    items.append({'component': component, 'version': version, 'url': url,
                  'sha256': checksum, 'file': component + '-' + version + extension})


def fetch(item):
    path = args.output / item['file']
    if not path.exists() or hashlib.sha256(path.read_bytes()).hexdigest() != item['sha256']:
        subprocess.run(['curl', '-fL', '--retry', '3', '--connect-timeout', '20',
                        '--output', str(path), item['url']], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    if hashlib.sha256(path.read_bytes()).hexdigest() != item['sha256']:
        raise ValueError('Source checksum mismatch: ' + str(path))
    # Reproduce top-level copyright/license/author notices alongside the source.
    with tarfile.open(path) as archive:
        for member in archive.getmembers():
            parts = pathlib.PurePosixPath(member.name).parts
            if len(parts) == 2 and member.isfile() and parts[-1].upper().startswith(('COPYING', 'LICENSE', 'AUTHORS', 'NOTICE', 'COPYRIGHT')):
                destination = args.output / 'notices' / item['component'] / parts[-1]
                destination.parent.mkdir(parents=True, exist_ok=True)
                with archive.extractfile(member) as source, destination.open('wb') as target:
                    shutil.copyfileobj(source, target)
    print(item['file'], flush=True)


with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
    list(pool.map(fetch, items))
with tarfile.open(args.output / 'cerbero-1.26.11-build-recipes.tar.gz', 'w:gz') as archive:
    archive.add(args.cerbero, arcname='cerbero-1.26.11', filter=lambda m: None if '/.git/' in m.name else m)
(args.output / 'source-manifest.json').write_text(json.dumps(items, indent=2) + '\n')
(args.output / 'README.txt').write_text(
    'Corresponding upstream LGPL runtime sources, with official Cerbero build recipes/patches.\n'
    'The DLLs remain dynamically replaceable in runtime/bin and runtime/lib/gstreamer-1.0.\n'
    'This application does not prohibit reverse engineering for debugging modifications to\n'
    'these LGPL libraries. Other dependencies retain their supplied license terms.\n')
