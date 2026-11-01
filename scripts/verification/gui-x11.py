#!/usr/bin/env python3
"""Operate/capture only a named LANCast walkthrough process on X11/XWayland.

This is an external verification tool, not application remote-control code.
It refuses processes without an explicit gui-walkthrough test data directory.
"""
import argparse
import ctypes as c
import os
from pathlib import Path
import re
import subprocess
import time

p = argparse.ArgumentParser()
p.add_argument('--pid', type=int, required=True)
p.add_argument('action', choices=['locate', 'screenshot', 'click', 'key', 'type', 'resize', 'scroll', 'close', 'measure'])
p.add_argument('values', nargs='*')
p.add_argument('--text-file', type=Path)
a = p.parse_args()
args = Path(f'/proc/{a.pid}/cmdline').read_bytes().split(b'\0')
assert b'--data-dir' in args, 'An explicit walkthrough profile is required'
profile = Path(args[args.index(b'--data-dir') + 1].decode()).resolve()
project = Path(__file__).resolve().parents[2]
server = int((project / '.build/gui-walkthrough/xvfb-wrapper.pid').read_text())
assert Path(f'/proc/{server}/exe').resolve().name == 'Xvfb', 'An owned Xvfb is required'
assert os.environ.get('DISPLAY','').encode() in Path(f'/proc/{server}/cmdline').read_bytes().split(b'\0'), 'Refusing desktop-wide input'
assert profile.is_relative_to(project / '.build/gui-walkthrough'), 'Refusing a non-test profile'
assert Path(f'/proc/{a.pid}/exe').resolve().name == 'lancast', 'Refusing a non-LANCast process'
tree = subprocess.check_output(['xwininfo', '-root', '-tree'], text=True)
window = None
for line in tree.splitlines():
    match = re.match(r'\s*(0x[\da-f]+) "LANCast(?: Viewer)?"', line)
    if match:
        prop = subprocess.check_output(['xprop', '-id', match[1], '_NET_WM_PID'], text=True)
        if re.search(r'=\s*' + str(a.pid) + r'\s*$', prop):
            window = int(match[1], 16)
            break
assert window, 'The walkthrough window is not mapped'
if a.action == 'locate':
    print(hex(window))
    raise SystemExit

class Attributes(c.Structure):
    _fields_ = [(n, t) for n, t in [
        ('x',c.c_int),('y',c.c_int),('width',c.c_int),('height',c.c_int),
        ('border_width',c.c_int),('depth',c.c_int),('visual',c.c_void_p),
        ('root',c.c_ulong),('klass',c.c_int),('bit_gravity',c.c_int),
        ('win_gravity',c.c_int),('backing_store',c.c_int),
        ('backing_planes',c.c_ulong),('backing_pixel',c.c_ulong),
        ('save_under',c.c_int),('colormap',c.c_ulong),('map_installed',c.c_int),
        ('map_state',c.c_int),('all_event_masks',c.c_long),
        ('your_event_mask',c.c_long),('do_not_propagate_mask',c.c_long),
        ('override_redirect',c.c_int),('screen',c.c_void_p)]]

class XImage(c.Structure):
    _fields_ = [(n,c.c_int) for n in ['width','height','xoffset','format']] + [
        ('data',c.c_void_p)] + [(n,c.c_int) for n in [
        'byte_order','bitmap_unit','bitmap_bit_order','bitmap_pad','depth',
        'bytes_per_line','bits_per_pixel']] + [(n,c.c_ulong) for n in [
        'red_mask','green_mask','blue_mask']]

x = c.CDLL('libX11.so.6')
xt = c.CDLL('libXtst.so.6')
def bind(lib, name, result, arguments):
    fn = getattr(lib, name)
    fn.restype, fn.argtypes = result, arguments
    return fn
ptr, ulong, integer, uint = c.c_void_p, c.c_ulong, c.c_int, c.c_uint
bind(x,'XOpenDisplay',ptr,[c.c_char_p])
bind(x,'XCloseDisplay',integer,[ptr])
bind(x,'XGetWindowAttributes',integer,[ptr,ulong,c.POINTER(Attributes)])
bind(x,'XTranslateCoordinates',integer,[ptr,ulong,ulong,integer,integer,c.POINTER(integer),c.POINTER(integer),c.POINTER(ulong)])
bind(x,'XGetImage',c.POINTER(XImage),[ptr,ulong,integer,integer,uint,uint,ulong,integer])
bind(x,'XDestroyImage',integer,[c.POINTER(XImage)])
bind(x,'XRaiseWindow',integer,[ptr,ulong])
bind(x,'XSetInputFocus',integer,[ptr,ulong,integer,ulong])
bind(x,'XGetInputFocus',integer,[ptr,c.POINTER(ulong),c.POINTER(integer)])
bind(x,'XSync',integer,[ptr,integer])
bind(x,'XResizeWindow',integer,[ptr,ulong,uint,uint])
bind(x,'XInternAtom',ulong,[ptr,c.c_char_p,integer])
bind(x,'XSendEvent',integer,[ptr,ulong,integer,c.c_long,ptr])
bind(x,'XStringToKeysym',ulong,[c.c_char_p])
bind(x,'XKeysymToKeycode',c.c_ubyte,[ptr,ulong])
bind(x,'XkbKeycodeToKeysym',ulong,[ptr,c.c_ubyte,integer,integer])
bind(xt,'XTestFakeMotionEvent',integer,[ptr,integer,integer,integer,ulong])
bind(xt,'XTestFakeButtonEvent',integer,[ptr,uint,integer,ulong])
bind(xt,'XTestFakeKeyEvent',integer,[ptr,uint,integer,ulong])
d = x.XOpenDisplay(None)
assert d, 'No X11 connection'
attrs = Attributes()
assert x.XGetWindowAttributes(d,window,c.byref(attrs)) and attrs.map_state == 2

if a.action in ('screenshot','measure'):
    from PIL import Image
    x.XRaiseWindow(d,window)
    x.XSync(d,0)
    time.sleep(.1)
    image = x.XGetImage(d,window,0,0,attrs.width,attrs.height,0xffffffff,2)
    assert image and image.contents.bits_per_pixel == 32 and image.contents.byte_order == 0
    info = image.contents
    raw = c.string_at(info.data, info.bytes_per_line * info.height)
    frame=Image.frombytes('RGB',(info.width,info.height),raw,'raw','BGRX',info.bytes_per_line)
    if a.action=='screenshot':
        frame.save(a.values[0]);os.chmod(a.values[0],0o600)
    else:
        # Metadata-only analysis of the owned GUI. Never persist its pixels.
        import json
        from PIL import ImageChops
        left,top,width,height=map(int,a.values[:4]);assert left>=0 and top>=0 and left+width<=info.width and top+height<=info.height
        frame=frame.crop((left,top,left+width,top+height))
        if len(a.values)>4 and a.values[4]=='generated':
            r,g,b=frame.split()
            mask=ImageChops.multiply(r.point(lambda v:255 if 60<v<115 else 0),g.point(lambda v:255 if 125<v<185 else 0))
            mask=ImageChops.multiply(mask,b.point(lambda v:255 if 205<v else 0))
            result={'pixels':mask.histogram()[255],'bbox':mask.getbbox()}
        elif len(a.values)>4 and a.values[4]=='empty':
            background=Image.new('RGB',frame.size,(11,15,24))
            difference=ImageChops.difference(frame,background).convert('L').point(lambda v:255 if v>3 else 0)
            result={'empty_fraction':1-difference.histogram()[255]/(width*height)}
        else:
            background=Image.new('RGB',frame.size,(14,18,28))
            difference=ImageChops.difference(frame,background)
            result={'content_bbox':difference.getbbox()}
        result['roi']=[left,top,width,height]
        print(json.dumps(result))
    x.XDestroyImage(image)
    if a.action=='screenshot': print(f'Captured LANCast window {attrs.width}x{attrs.height}')
else:
    x.XRaiseWindow(d,window)
    x.XSetInputFocus(d,window,2,0)
    x.XSync(d,0)
    # Let winit process activation before delivering the click to a raised window.
    time.sleep(.15)
    focus, revert = ulong(), integer()
    x.XGetInputFocus(d,c.byref(focus),c.byref(revert))
    assert focus.value == window, 'Refusing input without focus on the test window'
    def keycode(name):
        code = x.XKeysymToKeycode(d,x.XStringToKeysym(name.encode()))
        assert code, f'Unsupported key: {name}'
        return code
    def event(name, down):
        xt.XTestFakeKeyEvent(d,keycode(name),int(down),0)
    def combo(names):
        names = names.split('+')
        for name in names: event(name,True)
        for name in reversed(names): event(name,False)
    if a.action == 'close':
        class Data(c.Union):
            _fields_ = [('b',c.c_char*20),('s',c.c_short*10),('l',c.c_long*5)]
        class Client(c.Structure):
            _fields_=[('type',integer),('serial',ulong),('send_event',integer),('display',ptr),('window',ulong),('message_type',ulong),('format',integer),('data',Data)]
        class Event(c.Union):
            _fields_=[('client',Client),('pad',c.c_long*24)]
        e=Event();e.client.type=33;e.client.display=d;e.client.window=window
        e.client.message_type=x.XInternAtom(d,b'WM_PROTOCOLS',0);e.client.format=32
        e.client.data.l[0]=x.XInternAtom(d,b'WM_DELETE_WINDOW',0)
        x.XSendEvent(d,window,0,0,c.byref(e))
    elif a.action in ('click','scroll'):
        px,py = map(int,a.values[:2])
        assert 0 <= px < attrs.width and 0 <= py < attrs.height
        rx,ry,child = integer(),integer(),ulong()
        assert x.XTranslateCoordinates(d,window,attrs.root,px,py,c.byref(rx),c.byref(ry),c.byref(child))
        xt.XTestFakeMotionEvent(d,-1,rx.value,ry.value,0)
        count = 1 if a.action == 'click' else abs(int(a.values[2]))
        button = 1 if a.action == 'click' else (5 if int(a.values[2]) > 0 else 4)
        for _ in range(count):
            xt.XTestFakeButtonEvent(d,button,1,0)
            xt.XTestFakeButtonEvent(d,button,0,0)
    elif a.action == 'key':
        combo(a.values[0])
    elif a.action == 'resize':
        width,height = map(int,a.values)
        assert 640 <= width <= 3200 and 480 <= height <= 2400
        x.XResizeWindow(d,window,width,height)
    elif a.action == 'type':
        value = a.text_file.read_text() if a.text_file else a.values[0]
        for char in value:
            assert 32 <= ord(char) <= 126, 'Use ASCII fixture text'
            symbol = ord(char)
            code = x.XKeysymToKeycode(d,symbol)
            assert code
            shift = x.XkbKeycodeToKeysym(d,code,0,0) != symbol
            if shift:
                assert x.XkbKeycodeToKeysym(d,code,0,1) == symbol
                event('Shift_L',True)
            xt.XTestFakeKeyEvent(d,code,1,0)
            xt.XTestFakeKeyEvent(d,code,0,0)
            if shift: event('Shift_L',False)
        print('Entered fixture text (redacted)')
    x.XSync(d,0)
    time.sleep(.15)
x.XCloseDisplay(d)
