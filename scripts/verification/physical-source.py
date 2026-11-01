#!/usr/bin/env python3
"""An owned animated XWayland window for manual portal selection, no capture."""
import ctypes as c
import signal
import os
import time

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


def stop(_signal, _frame):
    raise SystemExit(0)


signal.signal(signal.SIGTERM, stop)
d = x.XOpenDisplay(None)
assert d, 'An actual XWayland desktop DISPLAY is required'
w = x.XCreateSimpleWindow(d, x.XDefaultRootWindow(d), int(os.environ.get("LANCAST_SOURCE_X", "100")), 120, 640, 360, 1, 0, 0x142235)
x.XStoreName(d, w, b'LANCast GUI walkthrough source')
x.XMapWindow(d, w)
gc = x.XCreateGC(d, w, 0, None)
i = 0
try:
    while True:
        x.XSetForeground(d, gc, 0x142235)
        x.XFillRectangle(d, w, gc, 0, 0, 640, 360)
        x.XSetForeground(d, gc, 0x5599ee)
        x.XFillRectangle(d, w, gc, 20 + (i * 7) % 500, 130, 100, 100)
        x.XSetForeground(d, gc, 0xffffff)
        for y, text in [(50, b'LANCast GUI walkthrough source'),
                        (80, b'Temporary animated test window. No private content.'),
                        (280, f'Frame {i:06d}'.encode())]:
            x.XDrawString(d, w, gc, 30, y, text, len(text))
        x.XFlush(d)
        i += 1
        time.sleep(.25)
finally:
    x.XDestroyWindow(d, w)
    x.XCloseDisplay(d)
