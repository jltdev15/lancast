#!/usr/bin/env python3
"""Explicitly opted-in real logind suspend after verified live video."""
import json
import os
from pathlib import Path
import subprocess
import sys
import time

assert os.environ.get('LANCAST_PHYSICAL_AUTO_SUSPEND') == '1'
out = Path(sys.argv[1]).resolve()
project = Path(__file__).resolve().parents[2]
assert out.is_relative_to(project / '.build/physical-ubuntu')
events = out / 'suspend.jsonl'
deadline = time.monotonic() + 240


def records():
    return [json.loads(line) for line in events.read_text().splitlines()] if events.exists() else []


while not any(r['event'] == 'action-ready' for r in records()):
    assert time.monotonic() < deadline, 'No fresh video before suspend deadline'
    time.sleep(.05)
(out / 'suspend.action-requested').touch()
while not any(r['event'] == 'action-armed' for r in records()):
    assert time.monotonic() < deadline, 'Fixture did not arm the live action'
    time.sleep(.02)
start_boot = time.clock_gettime(time.CLOCK_BOOTTIME)
start_mono = time.monotonic()
print(json.dumps({'event': 'real-logind-suspend-request', 'unix_time': time.time()}), flush=True)
# Normal policy/inhibitors apply; no force/ignore-inhibitors or power settings.
result = subprocess.run(['gdbus', 'call', '--system', '--dest', 'org.freedesktop.login1',
                         '--object-path', '/org/freedesktop/login1', '--method',
                         'org.freedesktop.login1.Manager.Suspend', 'true'],
                        text=True, capture_output=True, timeout=120, check=True)
print(result.stdout.strip(), flush=True)
while True:
    suspended = ((time.clock_gettime(time.CLOCK_BOOTTIME) - start_boot)
                 - (time.monotonic() - start_mono))
    if suspended > 3:
        print(json.dumps({'event': 'real-suspend-clock-difference', 'unix_time': time.time(),
                          'suspended_seconds': suspended}), flush=True)
        break
    signals = (out / 'sleep-signals.log').read_text()
    if 'boolean true' in signals and 'boolean false' in signals:
        print(json.dumps({'event': 'real-logind-sleep-resume-signals-observed',
                          'unix_time': time.time(), 'clock_difference_seconds': suspended,
                          'limit': 'Confirm kernel/system power logs; this is not a precise sleep-duration measurement.'}), flush=True)
        break
    assert time.monotonic() < deadline, 'No real suspend interval was observed'
    time.sleep(.1)
