#!/usr/bin/env python3
"""Separate-process real X11 capture/encode/TLS/decode/iced integration probe.
Requires an existing isolated X server (e.g. DISPLAY=:94 Xvfb) and built example.
This is not a physical-device capacity or latency test.
"""
import json, os, pathlib, subprocess, sys, time
root = pathlib.Path(__file__).resolve().parents[1]
seconds = int(sys.argv[1]) if len(sys.argv) > 1 else 20
viewers = int(sys.argv[2]) if len(sys.argv) > 2 else 1
out = root / '.build' / f'probe-{viewers}'
out.mkdir(parents=True, exist_ok=True)
info = out / 'connection.json'
info.unlink(missing_ok=True)
env = os.environ.copy()
env.pop('WAYLAND_DISPLAY', None)
env['GDK_BACKEND'] = 'x11'
processes, logs = [], []

def launch(command, name):
    log = (out / f'{name}.log').open('w')
    logs.append(log)
    process = subprocess.Popen(command, cwd=root, env=env, stdout=log, stderr=subprocess.STDOUT)
    processes.append(process)
    return process

try:
    fixture = launch(['gst-launch-1.0', '-q', 'videotestsrc', 'is-live=true', 'pattern=ball', '!', 'video/x-raw,width=640,height=480,framerate=30/1', '!', 'ximagesink'], 'fixture')
    host = launch([str(root/'target/debug/examples/media_probe'), '--host', str(info), str(seconds+8)], 'host')
    deadline = time.monotonic()+20
    while not info.exists():
        if host.poll() is not None or time.monotonic()>deadline:
            raise RuntimeError('Host failed before real capture started: '+(out/'host.log').read_text())
        time.sleep(.1)
    clients = [launch([str(root/'target/debug/examples/media_probe'), '--viewer', str(info), str(seconds)], f'viewer-{i+1}') for i in range(viewers)]
    peaks = {str(p.pid): 0 for p in [host]+clients}
    deadline = time.monotonic()+seconds+20
    while any(p.poll() is None for p in [host]+clients):
        if time.monotonic()>deadline:
            raise RuntimeError('Media probe timeout')
        for process in [host]+clients:
            try:
                for line in pathlib.Path(f'/proc/{process.pid}/status').read_text().splitlines():
                    if line.startswith('VmRSS:'):
                        peaks[str(process.pid)] = max(peaks[str(process.pid)], int(line.split()[1]))
            except FileNotFoundError:
                pass
        time.sleep(.25)
    for log in logs: log.flush()
    results = {'kind':'virtual X11, separate host/viewer processes, same physical LAN address', 'viewers':viewers,'duration_seconds':seconds,'peak_rss_kib':peaks,'returncodes':[p.returncode for p in [host]+clients]}
    print(json.dumps(results,indent=2))
    print((out/'host.log').read_text())
    for i in range(viewers): print((out/f'viewer-{i+1}.log').read_text())
    if any(p.returncode for p in [host]+clients): raise RuntimeError('A media process failed')
    for i in range(viewers):
        log=(out/f'viewer-{i+1}.log').read_text()
        if 'FAILED:' in log or 'ICED RESULT decoded_display_updates=0' in log or 'VIEWER RESULT' not in log: raise RuntimeError('A viewer did not verify real media')
    (out/'result.json').write_text(json.dumps(results,indent=2))
finally:
    for process in processes:
        if process.poll() is None: process.terminate()
    for process in processes:
        try: process.wait(timeout=3)
        except subprocess.TimeoutExpired: process.kill(); process.wait()
    for log in logs: log.close()
