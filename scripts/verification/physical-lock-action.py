#!/usr/bin/env python3
"""Explicitly opted-in real GNOME lock, after the fixture verifies fresh video."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

assert os.environ.get('LANCAST_PHYSICAL_AUTO_LOCK') == '1'
out = Path(sys.argv[1]).resolve()
project = Path(__file__).resolve().parents[2]
assert out.is_relative_to(project / '.build/physical-ubuntu')
events = out / 'lock.jsonl'
deadline = time.monotonic() + 240


def records():
    return [json.loads(line) for line in events.read_text().splitlines()] if events.exists() else []


def run(method):
    return subprocess.check_output(['gdbus', 'call', '--session', '--dest',
                                   'org.gnome.ScreenSaver', '--object-path',
                                   '/org/gnome/ScreenSaver', '--method',
                                   'org.gnome.ScreenSaver.' + method], text=True, timeout=5).strip()


while not any(r['event'] == 'action-ready' for r in records()):
    assert time.monotonic() < deadline, 'No fresh video before lock deadline'
    time.sleep(.05)
(out / 'lock.action-requested').touch()
while not any(r['event'] == 'action-armed' for r in records()):
    assert time.monotonic() < deadline, 'Fixture did not arm the live action'
    time.sleep(.02)
print(json.dumps({'event': 'real-gnome-lock-request', 'unix_time': time.time()}), flush=True)
process = subprocess.Popen(['gdbus', 'call', '--session', '--dest', 'org.gnome.ScreenSaver',
                            '--object-path', '/org/gnome/ScreenSaver', '--method',
                            'org.gnome.ScreenSaver.Lock'], stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, text=True)
locked_at = None
reported_return = False
while True:
    if process.poll() is not None and not reported_return:
        print(process.communicate()[0].strip(), flush=True)
        assert process.returncode == 0, 'GNOME Lock failed'
        reported_return = True
    active = run('GetActive') == '(true,)'
    if active and locked_at is None:
        locked_at = time.monotonic()
        print(json.dumps({'event': 'real-gnome-lock-observed', 'unix_time': time.time()}), flush=True)
    if locked_at is not None and not active:
        print(json.dumps({'event': 'real-gnome-unlock-observed', 'unix_time': time.time(),
                          'locked_seconds': time.monotonic() - locked_at}), flush=True)
        (out / 'lock.action-complete').touch()
        break
    assert time.monotonic() < deadline, 'Real lock/unlock state was not established'
    time.sleep(.2)
