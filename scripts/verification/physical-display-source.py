#!/usr/bin/env python3
"""An owned animated XWayland window for manual portal selection, no capture."""
import ctypes as c
import signal
import os
import time
import json
from pathlib import Path

x = c.CDLL('libX11.so.6')


def bind(name, result, arguments):
    function = getattr(x, name)
    function.restype, function.argtypes = result, arguments


P, U, I = c.c_void_p, c.c_ulong, c.c_int
bind('XOpenDisplay', P, [c.c_char_p])
bind('XDefaultRootWindow', U, [P])
bind('XCreateSimpleWindow', U, [P, U, I, I, c.c_uint, c.c_uint, c.c_uint, U, U])
bind('XStoreName', I, [P, U, c.c_char_p])
bind('XMapWindow', I, [P, U])
bind('XCreateGC', P, [P, U, U, P])
bind('XSetForeground', I, [P, P, U])
bind('XFillRectangle', I, [P, U, P, I, I, c.c_uint, c.c_uint])
bind('XDrawString', I, [P, U, P, I, I, c.c_char_p, I])
bind('XFlush', I, [P])
bind('XDestroyWindow', I, [P, U])
bind('XCloseDisplay', I, [P])
bind('XDefaultScreen', I, [P])
bind('XIconifyWindow', I, [P,U,I])
bind('XMapRaised', I, [P,U])
bind('XResizeWindow', I, [P,U,c.c_uint,c.c_uint])
bind('XWarpPointer',I,[P,U,U,I,I,c.c_uint,c.c_uint,I,I])
bind('XGetGeometry',I,[P,U,c.POINTER(U),c.POINTER(I),c.POINTER(I),c.POINTER(c.c_uint),c.POINTER(c.c_uint),c.POINTER(c.c_uint),c.POINTER(c.c_uint)])
bind('XQueryPointer',I,[P,U,c.POINTER(U),c.POINTER(U),c.POINTER(I),c.POINTER(I),c.POINTER(I),c.POINTER(I),c.POINTER(c.c_uint)])
bind('XCreateFontCursor',U,[P,c.c_uint])
bind('XDefineCursor',I,[P,U,U])
bind('XSetClassHint',I,[P,U,P])
bind('XInternAtom',U,[P,c.c_char_p,I])
bind('XChangeProperty',I,[P,U,U,U,I,I,P,I])
bind('XSelectInput',I,[P,U,c.c_long])
bind('XPending',I,[P])
bind('XNextEvent',I,[P,P])
bind('XGetWindowProperty',I,[P,U,U,c.c_long,c.c_long,I,U,c.POINTER(U),c.POINTER(I),c.POINTER(U),c.POINTER(U),c.POINTER(P)])
bind('XFree',I,[P])
bind('XSendEvent',I,[P,U,I,c.c_long,P])


class ClientMessage(c.Structure):
    _fields_ = [('type', I), ('serial', U), ('send_event', I),
                ('display', P), ('window', U), ('message_type', U),
                ('format', I), ('data', c.c_long * 5)]


def restore_owned_window():
    # A map request alone leaves Mutter's minimized state in place. Ask the
    # window manager to activate this owned test window via normal EWMH.
    x.XMapRaised(d, w)
    event = (c.c_long * 24)()
    message = ClientMessage.from_buffer(event)
    message.type, message.display, message.window, message.format = 33, d, w, 32
    message.message_type = x.XInternAtom(d, b'_NET_ACTIVE_WINDOW', False)
    message.data[0] = 2
    x.XSendEvent(d, x.XDefaultRootWindow(d), False, (1 << 19) | (1 << 20), c.byref(event))
    x.XFlush(d)


def stop(_signal, _frame):
    raise SystemExit(0)


signal.signal(signal.SIGTERM, stop)
d = x.XOpenDisplay(None)
assert d, 'An actual XWayland desktop DISPLAY is required'
w = x.XCreateSimpleWindow(d, x.XDefaultRootWindow(d), int(os.environ.get("LANCAST_SOURCE_X", "100")), 120, 640, 360, 1, 0, 0x142235)
x.XStoreName(d, w, b'LANCast BLUE TEST WINDOW - select this')
class ClassHint(c.Structure):
    _fields_=[('res_name',c.c_char_p),('res_class',c.c_char_p)]
hint=ClassHint(b'lancast-blue-test-source',b'LANCastBlueTestSource')
x.XSetClassHint(d,w,c.byref(hint))
pid=c.c_ulong(os.getpid())
x.XChangeProperty(d,w,x.XInternAtom(d,b'_NET_WM_PID',False),x.XInternAtom(d,b'CARDINAL',False),32,0,c.byref(pid),1)
x.XSelectInput(d,w,(1<<4)|(1<<5)|(1<<6))
x.XMapWindow(d, w)
gc = x.XCreateGC(d, w, 0, None)
out=Path(os.environ['LANCAST_DISPLAY_PHYSICAL_OUTPUT']).resolve()
project=Path(__file__).resolve().parents[2]
assert out.is_relative_to(project/'.build/gui-walkthrough')
x.XDefineCursor(d,w,x.XCreateFontCursor(d,34))
(out/'source.xid').write_text(hex(w))
i = 0
pointer_entered=False
try:
    while True:
        while x.XPending(d):
            event=(c.c_long*24)();x.XNextEvent(d,c.byref(event));kind=c.cast(c.byref(event),c.POINTER(I))[0]
            if kind==7:pointer_entered=True
            elif kind==8:pointer_entered=False
        command=out/'source-command.json'
        if command.exists():
            request=json.loads(command.read_text());command.unlink()
            if request['action']=='resize':
                width,height=request['size'];assert 320<=width<=1200 and 240<=height<=900
                x.XResizeWindow(d,w,width,height)
            elif request['action']=='minimize': x.XIconifyWindow(d,w,x.XDefaultScreen(d))
            elif request['action']=='restore': restore_owned_window()
            elif request['action']=='pointer':
                px,py=request['point'];assert 0<=px<640 and 0<=py<360
                x.XWarpPointer(d,0,w,0,0,0,0,px,py)
        root=U();gx=I();gy=I();width=c.c_uint();height=c.c_uint();border=c.c_uint();depth=c.c_uint()
        assert x.XGetGeometry(d,w,c.byref(root),c.byref(gx),c.byref(gy),c.byref(width),c.byref(height),c.byref(border),c.byref(depth))
        child=U();rx=I();ry=I();px=I();py=I();mask=c.c_uint()
        x.XQueryPointer(d,w,c.byref(root),c.byref(child),c.byref(rx),c.byref(ry),c.byref(px),c.byref(py),c.byref(mask))
        state={'size':[width.value,height.value],'pointer':[px.value,py.value],'inside':pointer_entered and 0<=px.value<width.value and 0<=py.value<height.value,'marker_rgb':[255,0,255],'frame':i}
        actual=U();fmt=I();items=U();remaining=U();prop=P()
        x.XGetWindowProperty(d,w,x.XInternAtom(d,b'WM_STATE',False),0,2,False,0,c.byref(actual),c.byref(fmt),c.byref(items),c.byref(remaining),c.byref(prop))
        state['wm_state']=c.cast(prop,c.POINTER(U))[0] if prop and fmt.value==32 and items.value else 0
        if prop:x.XFree(prop)
        temp=out/'source-state.tmp';temp.write_text(json.dumps(state));temp.replace(out/'source-state.json')
        x.XSetForeground(d, gc, 0x142235)
        x.XFillRectangle(d, w, gc, 0, 0, width.value, height.value)
        x.XSetForeground(d,gc,0xff00ff)
        for bx,by,bw,bh in [(0,0,width.value,20),(0,height.value-20,width.value,20),(0,0,20,height.value),(width.value-20,0,20,height.value)]:
            x.XFillRectangle(d,w,gc,bx,by,bw,bh)
        x.XSetForeground(d, gc, 0x5599ee)
        x.XFillRectangle(d, w, gc, 20 + (i * 7) % max(1,width.value-140), 130, 100, 100)
        if width.value == 640 and height.value == 360:
            x.XSetForeground(d, gc, 0x245536)
            x.XFillRectangle(d, w, gc, 500, 90, 100, 30)
        x.XSetForeground(d, gc, 0xffffff)
        for y, text in [(50, b'LANCast GUI walkthrough source'),
                        (80, b'After sharing: move pointer into the GREEN BOX.'),
                        (280, f'Frame {i:06d}'.encode())]:
            x.XDrawString(d, w, gc, 30, y, text, len(text))
        x.XFlush(d)
        i += 1
        time.sleep(.25)
finally:
    x.XDestroyWindow(d, w)
    x.XCloseDisplay(d)
