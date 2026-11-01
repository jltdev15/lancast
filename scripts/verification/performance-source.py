#!/usr/bin/env python3
"""Owned X11 presentation workload with inverse-row visual timestamps.

Only connects to the isolated test DISPLAY supplied by performance-run.py.
The 48-bit epoch-ms stamp measures source paint to decoded UI update on one
machine; it is not a synchronized physical-device/glass-to-glass measurement.
"""
import ctypes as c
import os
import signal
import sys
import time

if os.environ.get('LANCAST_OWNED_PERFORMANCE_DISPLAY') != os.environ.get('DISPLAY'):
    raise SystemExit('Refusing a display not owned by the performance runner.')
width, height = map(int, sys.argv[1:3])
x = c.CDLL('libX11.so.6')
P, U, I = c.c_void_p, c.c_ulong, c.c_int
signatures = {
    'XOpenDisplay': (P, [c.c_char_p]), 'XDefaultRootWindow': (U, [P]),
    'XCreateSimpleWindow': (U, [P, U, I, I, U, U, U, U, U]),
    'XCreatePixmap': (U, [P, U, U, U, U]), 'XCreateGC': (P, [P, U, U, P]),
    'XMapWindow': (I, [P, U]), 'XStoreName': (I, [P, U, c.c_char_p]),
    'XSetForeground': (I, [P, P, U]),
    'XFillRectangle': (I, [P, U, P, I, I, U, U]),
    'XDrawString': (I, [P, U, P, I, I, c.c_char_p, I]),
    'XCopyArea': (I, [P, U, U, P, I, I, U, U, I, I]),
    'XSync': (I, [P, I]), 'XCloseDisplay': (I, [P]),
}
for name, (result, arguments) in signatures.items():
    f = getattr(x, name); f.restype = result; f.argtypes = arguments
connection = x.XOpenDisplay(None)
if not connection:
    raise SystemExit('Cannot open owned test display.')
root = x.XDefaultRootWindow(connection)
window = x.XCreateSimpleWindow(connection, root, 0, 0, width, height, 0, 0, 0)
pixmap = x.XCreatePixmap(connection, window, width, height, 24)
gc = x.XCreateGC(connection, pixmap, 0, None)
x.XStoreName(connection, window, b'LANCast owned performance source')
x.XMapWindow(connection, window)
running = True

def stop(*_):
    global running
    running = False

signal.signal(signal.SIGTERM, stop)
signal.signal(signal.SIGINT, stop)

def box(color, left, top, w, h):
    x.XSetForeground(connection, gc, color)
    x.XFillRectangle(connection, pixmap, gc, left, top, w, h)

def text(label, left, top):
    data = label.encode('ascii')
    x.XSetForeground(connection, gc, 0x172B4D)
    x.XDrawString(connection, pixmap, gc, left, top, data, len(data))

frame = 0
try:
    while running:
        start = time.monotonic()
        box(0xF4F7FC, 0, 0, width, height)
        # Most of the slide is stable text; the lower third is animated geometry.
        for row, label in enumerate([
            'LANCast presentation workload - real X11 capture / VP8 / WebRTC',
            'Readable screen text: ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz 0123456789',
            'One encoder feeds independent encrypted viewers. No recorded desktop content.',
            'Frames, bounded latency, CPU, RSS, descriptors and threads are measured.',
        ]):
            text(label, 32, 140+row*34)
        for row in range(10):
            text(f'Lesson {row+1:02}: Local network presentation example / value {(row+1)*137:05}', 32, 320+row*22)
        for column in range(20):
            left = column*width//20
            top = height-160 + ((column*13+frame*5) % 80)
            box(0x2878CA if column % 2 else 0x51BBC8, left, top, width//24, 70)
        stamp = time.time_ns()//1_000_000
        for bit in range(48):
            value = bool(stamp & (1 << bit))
            box(0xFFFFFF if value else 0, 32+16*bit, 32, 16, 20)
            box(0 if value else 0xFFFFFF, 32+16*bit, 64, 16, 20)
        x.XCopyArea(connection, pixmap, window, gc, 0, 0, width, height, 0, 0)
        x.XSync(connection, 0)
        frame += 1
        time.sleep(max(0, 1/30-(time.monotonic()-start)))
finally:
    x.XCloseDisplay(connection)
