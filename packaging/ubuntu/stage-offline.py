#!/usr/bin/env python3
"""Build-time Ubuntu dependency closure from authenticated OS APT metadata.
No root access and no modifications to the host package database.
"""
import argparse, concurrent.futures, hashlib, json, pathlib, shlex, subprocess, urllib.parse
p=argparse.ArgumentParser();p.add_argument('--app',required=True,type=pathlib.Path);p.add_argument('--output',required=True,type=pathlib.Path);p.add_argument('--baseline-status',type=pathlib.Path);args=p.parse_args()
root=args.output.resolve();debs=root/'packages';debs.mkdir(parents=True,exist_ok=True)
cmd=['apt-get','--print-uris','--yes','--no-install-recommends','-o','Dir::State::status=/dev/null','-o','Debug::NoLocking=1','install',str(args.app.resolve()),'xdg-desktop-portal-gnome','pipewire','wireplumber','ca-certificates']
if args.baseline_status:
 for paragraph in args.baseline_status.read_text().split('\n\n'):
  fields=dict(line.split(': ',1) for line in paragraph.splitlines() if ': ' in line and not line[0].isspace())
  if fields.get('Status')=='install ok installed':cmd.append(fields['Package'])
plan=subprocess.check_output(cmd,text=True);(root/'apt-resolution.txt').write_text(plan)
entries=[shlex.split(line) for line in plan.splitlines() if line.startswith("'")]
entries=[e for e in entries if not e[0].startswith('file:')]
names=list(dict.fromkeys(e[1].split('_')[0] for e in entries))
metadata=subprocess.check_output(['apt-cache','show','--no-all-versions',*names],text=True)
(root/'apt-package-metadata.txt').write_text(metadata)
byfile={}
for paragraph in metadata.split('\n\n'):
 fields={line.split(': ',1)[0]:line.split(': ',1)[1] for line in paragraph.splitlines() if ': ' in line and not line[0].isspace()}
 if 'Filename' in fields:byfile[fields['Filename']]=fields

def download(e):
 url,name,size,*_=e
 if '/' in name or name in ('.','..'):raise ValueError('Invalid APT filename')
 archive=urllib.parse.unquote(urllib.parse.urlsplit(url).path).split('/ubuntu/',1)[1]
 meta=byfile[archive];expected=meta['SHA256'];dest=debs/name
 def valid():return dest.exists() and dest.stat().st_size==int(size) and hashlib.sha256(dest.read_bytes()).hexdigest()==expected
 if not valid():
  temp=dest.with_suffix('.part');url=url.replace('http://','https://',1)
  subprocess.run(['curl','--fail','--location','--retry','3','--silent','--show-error','--connect-timeout','10','--speed-time','15','--speed-limit','1024','--max-time','60',url,'-o',str(temp)],check=True)
  temp.replace(dest)
 if not valid():raise ValueError('APT checksum mismatch: '+name)
 return {'file':'packages/'+name,'package':meta['Package'],'version':meta['Version'],'architecture':meta['Architecture'],'sha256':expected,'bytes':int(size),'source':url}
with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
 results=list(pool.map(download,entries))
manifest={'format':1,'target':'Ubuntu 26.04 amd64 GNOME desktop','dependency_resolution':'empty dpkg status; no Recommends; existing signed APT indexes','packages':results}
(root/'dependency-manifest.json').write_text(json.dumps(manifest,indent=2)+'\n')
print(f'Verified {len(results)} dependency archives, {sum(r["bytes"] for r in results)/1e6:.1f} MB')
