#!/usr/bin/env python3
"""Installed-GUI test actions, constrained by gui-x11.py to owned test windows."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import signal
import sqlite3
import subprocess
import time

p = argparse.ArgumentParser()
p.add_argument('mode', choices=['absent', 'route-present'])
p.add_argument('stage')
p.add_argument('--tag', choices=['final'], default='')
p.add_argument('--output', type=Path)
a = p.parse_args()
project = Path(__file__).resolve().parents[2]
os.chdir(project)
os.environ['DISPLAY'] = ':95'
out = project / '.build/gui-walkthrough' / ('hardening027-' + a.mode + ('-' + a.tag if a.tag else ''))
if a.output:
    out=a.output.resolve()
    assert out.is_relative_to(project / '.build/gui-walkthrough')
helper = project / 'scripts/verification/gui-x11.py'

def gui(role, action, *values):
    pid = int((out / (role + '.pid')).read_text())
    subprocess.run(['python3', str(helper), '--pid', str(pid), action, *map(str, values)], check=True, stdout=subprocess.DEVNULL)

def click(role, x, y): gui(role, 'click', x, y)
def entry(role, x, y, value):
    click(role, x, y)
    gui(role, 'key', 'Control_L+a')
    gui(role, 'type', value)
def shot(role, name):
    gui(role, 'screenshot', out / (name + '.png'))
def query(role, sql):
    with sqlite3.connect(f'file:{out / (role + "-profile/lancast.sqlite3")}?mode=ro', uri=True) as db:
        return db.execute(sql).fetchall()
def wait_for(predicate, seconds=15):
    deadline = time.monotonic() + seconds
    while not predicate():
        assert time.monotonic() < deadline, 'GUI condition timed out'
        time.sleep(.2)

def blue(name):
    from PIL import Image
    im = Image.open(out / (name + '.png')).crop((256, 120, 1269, 820))
    points = [(i % im.width, i // im.width) for i, (r,g,b) in enumerate(im.get_flattened_data() if hasattr(im, "get_flattened_data") else im.getdata()) if 60 < r < 115 and 125 < g < 185 and 205 < b < 255]
    return {'pixels': len(points), 'mean_x': round(sum(x for x,y in points) / len(points), 2) if points else None}

def moving(label):
    shot('viewer', label + '-1')
    time.sleep(.7)
    shot('viewer', label + '-2')
    first, second = blue(label + '-1'), blue(label + '-2')
    assert first['pixels'] > 10000 and second['pixels'] > 10000, (label, first, second)
    assert abs(first['mean_x'] - second['mean_x']) > 5, (label, first, second)
    return [first, second]

def create():
    # The only adapter in the WAN-absent namespace; the sole eligible desktop LAN otherwise.
    click('host', 460, 121)
    time.sleep(.2)
    click('host', 460, 160)
    entry('host', 520, 243, 'Installed GUI offline audit')
    # No access code in this fixture; host approval stays enabled.
    click('host', 400, 551)
    wait_for(lambda: bool(query('host', 'SELECT id FROM sessions WHERE ended IS NULL')))
    time.sleep(.5)
    shot('host', 'lobby')

if a.stage == 'setup':
    for role in ['host', 'viewer']: gui(role, 'resize', 1300, 950)
    click('host', 100, 245)
    entry('host', 450, 165, 'gui-fixture')
    entry('host', 450, 225, 'offline gui fixture password')
    click('host', 350, 285)
    wait_for(lambda: bool(query('host', 'SELECT id FROM admin')))
    time.sleep(.5)
    shot('host', 'host-form')
elif a.stage == 'logout':
    click('host', 290, 605)
    shot('host', 'login')
elif a.stage == 'login-create':
    entry('host', 450, 144, 'gui-fixture')
    entry('host', 450, 205, 'offline gui fixture password')
    click('host', 291, 266)
    time.sleep(3)
    create()
    click('viewer', 100, 198)
    click('viewer', 460, 126)
    click('viewer', 460, 160)
    time.sleep(2)
    shot('viewer', 'browse')
elif a.stage == 'inspect':
    click('viewer', 520, 304)
    endpoint = (out / 'proxy-ready').read_text().strip()
    entry('viewer', 530, 417, endpoint)
    click('viewer', 355, 470)
    time.sleep(1)
    shot('viewer', 'pairing')
elif a.stage == 'reset-lobby':
    click('host', 311, 152)
    time.sleep(1)
    click('host', 264, 502)
    click('host', 400, 551)
    wait_for(lambda: bool(query('host', 'SELECT id FROM sessions WHERE ended IS NULL')))
    (out / 'fixture-code').unlink(missing_ok=True)
    click('viewer', 340, 640)
    wait_for(lambda: bool(query('host', "SELECT id FROM participants WHERE status='Pending'")))
    shot('host', 'pending')
elif a.stage == 'join':
    click('viewer', 450, 587)
    wait_for(lambda: bool(query('viewer', 'SELECT fingerprint FROM trust')))
    cert = (out / 'host-profile/host-cert.der').read_bytes()
    actual = query('viewer', 'SELECT fingerprint FROM trust')[0][0].replace(' ', '')
    assert actual == hashlib.sha256(cert).hexdigest().upper()
    time.sleep(.5)
    entry('viewer', 530, 522, 'GUI audit participant')
    if (out / 'fixture-code').exists(): entry('viewer', 530, 581, (out / 'fixture-code').read_text())
    click('viewer', 340, 640)
    wait_for(lambda: bool(query('host', "SELECT id FROM participants WHERE status='Pending'")))
    shot('host', 'pending')
elif a.stage == 'approve-source':
    click('host', 1144, 363)
    wait_for(lambda: bool(query('host', "SELECT id FROM participants WHERE status='Connected'")))
    click('host', 360, 224)
    shot('host', 'source-picker')
elif a.stage == 'preview':
    import re
    tree = subprocess.check_output(['xwininfo', '-root', '-tree'], text=True)
    xid = re.search(r'(0x[0-9a-f]+) "LANCast GUI walkthrough source"', tree)[1]
    entry('host', 530, 229, xid)
    click('host', 580, 138)
    time.sleep(3)
    shot('host', 'preview')
elif a.stage == 'broadcast':
    click('host', 718, 839)
    time.sleep(4)
    shot('host', 'broadcast-host')
    shot('viewer', 'broadcast-viewer')
elif a.stage == 'exercise':
    evidence = {'live': moving('live')}
    click('host', 289, 290)
    time.sleep(1)
    shot('viewer', 'paused-viewer')
    assert blue('paused-viewer')['pixels'] == 0
    click('host', 289, 290)
    time.sleep(2)
    evidence['resumed'] = moving('resumed')
    (out / 'cut-proxy').touch()
    time.sleep(3)
    shot('viewer', 'reconnecting-viewer')
    assert blue('reconnecting-viewer')['pixels'] == 0
    assert query('host', "SELECT count(*) FROM participants WHERE status='Reconnecting'")[0][0] == 1
    (out / 'cut-proxy').unlink()
    wait_for(lambda: query('host', "SELECT count(*) FROM participants WHERE status='Connected'")[0][0] == 1)
    time.sleep(2)
    evidence['reconnected'] = moving('reconnected')
    assert query('host', 'SELECT count(*) FROM participants')[0][0] == 1
    assert query('host', 'SELECT count(*) FROM intervals')[0][0] >= 2
    (out / 'video-checks.json').write_text(json.dumps(evidence, indent=2) + '\n')
    click('host', 100, 754)
    shot('host', 'history')
elif a.stage == 'export-crash':
    import csv
    click('host', 355, 906)
    report = out / 'host-profile/attendance.csv'
    wait_for(report.exists)
    rows = list(csv.DictReader(report.open()))
    assert len(rows) == 1 and rows[0]['Full name'] == 'GUI audit participant'
    assert float(rows[0]['Connected seconds']) > 0
    assert report.stat().st_mode & 0o777 == 0o600
    before = {'admin': query('host', 'SELECT username,hash FROM admin'), 'identity': hashlib.sha256((out / 'host-profile/host-cert.der').read_bytes()).hexdigest()}
    pid = int((out / 'host.pid').read_text())
    args = Path(f'/proc/{pid}/cmdline').read_bytes().split(b'\0')
    assert b'--data-dir' in args and str(out / 'host-profile').encode() in args
    os.kill(pid, signal.SIGKILL)
    time.sleep(.5)
    durations = query('host', 'SELECT id,seconds FROM intervals ORDER BY id')
    time.sleep(2)
    shot('viewer', 'crash-cleared-viewer')
    assert blue('crash-cleared-viewer')['pixels'] == 0
    (out / 'restart-host').touch()
    wait_for(lambda: (out / 'host-restarted').exists())
    wait_for(lambda: not query('host', 'SELECT id FROM sessions WHERE ended IS NULL'))
    assert query('host', 'SELECT id,seconds FROM intervals ORDER BY id') == durations
    assert query('host', 'SELECT username,hash FROM admin') == before['admin']
    assert hashlib.sha256((out / 'host-profile/host-cert.der').read_bytes()).hexdigest() == before['identity']
    assert query('host', 'PRAGMA integrity_check') == [('ok',)]
    assert not query('host', 'SELECT id FROM intervals WHERE ended IS NULL')
    gui('host', 'resize', 1300, 950)
    time.sleep(1)
    shot('host', 'crash-restarted-host')
    new_pid = int((out / 'host.pid').read_text())
    assert new_pid != pid
    owned = {os.readlink(fd) for fd in Path(f'/proc/{new_pid}/fd').iterdir() if fd.exists()}
    ports = []
    for kind in ['tcp', 'udp']:
        for line in Path(f'/proc/{new_pid}/net/{kind}').read_text().splitlines()[1:]:
            fields = line.split()
            if 'socket:[' + fields[9] + ']' in owned:
                ports.append(int(fields[1].rsplit(':', 1)[1], 16))
    assert 47100 not in ports and not any(49152 <= port <= 49215 for port in ports), ports
    statuses = query('host', 'SELECT status FROM participants')
    assert statuses == [('Interrupted',)], statuses
    evidence = {'integrity': 'ok', 'saved_durations_unchanged': True, 'account_unchanged': True, 'identity_unchanged': True, 'open_intervals': 0, 'no_owned_signaling_or_media_ports_after_restart': True, 'session_statuses': query('host', 'SELECT status FROM sessions'), 'participant_statuses': statuses, 'pre_crash_csv_rows': len(rows)}
    (out / 'crash-checks.json').write_text(json.dumps(evidence, indent=2) + '\n')
    print(json.dumps(evidence, indent=2))
elif a.stage == 'recover-finish':
    import csv
    click('host', 100, 245)
    entry('host', 450, 144, 'gui-fixture')
    entry('host', 450, 205, 'offline gui fixture password')
    click('host', 291, 266)
    time.sleep(3)
    shot('host', 'recovered-session-form')
    from PIL import Image
    r,g,b = Image.open(out / 'recovered-session-form.png').getpixel((480, 535))
    assert 60 < r < 120 and 60 < g < 120 and b > 220, 'Recovery login did not reach the authenticated session form'
    click('host', 100, 754)
    report = out / 'host-profile/attendance.csv'
    old_inode = report.stat().st_ino
    click('host', 350, 906)
    wait_for(lambda: report.stat().st_ino != old_inode)
    rows = list(csv.DictReader(report.open()))
    assert len(rows) == 1 and rows[0]['Final status'] == 'Interrupted'
    shot('host', 'recovered-history')
    click('host', 100, 245)
    click('host', 290, 605)
    shot('host', 'recovered-login')
    click('viewer', 100, 295)
    click('viewer', 690, 875)
    for role in ['host', 'viewer']: gui(role, 'close')
    for role in ['host', 'viewer']:
        pid = int((out / (role + '.pid')).read_text())
        wait_for(lambda: not Path(f'/proc/{pid}').exists())
    (out / 'workflow-passed').write_text('setup/login/discovery/pin/join/approval/window preview/live video/pause/resume/reconnect/export/SIGKILL/recovery/login/export/logout/graceful shutdown\n')
elif a.stage == 'all':
    import sys
    for stage in ['setup', 'logout', 'login-create', 'inspect', 'join', 'approve-source', 'preview', 'broadcast', 'exercise', 'export-crash', 'recover-finish']:
        command = [sys.executable, __file__, a.mode, stage]
        if a.tag: command += ['--tag', a.tag]
        subprocess.run(command, check=True)
    (out / 'stop').touch()
elif a.stage == 'create': create()
else:
    raise SystemExit('Unimplemented stage: ' + a.stage)
print('Completed installed GUI stage:', a.stage)
