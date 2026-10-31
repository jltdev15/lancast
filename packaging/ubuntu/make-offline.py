#!/usr/bin/env python3
"""Assemble a verified dependency cache and separately compiled app profiles."""
import argparse,hashlib,json,os,pathlib,shutil,subprocess,tarfile,tempfile,tomllib,uuid
p=argparse.ArgumentParser();p.add_argument('--cache',type=pathlib.Path,required=True);p.add_argument('--host',type=pathlib.Path,required=True);p.add_argument('--viewer',type=pathlib.Path,required=True);p.add_argument('--output',type=pathlib.Path,required=True);a=p.parse_args()
project=pathlib.Path(__file__).resolve().parents[2];a.output.mkdir(parents=True,exist_ok=True)
version=tomllib.loads((project/'Cargo.toml').read_text())['workspace']['package']['version']
for package, expected in [(a.host,'lancast'),(a.viewer,'lancast-viewer')]:
 actual=subprocess.check_output(['dpkg-deb','-f',str(package),'Package'],text=True).strip()
 if actual!=expected:raise ValueError(f'Expected {expected}, got {actual}')
 if subprocess.check_output(['dpkg-deb','-f',str(package),'Version'],text=True).strip()!=version+'~dev1':raise ValueError('Package/source version mismatch')
 if subprocess.check_output(['dpkg-deb','-f',str(package),'Architecture'],text=True).strip()!='amd64':raise ValueError('Unsupported package architecture')
# Keep completed payloads immutable: a running installer/test may hold a bind
# mount of an earlier stage. Replacing files there would break its local cache.
(project/'.build').mkdir(exist_ok=True)
stage=pathlib.Path(tempfile.mkdtemp(prefix='offline-release-',dir=project/'.build'))
stage.chmod(0o755)
(stage/'packages').mkdir();shutil.copy(a.cache/'dependency-manifest.json',stage)
manifest=json.loads((stage/'dependency-manifest.json').read_text())
for item in manifest['packages']:
 path=stage/item['file'];shutil.copy(a.cache/item['file'],path)
 if hashlib.sha256(path.read_bytes()).hexdigest()!=item['sha256']:raise ValueError('Dependency checksum mismatch: '+str(path))
(stage/'empty-sources').mkdir();(stage/'empty-lists').mkdir();(stage/'offline.sources.list').write_text('');
(stage/'apps').mkdir();shutil.copy(a.host,stage/'apps/host.deb');shutil.copy(a.viewer,stage/'apps/viewer.deb');shutil.copy(project/'packaging/ubuntu/install-offline.sh',stage/'install.sh');(stage/'install.sh').chmod(0o755)
subprocess.run(['python3',str(project/'packaging/ubuntu/repository-index.py'),str(stage)],check=True)
shutil.copytree(project/'docs',stage/'docs');shutil.copy(project/'README.md',stage);shutil.copy(project/'LICENSE',stage)
subprocess.run(['python3',str(project/'packaging/collect-rust-notices.py'),str(stage/'third-party')],check=True)
(stage/'OFFLINE-INSTALL.txt').write_text('LANCast offline installer — Ubuntu 26.04 amd64 GNOME desktop\n\nRun: sudo ./install.sh host\nOr:  sudo ./install.sh viewer\n\nAll runtime dependencies and both app profiles are supplied locally. The installer verifies SHA-256 hashes, uses only a temporary file-based APT source and --no-download, preserving compatible installed dependencies. An existing compatible Ubuntu desktop session is required for capture and display; this is not an operating system installer. Profile changes require explicitly uninstalling the conflicting profile first. No firewall rules or user data are removed.\n\nThe app and bundle are unsigned. SHA256SUMS detects damaged/mismatched files; obtain the bundle through a trusted channel. Runtime copyright/license notices are installed with each Ubuntu package under /usr/share/doc. Ubuntu package sources are identified by the dependency manifest; see https://archive.ubuntu.com/ubuntu/ for corresponding distribution sources.\n')
files=sorted(p for p in stage.rglob('*') if p.is_file());(stage/'SHA256SUMS').write_text(''.join(hashlib.sha256(p.read_bytes()).hexdigest()+'  '+p.relative_to(stage).as_posix()+'\n' for p in files))
archive=a.output/f'LANCast-{version}-Ubuntu26.04-amd64-offline.tar.gz'
with tempfile.NamedTemporaryFile(dir=a.output,prefix=archive.name+'.',suffix='.partial',delete=False) as f:
 temporary=pathlib.Path(f.name)
 with tarfile.open(fileobj=f,mode='w:gz',compresslevel=1) as t:t.add(stage,arcname='LANCast-offline')
 f.flush();os.fsync(f.fileno())
temporary.chmod(0o644);os.replace(temporary,archive)
current=project/'.build/offline-release'
if current.exists() and not current.is_symlink():
 current.rename(project/'.build'/('offline-release-previous-'+uuid.uuid4().hex))
link=project/'.build'/('.offline-current-'+uuid.uuid4().hex)
link.symlink_to(stage.name,target_is_directory=True);os.replace(link,current)
print('Immutable payload: '+str(stage))
print(archive)
