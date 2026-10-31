#!/usr/bin/env python3
"""Stage an x64 MSVC app and minimal GStreamer import closure. No downloads.

Requires verified official GStreamer and collected Rust/runtime notices.
"""
import argparse
import hashlib
import json
import pathlib
import shutil
import struct


def imports(path):
    data = path.read_bytes()
    pe = struct.unpack_from('<I', data, 0x3c)[0]
    if data[pe:pe + 4] != b'PE\0\0':
        raise ValueError(f'Not a PE file: {path}')
    machine, count = struct.unpack_from('<HH', data, pe + 4)
    if machine != 0x8664:
        raise ValueError(f'Not x64: {path}')
    optional_size = struct.unpack_from('<H', data, pe + 20)[0]
    optional = pe + 24
    if struct.unpack_from('<H', data, optional)[0] != 0x20b:
        raise ValueError(f'Not PE32+: {path}')
    sections = optional + optional_size

    def offset(rva):
        for i in range(count):
            size, address, raw_size, raw = struct.unpack_from('<IIII', data, sections + i * 40 + 8)
            if address <= rva < address + max(size, raw_size):
                return raw + rva - address
        raise ValueError(f'Unmapped PE address {rva:x}: {path}')

    def name(rva):
        start = offset(rva)
        return data[start:data.index(0, start)].decode('ascii').lower()

    result = set()
    rva, size = struct.unpack_from('<II', data, optional + 112 + 8)
    if rva:
        table = offset(rva)
        for pos in range(table, table + size, 20):
            descriptor = struct.unpack_from('<IIIII', data, pos)
            if not any(descriptor):
                break
            result.add(name(descriptor[3]))
    rva, size = struct.unpack_from('<II', data, optional + 112 + 13 * 8)
    if rva:
        table = offset(rva)
        image_base = struct.unpack_from('<Q', data, optional + 24)[0]
        for pos in range(table, table + size, 32):
            descriptor = struct.unpack_from('<IIIIIIII', data, pos)
            if not any(descriptor):
                break
            result.add(name(descriptor[1] if descriptor[0] & 1 else descriptor[1] - image_base))
    return result


SYSTEM = set('''advapi32 avrt bcrypt bcryptprimitives cabinet cfgmgr32 comctl32 comdlg32 crypt32
cryptbase cryptsp d2d1 d3d11 d3d12 d3dcompiler_47 dbghelp dnsapi dwmapi dwrite dxgi
dxva2 gdi32 imm32 iphlpapi kernel32 kernelbase mf mfplat mfreadwrite mfuuid msimg32
msvcrt ncrypt netapi32 normaliz ntdll ole32 oleaut32 opengl32 powrprof propsys psapi
rpcrt4 secur32 setupapi shell32 shlwapi shcore ucrtbase user32 userenv usp10 uxtheme
version windowscodecs winhttp wininet winmm winspool wintrust winusb ws2_32 wtsapi32
runtimeobject combase windowsapp'''.split())

parser = argparse.ArgumentParser()
for option in ('gstreamer', 'binary', 'notices', 'output'):
    parser.add_argument('--' + option, type=pathlib.Path, required=True)
parser.add_argument('--crt', type=pathlib.Path, help='Authorized app-local MSVC redistributable DLL directory')
parser.add_argument('--viewer-only', action='store_true', help='Use the restricted viewer branding')
args = parser.parse_args()
prefix, output = args.gstreamer.resolve(), args.output.resolve()
if output.exists():
    raise SystemExit('Choose a new stage directory; existing output is preserved.')
output.mkdir(parents=True)
project = pathlib.Path(__file__).resolve().parents[2]
binary = output / 'runtime/bin/lancast.exe'
binary.parent.mkdir(parents=True, exist_ok=True)
shutil.copyfile(args.binary, binary)
shutil.copyfile(project / 'packaging/windows/lancast.cmd', output / 'lancast.cmd')
shutil.copyfile(project / 'LICENSE', output / 'LICENSE.txt')
icon_name = 'lancast-viewer' if args.viewer_only else 'lancast'
shutil.copyfile(project / f'assets/branding/{icon_name}.ico', output / 'lancast.ico')
shutil.copytree(project / 'docs', output / 'docs')
shutil.copytree(args.notices, output / 'licenses')
runtime_notices = prefix / 'share/licenses'
if not runtime_notices.is_dir():
    raise SystemExit('The official GStreamer distribution license directory is required.')
shutil.copytree(runtime_notices, output / 'licenses/gstreamer-distribution')
plugins = ['gstcoreelements', 'gstapp', 'gstvideoconvertscale', 'gstvideorate', 'gstvpx', 'gstd3d11']
pending = [binary]
for relative in [*(f'lib/gstreamer-1.0/{p}.dll' for p in plugins),
                 'libexec/gstreamer-1.0/gst-plugin-scanner.exe',
                 'bin/gspawn-win64-helper.exe', 'bin/gspawn-win64-helper-console.exe']:
    destination = output / 'runtime' / relative
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(prefix / relative, destination)
    pending.append(destination)
available = {p.name.lower(): p for p in (prefix / 'bin').glob('*.dll')}
if args.crt:
    available.update({p.name.lower(): p for p in args.crt.glob('*.dll')})
copied, system = set(), set()
while pending:
    path = pending.pop()
    for dll in imports(path):
        if dll in copied:
            continue
        if dll in available:
            destination = output / 'runtime/bin' / available[dll].name
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(available[dll], destination)
            copied.add(dll)
            pending.append(destination)
        elif dll.startswith(('api-ms-win-', 'ext-ms-win-')) or dll.removesuffix('.dll') in SYSTEM:
            system.add(dll)
        else:
            raise SystemExit(f'Missing non-system dependency {dll} imported by {path}')
files = sorted(p for p in output.rglob('*') if p.is_file())
manifest = {'architecture': 'x86_64-pc-windows-msvc', 'plugins': plugins,
            'profile': 'viewer-only' if args.viewer_only else 'host-and-viewer', 'icon': icon_name,
            'bundled_dlls': sorted(copied), 'windows_system_imports': sorted(system),
            'files': {p.relative_to(output).as_posix(): hashlib.sha256(p.read_bytes()).hexdigest() for p in files}}
(output / 'runtime-manifest.json').write_text(json.dumps(manifest, indent=2) + '\n')
print(f'Staged {len(copied)} runtime DLLs and {len(plugins)} plugins in {output}')
