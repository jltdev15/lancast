#!/usr/bin/env python3
"""Isolated, separate-process load test. No physical-device capacity claim.

Run after sourcing scripts/env.sh and building the optimized media_probe.
Each invocation owns two private Xvfb servers and a fresh output directory.
Normal profiles, user windows, host firewall and network configuration are untouched.
"""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import statistics
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
p = argparse.ArgumentParser()
p.add_argument('--seconds', type=int, default=60)
p.add_argument('--viewers', type=int, choices=range(1, 11), default=1)
p.add_argument('--quality', choices=['low', 'balanced', 'high'], default='balanced')
p.add_argument('--service', action='store_true', help='Exercise the actual desktop Backend in every viewer')
p.add_argument('--slow-viewer', type=int, help='One viewer with an intentionally slow UI consumer')
p.add_argument('--slow-ms', type=int, default=300)
p.add_argument('--shared-viewer-display', action='store_true', help='Diagnostic reproduction of shared-X-server contention')
p.add_argument('--system-runtime', action='store_true', help='Use installed OS media libraries/plugins for app processes')
p.add_argument('--output', type=Path, required=True)
a = p.parse_args()
if not 10 <= a.seconds <= 3600:
    p.error('Use a duration from 10 to 3600 seconds.')
if a.slow_viewer is not None and not 1 <= a.slow_viewer <= a.viewers:
    p.error('The slow viewer must be one of the launched viewers.')
if not 1 <= a.slow_ms <= 1000:
    p.error('Use a UI delay from 1 to 1000 ms.')
a.output = a.output.resolve(); a.output.mkdir(parents=True, exist_ok=False)
binary = Path(os.environ.get('LANCAST_PROBE_BINARY', ROOT/'target/release/examples/media_probe')).resolve()
env = os.environ.copy(); env.pop('WAYLAND_DISPLAY', None)
env.update(XDG_SESSION_TYPE='x11', GDK_BACKEND='x11', LANCAST_PROBE_QUALITY=a.quality,
           LANCAST_VISUAL_TIMESTAMP='1', LANCAST_PROBE_PROFILE_ROOT=str(a.output/'profiles'),
           GST_REGISTRY=str(a.output/'gst-registry.bin'))
env.pop('GST_PLUGIN_SCANNER', None)
env.pop('GST_PLUGIN_SYSTEM_PATH', None)
app_runtime = {'LD_LIBRARY_PATH':'', 'GST_PLUGIN_PATH':''} if a.system_runtime else {}
processes, logs, labels = [], [], {}

def launch(command, name, updates=None, pass_fds=()):
    log = (a.output/f'{name}.log').open('w'); logs.append(log)
    child_env = env.copy(); child_env.update(updates or {})
    child = subprocess.Popen(command, cwd=ROOT, env=child_env, stdout=log, stderr=subprocess.STDOUT, pass_fds=pass_fds)
    processes.append(child); labels[child.pid] = name
    return child


def server(name, width, height):
    read, write = os.pipe()
    child = launch(['Xvfb', '-displayfd', str(write), '-screen', '0', f'{width}x{height}x24', '-nolisten', 'tcp', '-noreset', '-ac'], name, pass_fds=(write,))
    os.close(write)
    import select
    ready, _, _ = select.select([read], [], [], 15)
    if not ready:
        raise RuntimeError(f'{name} did not allocate a test display')
    display = ':'+os.read(read, 64).decode().strip(); os.close(read)
    if child.poll() is not None:
        raise RuntimeError(f'{name} failed')
    return display


def terminate(*_):
    raise KeyboardInterrupt

signal.signal(signal.SIGTERM, terminate)
info = a.output/'connection.json'
started = time.monotonic(); wall_start = time.time()
rows, previous, media_seen, media_replacements = [], {}, {}, {}
result = {'duration_seconds':a.seconds,'viewers':a.viewers,'quality':a.quality,'viewer_path':'production Backend' if a.service else 'direct ClientHandle',
          'topology':'same Ubuntu machine; separate processes; selected physical IPv4 address; private source Xvfb and independent viewer Xvfb displays (unless shared diagnostic mode); traffic stays local to this machine',
          'binary_sha256':hashlib.sha256(binary.read_bytes()).hexdigest(),'os':platform.platform(),
          'delay_method':'inverse 48-bit epoch-ms cells painted in the owned source; sampled after decoded iced handle update; excludes physical display scanout',
          'cpu_units':'one logical CPU = 100%','sample_interval_seconds':1}
result['slow_viewer'] = a.slow_viewer
result['slow_ui_delay_ms'] = a.slow_ms if a.slow_viewer else 0
result['cpu_model'] = next((line.split(':',1)[1].strip() for line in Path('/proc/cpuinfo').read_text().splitlines() if line.startswith('model name')), 'unknown')
result['system_load_before'] = os.getloadavg()
result['runtime'] = 'installed OS media libraries/plugins' if a.system_runtime else 'workspace build environment'
try:
    width, height = (1920, 1080) if a.quality == 'high' else (1280, 720)
    source_display = server('source-xvfb', width, height)
    viewer_display = server('viewer-xvfb', 1280, 800) if a.shared_viewer_display else None
    source = launch(['python3', str(ROOT/'scripts/verification/performance-source.py'), str(width), str(height)], 'source',
                    {'DISPLAY':source_display,'LANCAST_OWNED_PERFORMANCE_DISPLAY':source_display})
    time.sleep(.5)
    host = launch([str(binary),'--host',str(info),str(a.seconds+12)], 'host',
                  {**app_runtime,'DISPLAY':source_display,'LANCAST_PROBE_METRICS':str(a.output/'host.json')})
    deadline = time.monotonic()+20
    while not info.exists():
        if source.poll() is not None or host.poll() is not None or time.monotonic()>deadline:
            raise RuntimeError('Source/host failed before readiness')
        time.sleep(.1)
    clients=[]
    for i in range(a.viewers):
        name=f'viewer-{i+1}'
        display = viewer_display or server(f'{name}-xvfb', 1280, 800)
        command=[str(binary),'--viewer',str(info),str(a.seconds)]
        if a.service: command.append('--service')
        clients.append(launch(command,name,{**app_runtime,'DISPLAY':display,'LANCAST_PROBE_METRICS':str(a.output/f'{name}.json'),
                                           'LANCAST_PROBE_UI_DELAY_MS':str(a.slow_ms if a.slow_viewer == i+1 else 0)}))
    monitored=[host]+clients; hz=os.sysconf('SC_CLK_TCK')
    deadline=time.monotonic()+a.seconds+35; last_report=0
    while any(child.poll() is None for child in monitored):
        elapsed=time.monotonic()-started
        if time.monotonic()>deadline:
            raise RuntimeError('Load test timed out')
        if source.poll() is not None:
            raise RuntimeError('Source stopped unexpectedly')
        udp = {}
        for line in Path('/proc/net/udp').read_text().splitlines()[1:]:
            fields = line.split()
            if 49152 <= int(fields[1].split(':')[1], 16) <= 49215:
                udp[int(fields[9])] = int(fields[-1])
        for child in processes:
            name=labels[child.pid]
            log=(a.output/f'{name}.log').read_text()
            if 'MEDIA PROBE FAILED:' in log or (child.poll() is not None and child.returncode):
                raise RuntimeError(f'{name} failed; see its log')
            progress = re.findall(r'ICED PROGRESS decoded_display_updates=(\d+)', log)
            if name.startswith('viewer-') and not name.endswith('xvfb') and elapsed>20 and (not progress or int(progress[-1]) == 0):
                raise RuntimeError(f'{name} produced no decoded UI frames within the startup deadline')
            try:
                proc=Path(f'/proc/{child.pid}')
                state={line.split(':',1)[0]:line.split(':',1)[1].strip() for line in (proc/'status').read_text().splitlines()}
                stat=(proc/'stat').read_text().rsplit(')',1)[1].split()
                cpu=(int(stat[11])+int(stat[12]))/hz
                now=time.monotonic(); last=previous.get(child.pid)
                percent=(cpu-last[1])/(now-last[0])*100 if last else 0
                previous[child.pid]=(now,cpu)
                fds = list((proc/'fd').iterdir())
                sockets = set()
                for fd in fds:
                    try:
                        target = os.readlink(fd)
                        if target.startswith('socket:['): sockets.add(int(target[8:-1]))
                    except (FileNotFoundError, ProcessLookupError, PermissionError):
                        pass
                current_media = sockets.intersection(udp)
                seen = media_seen.setdefault(name, set())
                if elapsed>15:
                    media_replacements[name] = media_replacements.get(name,0)+len(current_media-seen)
                seen.update(current_media)
                rows.append([elapsed,name,percent,int(state.get('VmRSS','0').split()[0]),int(state['Threads']),len(fds),sum(udp.get(inode,0) for inode in sockets)])
            except (FileNotFoundError, ProcessLookupError, PermissionError):
                pass
        if elapsed-last_report>=30:
            print(f'PROGRESS {elapsed:.0f}s / {a.seconds}s; {sum(child.poll() is None for child in clients)}/{a.viewers} viewers active',flush=True)
            last_report=elapsed
        time.sleep(1)
    for child in monitored: child.wait(timeout=2)
    result['returncodes']={labels[child.pid]:child.returncode for child in monitored}
    result['metrics']={labels[child.pid]:json.loads((a.output/f'{labels[child.pid]}.json').read_text()) for child in monitored}
    result['resources']={}
    for child in processes:
        name=labels[child.pid]; values=[r for r in rows if r[1]==name and 15<r[0]<a.seconds-3 and r[3]>0]
        if not values: raise RuntimeError(f'No steady-state resource samples for {name}')
        first=values[:min(30,len(values))]; last=values[-min(30,len(values)):]
        result['resources'][name]={'cpu_mean':statistics.mean(r[2] for r in values),'cpu_peak':max(r[2] for r in values),
            'rss_peak_kib':max(r[3] for r in values),'rss_first_window_kib':statistics.median(r[3] for r in first),
            'rss_last_window_kib':statistics.median(r[3] for r in last),
            'threads_first':statistics.median(r[4] for r in first),'threads_last':statistics.median(r[4] for r in last),
            'fd_first':statistics.median(r[5] for r in first),'fd_last':statistics.median(r[5] for r in last),
            'udp_media_socket_drops_peak':max(r[6] for r in values),
            'new_media_sockets_after_warmup':media_replacements.get(name,0)}
    for name, m in result['metrics'].items():
        if name=='host': continue
        active_seconds = m['elapsed_seconds']-m['first_frame_seconds']
        m['steady_ui_fps'] = (m['ui_updates']-1)/active_seconds
        target = {'low':12,'balanced':18,'high':25}[a.quality]
        m['profile_target_fps'] = target
        m['ui_is_deliberately_slow'] = name == f'viewer-{a.slow_viewer}'
        if m['ui_updates']<10 or m['visual_timestamp_samples']<.95*m['ui_updates'] or m['maximum_ui_frame_gap_ms']>2000:
            raise RuntimeError(f'{name} did not maintain fresh measured video')
        if not m['ui_is_deliberately_slow'] and m['steady_ui_fps'] < .9*target:
            raise RuntimeError(f'{name} achieved {m["steady_ui_fps"]:.2f} UI updates/s, below 90% of the {target} FPS profile target')
    result['passed']=True
except BaseException as error:
    result['passed']=False;result['error']=str(error)
    raise
finally:
    for child in reversed(processes):
        if child.poll() is None:child.terminate()
    for child in reversed(processes):
        try:child.wait(timeout=5)
        except subprocess.TimeoutExpired:child.kill();child.wait()
    for log in logs:log.close()
    shutil.rmtree(a.output/'profiles', ignore_errors=True)
    result['runner_seconds']=time.monotonic()-started
    result['system_load_after'] = os.getloadavg()
    result['wall_clock_drift_seconds']=(time.time()-wall_start)-result['runner_seconds']
    (a.output/'result.json').write_text(json.dumps(result,indent=2)+'\n')
    with (a.output/'resources.csv').open('w') as out:
        writer=csv.writer(out);writer.writerow(['elapsed_seconds','role','cpu_percent_one_core','rss_kib','threads','open_fds','udp_media_socket_drops']);writer.writerows(rows)
    print(json.dumps(result,indent=2),flush=True)
