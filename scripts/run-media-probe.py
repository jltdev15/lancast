#!/usr/bin/env python3
"""Separate-process real X11 capture/encode/WebRTC/decode/iced integration probe.
Requires an existing isolated X server (e.g. DISPLAY=:94 Xvfb) and built example.
This is not a physical-device capacity or latency test.
"""
import csv, json, os, pathlib, subprocess, sys, time
root = pathlib.Path(__file__).resolve().parents[1]
seconds = int(sys.argv[1]) if len(sys.argv) > 1 else 20
viewers = int(sys.argv[2]) if len(sys.argv) > 2 else 1
out = root / '.build' / f'probe-{viewers}'
out.mkdir(parents=True, exist_ok=True)
info = out / 'connection.json'
info.unlink(missing_ok=True)
env = os.environ.copy()
env.pop('WAYLAND_DISPLAY', None)
env['XDG_SESSION_TYPE']='x11'
env['GDK_BACKEND'] = 'x11'
processes, logs = [], []
probe_binary = os.environ.get('LANCAST_PROBE_BINARY',str(root/'target/debug/examples/media_probe'))
probe_started = time.monotonic()

def launch(command, name):
    log = (out / f'{name}.log').open('w')
    logs.append(log)
    process = subprocess.Popen(command, cwd=root, env=env, stdout=log, stderr=subprocess.STDOUT)
    processes.append(process)
    return process

try:
    fixture = launch(['gst-launch-1.0', '-q', 'videotestsrc', 'is-live=true', 'pattern=ball', '!', 'video/x-raw,width=640,height=480,framerate=30/1', '!', 'ximagesink'], 'fixture')
    host = launch([probe_binary, '--host', str(info), str(seconds+8)], 'host')
    deadline = time.monotonic()+20
    while not info.exists():
        if host.poll() is not None or time.monotonic()>deadline:
            raise RuntimeError('Host failed before real capture started: '+(out/'host.log').read_text())
        time.sleep(.1)
    clients = [launch([probe_binary, '--viewer', str(info), str(seconds)], f'viewer-{i+1}') for i in range(viewers)]
    peaks = {str(p.pid): 0 for p in [host]+clients}
    samples=[];cpus={};last_cpu={};threads={};hz=os.sysconf('SC_CLK_TCK')
    deadline = time.monotonic()+seconds+20
    while any(p.poll() is None for p in [host]+clients):
        if time.monotonic()>deadline:
            raise RuntimeError('Media probe timeout')
        for process in [host]+clients:
            try:
                for line in pathlib.Path(f'/proc/{process.pid}/status').read_text().splitlines():
                    if line.startswith('VmRSS:'):
                        peaks[str(process.pid)] = max(peaks[str(process.pid)], int(line.split()[1]))
                stat=pathlib.Path(f'/proc/{process.pid}/stat').read_text().rsplit(')',1)[1].split();cpu=(int(stat[11])+int(stat[12]))/hz;now=time.monotonic()
                if process.pid in last_cpu:
                    old_time,old_cpu=last_cpu[process.pid];percent=(cpu-old_cpu)/(now-old_time)*100;cpus.setdefault(str(process.pid),[]).append(percent);samples.append([now,process.pid,percent,peaks[str(process.pid)]])
                last_cpu[process.pid]=(now,cpu)
            except FileNotFoundError:
                pass
        # Background media workers may fail while an iced window remains open.
        # Detect that immediately instead of waiting for the GUI duration timer.
        failure = any('MEDIA PROBE FAILED:' in (out/f'viewer-{i+1}.log').read_text()
                      for i in range(viewers))
        if failure:
            for process in [host]+clients:
                if process.poll() is None: process.terminate()
            for process in [host]+clients:
                try: process.wait(timeout=3)
                except subprocess.TimeoutExpired: process.kill(); process.wait()
            break
        time.sleep(.25)
    for log in logs: log.flush()
    results = {'kind':'virtual X11, separate host/viewer processes, same physical LAN address', 'viewers':viewers,'duration_seconds':seconds,'actual_runner_seconds':time.monotonic()-probe_started,'peak_rss_kib':peaks,'returncodes':[p.returncode for p in [host]+clients], 'cpu_percent_mean':{pid:sum(v)/len(v) for pid,v in cpus.items()}, 'cpu_percent_peak':{pid:max(v) for pid,v in cpus.items()}}
    print(json.dumps(results,indent=2))
    print((out/'host.log').read_text())
    for i in range(viewers): print((out/f'viewer-{i+1}.log').read_text())
    (out/'result.json').write_text(json.dumps(results,indent=2))
    with (out/'resources.csv').open('w') as stream:
        writer=csv.writer(stream);writer.writerow(['monotonic_seconds','pid','cpu_percent_one_core','peak_rss_kib_so_far']);writer.writerows(samples)
    if any(p.returncode for p in [host]+clients): raise RuntimeError('A media process failed')
    for i in range(viewers):
        log=(out/f'viewer-{i+1}.log').read_text()
        if 'FAILED:' in log or 'ICED RESULT decoded_display_updates=0' in log or 'VIEWER RESULT' not in log: raise RuntimeError('A viewer did not verify real media')
finally:
    for process in processes:
        if process.poll() is None: process.terminate()
    for process in processes:
        try: process.wait(timeout=3)
        except subprocess.TimeoutExpired: process.kill(); process.wait()
    for log in logs: log.close()
