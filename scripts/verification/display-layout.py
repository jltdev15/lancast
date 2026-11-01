#!/usr/bin/env python3
"""Shared UI render/input checks on owned Xvfb; no capture permissions needed.

Build display_probe with display-qa. It renders generated fixture state using
production UI code, while the real backend remains unauthenticated. This is not
an installed-app, physical Wayland, or network service acceptance test.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import time
from PIL import Image

p = argparse.ArgumentParser()
p.add_argument('binary', type=Path)
p.add_argument('tag')
p.add_argument('--viewer-only', action='store_true')
p.add_argument('--scales', nargs='+', type=float, choices=[1,1.25,1.5,2], default=[1,1.25,1.5,2])
p.add_argument('--sizes', nargs='+', choices=['640x480','800x600','1180x780'], default=['640x480','800x600','1180x780'])
p.add_argument('--scenarios', nargs='+')
p.add_argument('--resize-cycle', action='store_true')
a = p.parse_args()
root = Path(__file__).resolve().parents[2]
assert a.tag.replace('-', '').replace('_', '').isalnum()
out = root / '.build/gui-walkthrough' / a.tag
out.mkdir(parents=True, exist_ok=False)
(out / 'bin').mkdir()
import shutil
shutil.copy2(a.binary.resolve(), out / 'bin/lancast')
env = dict(os.environ)
for k in ['WAYLAND_DISPLAY','LD_LIBRARY_PATH','GST_PLUGIN_PATH','GST_PLUGIN_SYSTEM_PATH','GST_REGISTRY']:
    env.pop(k, None)
env.update(DISPLAY=':95', XDG_SESSION_TYPE='x11', DBUS_SESSION_BUS_ADDRESS=f'unix:path={out}/no-desktop-bus')
assert not Path('/tmp/.X11-unix/X95').exists()
serverenv = dict(env, LD_LIBRARY_PATH=str(root / '.build/sysroot/usr/lib/x86_64-linux-gnu'))
helper = root / 'scripts/verification/gui-x11.py'
results = []
app = None
serverlog = (out / 'xvfb.log').open('w')
server = subprocess.Popen([str(root / '.build/sysroot/usr/bin/Xvfb'), ':95', '-screen', '0', '2880x2160x24', '-nolisten', 'tcp', '-noreset', '-ac'], env=serverenv, stdout=serverlog, stderr=subprocess.STDOUT)
(root / '.build/gui-walkthrough/xvfb-wrapper.pid').write_text(str(server.pid))
def wait_for(fn, seconds=12):
    deadline=time.monotonic()+seconds
    while True:
        if fn(): return
        assert time.monotonic()<deadline, 'Display fixture timed out'
        time.sleep(.08)
def gui(action,*values):
    subprocess.run(['python3',str(helper),'--pid',str(app.pid),action,*map(str,values)], env=env,check=True,stdout=subprocess.DEVNULL)
request=0
case=None
def query():
    global request
    request+=1
    (case/'query').write_text(str(request))
    def ready():
        try:
            return all(json.loads((case/f).read_text())['request']==request for f in ['texts.json','image.json'])
        except (FileNotFoundError,ValueError): return False
    wait_for(ready)
    return json.loads((case/'texts.json').read_text())['rows'],json.loads((case/'image.json').read_text())
def visible(row,meta):
    x,y,w,h=row['bounds'];cx,cy,cw,ch=row['clip'];scale=meta['scale']
    return w>6 and h>=12 and x>=max(0,cx)-1 and y>=max(0,cy)-1 and x+w<=min(meta['width']/scale,cx+cw)+1 and y+h<=min(meta['height']/scale,cy+ch)+1

def seek(label,sidebar=False):
    for _ in range(16):
        rows,meta=query()
        matches=[r for r in rows if r['text']==label and (r['bounds'][0]<226)==sidebar]
        assert matches, f'Missing label {label}'
        assert all(r['bounds'][3]>=12 for r in matches), f'Collapsed label {label}: {matches}'
        for row in matches:
            if visible(row,meta): return row,meta
        # Use the middle of this specific scroll region, away from nested lists.
        gui('scroll',int((110 if sidebar else 530)*meta['scale']),int(300*meta['scale']),4)
    raise AssertionError(f'Unreachable {label}: {matches}, {meta}')
def click_label(label,sidebar=False):
    row,meta=seek(label,sidebar)
    x,y,w,h=row['bounds'];gui('click',round((x+w/2)*meta['scale']),round((y+h/2)*meta['scale']))
    time.sleep(.2)
def top(sidebar=False):
    _,m=query();gui('scroll',int((110 if sidebar else 530)*m['scale']),int(300*m['scale']),-50)
def action(name):
    assert name in (case/'actions.log').read_text().splitlines(), f'Input did not reach {name}'
def color_bbox(meta):
    im=Image.frombytes('RGBA',(meta['width'],meta['height']),(case/'image.rgba').read_bytes())
    # Only the generated gold border has this exact fixture color.
    from PIL import ImageChops
    red,green,blue=im.convert('RGB').split()
    mask=ImageChops.multiply(red.point(lambda v:255 if v==240 else 0),green.point(lambda v:255 if v==180 else 0))
    mask=ImageChops.multiply(mask,blue.point(lambda v:255 if v==20 else 0))
    bounds=mask.getbbox()
    assert bounds, 'Generated image missing'
    w=bounds[2]-bounds[0];h=bounds[3]-bounds[1]
    assert abs(w/h-1280/720)<.025,(w,h)
    return [w,h]
try:
    wait_for(lambda: subprocess.run(['xdpyinfo'],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL).returncode==0)
    scenarios=['welcome','viewer','settings','history'] if a.viewer_only else ['welcome','host','source','viewer','settings','history','confirm']
    if a.scenarios:
        assert set(a.scenarios).issubset(scenarios)
        scenarios=a.scenarios
    labels={'welcome':['Find a session'],'host':['Pause','End session','Remove'],'source':['Show pointer in shared content','Start broadcasting'],'viewer':['Fit','Fullscreen','Leave session'],'settings':['Change password'],'history':['Delete local history…'],'confirm':['End / leave & close','Cancel']}
    for scale in a.scales:
        for size in a.sizes:
            width,height=map(int,size.split('x'))
            for scenario in scenarios:
                case=out/f'{scale}-{width}x{height}-{scenario}';case.mkdir()
                runenv=dict(env,WINIT_X11_SCALE_FACTOR=str(scale),LANCAST_DISPLAY_OUTPUT=str(case),LANCAST_DISPLAY_SCENARIO=scenario,XDG_CACHE_HOME=str(case/'cache'))
                with (case/'app.log').open('w') as log:
                    app=subprocess.Popen([str(out/'bin/lancast'),'--data-dir',str(case/'profile')],env=runenv,stdout=log,stderr=subprocess.STDOUT)
                    wait_for(lambda: subprocess.run(['python3',str(helper),'--pid',str(app.pid),'locate'],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL).returncode==0)
                    time.sleep(.35)
                    gui('resize',round(width*scale),round(height*scale));time.sleep(.3)
                    rows,meta=query()
                    if a.viewer_only:
                        assert not any(r['text']=='Host session' for r in rows), 'Viewer build exposed hosting navigation'
                    assert abs(meta['scale']-scale)<.01,meta
                    assert meta['width']==round(width*scale) and meta['height']==round(height*scale),meta
                    if a.resize_cycle:
                        for rw,rh in [(640,480),(1180,780),(800,600),(width,height)]:
                            gui('resize',round(rw*scale),round(rh*scale));time.sleep(.25)
                            top()
                            seek(labels[scenario][-1])
                            if scenario=='source' and rw==640:
                                gui('screenshot',case/'compact-broadcast-control.png')
                        top()
                    # Every expected action must retain full text height and be reachable.
                    tested=[]
                    for label in labels[scenario]:
                        seek(label);tested.append(label)
                    seek('Settings & diagnostics',True)
                    result={'scale':scale,'logical_size':[width,height],'scenario':scenario,'reachable':tested}
                    if scenario in ['source','host','confirm']:
                        top();seek('Stop sharing / release source')
                        click_label('Stop sharing / release source');action('stop')
                        rows,_=query();assert not any(r['text']=='Stop sharing / release source' for r in rows)
                        result['stop_click']=True
                    if scenario=='viewer':
                        top();click_label('Fullscreen');action('fullscreen')
                        rows,_=query();assert not any(r['text']=='LANCast' for r in rows)
                        seek('Leave session')
                        gui('key','Escape');time.sleep(.25);action('escape')
                        rows,_=query();assert any(r['text']=='LANCast' for r in rows)
                        top();click_label('Fit');action('fit')
                        if width==1180:
                            _,meta=query();result['fit_pixels']=color_bbox(meta)
                            row,meta=seek('Zoom');x,y,w,h=row['bounds'];gui('click',round((x+w+100)*scale),round((y+h/2)*scale));time.sleep(.2);action('zoom')
                            click_label('Fit');top();_,meta=query();result['fit_after_zoom_pixels']=color_bbox(meta)
                        click_label('Leave session');action('leave')
                        # No fixture frame survives Leave.
                        _,meta=query();im=Image.frombytes('RGBA',(meta['width'],meta['height']),(case/'image.rgba').read_bytes())
                        assert (20,145,180,255) not in (im.get_flattened_data() if hasattr(im,'get_flattened_data') else im.getdata())
                        result['viewer_actions']=True
                    if scale==2 and width==640 and scenario in ['source','viewer']:
                        gui('screenshot',case/'checked.png')
                    results.append(result)
                    (out/'results.json').write_text(json.dumps({'role':'viewer' if a.viewer_only else 'host','checks':results},indent=2)+'\n')
                    print(f'PASS {scale}x {width}x{height} {scenario}',flush=True)
                    app.terminate();app.wait(timeout=10);app=None
                    # Keep JSON/small evidence, discard bulky transient raw fixture pixels.
                    (case/'image.rgba').unlink()
    (out/'results.json').write_text(json.dumps({'role':'viewer' if a.viewer_only else 'host','checks':results},indent=2)+'\n')
finally:
    if app is not None and app.poll() is None: app.terminate();app.wait(timeout=10)
    server.terminate();server.wait(timeout=10);serverlog.close()
