#!/usr/bin/env python3
"""Opt-in temporary GNOME scale and user-operated monitor hotplug checks.

Uses only ApplyMonitorsConfig verify/temporary methods. An independent guard
restores the saved layout if the controller exits during the scale change.
No screenshots, pixels, display serials or persistent settings are published.
"""
import copy
import json
import os
from pathlib import Path
import subprocess
import sys
import time

import gi
gi.require_version('Gio', '2.0')
from gi.repository import Gio, GLib

assert os.environ.get('LANCAST_PHYSICAL_DISPLAY_TEST') == '1'
out = Path(sys.argv[1]).resolve()
project = Path(__file__).resolve().parents[2]
assert out.is_relative_to(project / '.build/gui-walkthrough')
mode = sys.argv[2]
assert mode in ['verify', 'run', 'guard']
os.umask(0o077)
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
destination = 'org.gnome.Mutter.DisplayConfig'
object_path = '/org/gnome/Mutter/DisplayConfig'


def current():
    return bus.call_sync(destination, object_path, destination, 'GetCurrentState',
                         None, None, Gio.DBusCallFlags.NONE, 5000, None).unpack()


def config(state):
    _, monitors, logical, properties = state
    by_connector = {m[0][0]: m for m in monitors}
    displays = []
    for x, y, scale, transform, primary, specs, _ in logical:
        physical = []
        for spec in specs:
            monitor = by_connector[spec[0]]
            selected = next(m for m in monitor[1] if m[6].get('is-current'))
            settings = {}
            if 'is-underscanning' in monitor[2]:
                settings['underscanning'] = monitor[2]['is-underscanning']
            if 'color-mode' in monitor[2]:
                settings['color-mode'] = monitor[2]['color-mode']
            physical.append([spec[0], selected[0], settings])
        displays.append([x, y, scale, transform, primary, physical])
    return {'logical': displays, 'layout_mode': properties.get('layout-mode', 1)}


def apply(value, method):
    assert method in [0, 1], 'Persistent display changes are forbidden here'
    monitors = []
    for x, y, scale, transform, primary, physical in value['logical']:
        typed = []
        for connector, selected, settings in physical:
            props = {key: GLib.Variant('b' if key == 'underscanning' else 'u', v)
                     for key, v in settings.items()}
            typed.append((connector, selected, props))
        monitors.append((x, y, scale, transform, primary, typed))
    args = GLib.Variant('(uua(iiduba(ssa{sv}))a{sv})',
                        (current()[0], method, monitors,
                         {'layout-mode': GLib.Variant('u', value['layout_mode'])}))
    bus.call_sync(destination, object_path, destination, 'ApplyMonitorsConfig',
                  args, None, Gio.DBusCallFlags.NONE, 5000, None)


def publish(name, value):
    temp = out / (name + '.tmp')
    temp.write_text(json.dumps(value, indent=2) + '\n')
    temp.replace(out / (name + '.json'))


def summary():
    state = current()
    return {'unix_time': time.time(), 'connected': [m[0][0] for m in state[1]],
            'configuration': config(state)}


snapshot = out / 'original-display-config.json'
if mode == 'guard':
    end = time.monotonic() + 25
    while time.monotonic() < end:
        if (out / 'scale-restored.json').exists():
            sys.exit(0)
        time.sleep(.1)
    original = json.loads(snapshot.read_text())
    apply(original, 0)
    apply(original, 1)
    publish('guard-restored', summary())
    sys.exit(0)

state = current()
original = config(state)
assert len(original['logical']) == 1 and original['logical'][0][2] == 1.0
connector = original['logical'][0][5][0][0]
assert not connector.startswith('eDP'), 'Use the external-monitor layout'
monitor = next(m for m in state[1] if m[0][0] == connector)
selected = next(m for m in monitor[1] if m[6].get('is-current'))
assert 1.25 in selected[5], '125% must be supported by the actual mode'
snapshot.write_text(json.dumps(original, indent=2) + '\n')
scaled = copy.deepcopy(original)
scaled['logical'][0][2] = 1.25
apply(original, 0)
apply(scaled, 0)
publish('display-preflight', {'original': original, 'temporary': scaled, 'verified': True})
if mode == 'verify':
    print('Original and 125% configurations verified without applying changes.')
    sys.exit(0)


def wait_for(path, seconds):
    end = time.monotonic() + seconds
    while not path.exists():
        assert not (out / 'test-stopped').exists(), 'Test stopped before display action'
        assert time.monotonic() < end, 'Display test readiness timed out'
        time.sleep(.05)


wait_for(out / 'scale.ready', 300)
guard = subprocess.Popen([sys.executable, __file__, str(out), 'guard'],
                         stdout=(out / 'guard.log').open('w'), stderr=subprocess.STDOUT,
                         start_new_session=True)
try:
    apply(scaled, 1)
    assert config(current()) == scaled
    publish('scale-applied', summary())
    time.sleep(8)
finally:
    apply(original, 0)
    apply(original, 1)
    assert config(current()) == original
    publish('scale-restored', summary())
guard.wait(timeout=5)
wait_for(out / 'hotplug.ready', 300)
deadline = time.monotonic() + 360
while connector in summary()['connected']:
    assert time.monotonic() < deadline, 'External monitor was not disconnected'
    assert not (out / 'test-stopped').exists(), 'Test stopped before unplug'
    time.sleep(.1)
publish('hotplug-disconnected', summary())
while connector not in summary()['connected']:
    assert time.monotonic() < deadline, 'External monitor was not reconnected'
    time.sleep(.1)
publish('hotplug-reconnected', summary())
time.sleep(3)
apply(original, 0)
apply(original, 1)
assert config(current()) == original
publish('hotplug-restored', summary())
print('Scale and physical hotplug observed; original configuration restored.')
