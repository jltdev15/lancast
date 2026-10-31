#!/usr/bin/env python3
"""Generate scalable LANCast marks and native icon formats from original vectors.

Requires system Cairo/librsvg and Pillow for development only. The app embeds
the generated RGBA bytes and does not require an SVG renderer at runtime.
"""
import ctypes as c
from pathlib import Path
import shutil

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'assets/branding'
OUT.mkdir(parents=True, exist_ok=True)

HOST = '''<defs><linearGradient id="bg" x2=".8" y2="1"><stop stop-color="#153659"/><stop offset="1" stop-color="#081625"/></linearGradient></defs>
<rect x="8" y="8" width="496" height="496" rx="108" fill="url(#bg)"/>
<rect x="9" y="9" width="494" height="494" rx="107" fill="none" stroke="#87DBFF" stroke-opacity=".13" stroke-width="2"/>
<g fill="none" stroke="#83DFFF" stroke-width="24" stroke-linecap="round" stroke-linejoin="round">
<path d="M248 334h126c22 0 40-18 40-40V158c0-22-18-40-40-40H138c-22 0-40 18-40 40v80"/>
<path d="M272 340v46m-64 0h128"/>
<path d="M124 220c57 0 104 47 104 104m-104-52c29 0 52 23 52 52"/>
</g><circle cx="124" cy="324" r="14" fill="#FFFFFF"/>'''

VIEWER = '''<defs><linearGradient id="bg" x2=".8" y2="1"><stop stop-color="#383269"/><stop offset="1" stop-color="#15172C"/></linearGradient></defs>
<rect x="8" y="8" width="496" height="496" rx="108" fill="url(#bg)"/>
<rect x="9" y="9" width="494" height="494" rx="107" fill="none" stroke="#D7CCFF" stroke-opacity=".15" stroke-width="2"/>
<g fill="none" stroke="#BDB2FF" stroke-width="24" stroke-linecap="round" stroke-linejoin="round">
<rect x="98" y="118" width="316" height="216" rx="40"/><path d="M256 340v46m-64 0h128"/>
</g><path d="m225 179 85 47-85 47z" fill="#F8F5FF" stroke="#F8F5FF" stroke-width="12" stroke-linejoin="round"/>'''


def svg(body, width=512, height=512):
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">{body}</svg>\n'


def bind(lib, name, result, arguments):
    function = getattr(lib, name)
    function.restype, function.argtypes = result, arguments
    return function


cairo = c.CDLL('libcairo.so.2')
rsvg = c.CDLL('librsvg-2.so.2')
gobject = c.CDLL('libgobject-2.0.so.0')
P, I, D, S = c.c_void_p, c.c_int, c.c_double, c.c_char_p
bind(cairo, 'cairo_image_surface_create', P, [I, I, I])
bind(cairo, 'cairo_create', P, [P])
bind(cairo, 'cairo_scale', None, [P, D, D])
bind(cairo, 'cairo_surface_write_to_png', I, [P, S])
bind(cairo, 'cairo_destroy', None, [P])
bind(cairo, 'cairo_surface_destroy', None, [P])
bind(cairo, 'cairo_select_font_face', None, [P, S, I, I])
bind(cairo, 'cairo_set_font_size', None, [P, D])
bind(cairo, 'cairo_move_to', None, [P, D, D])
bind(cairo, 'cairo_text_path', None, [P, S])
bind(rsvg, 'rsvg_handle_new_from_data', P, [S, c.c_size_t, P])
bind(rsvg, 'rsvg_handle_render_cairo', I, [P, P])
bind(gobject, 'g_object_unref', None, [P])


def render(source, destination, width, height, view_width=512, view_height=512):
    data = source.encode()
    handle = rsvg.rsvg_handle_new_from_data(data, len(data), None)
    assert handle, 'Invalid SVG'
    surface = cairo.cairo_image_surface_create(0, width, height)
    context = cairo.cairo_create(surface)
    cairo.cairo_scale(context, width / view_width, height / view_height)
    assert rsvg.rsvg_handle_render_cairo(handle, context)
    assert cairo.cairo_surface_write_to_png(surface, str(destination).encode()) == 0
    cairo.cairo_destroy(context)
    cairo.cairo_surface_destroy(surface)
    gobject.g_object_unref(handle)


class Header(c.Structure):
    _fields_ = [('type', I), ('length', I)]


class Point(c.Structure):
    _fields_ = [('x', D), ('y', D)]


class Data(c.Union):
    _fields_ = [('header', Header), ('point', Point)]


class PathData(c.Structure):
    _fields_ = [('status', I), ('data', c.POINTER(Data)), ('num_data', I)]


bind(cairo, 'cairo_copy_path', c.POINTER(PathData), [P])
bind(cairo, 'cairo_path_destroy', None, [c.POINTER(PathData)])


def outlined_text(text, x, y, size, bold=True):
    surface = cairo.cairo_image_surface_create(0, 1, 1)
    context = cairo.cairo_create(surface)
    cairo.cairo_select_font_face(context, b'DejaVu Sans', 0, int(bold))
    cairo.cairo_set_font_size(context, size)
    cairo.cairo_move_to(context, x, y)
    cairo.cairo_text_path(context, text.encode())
    path = cairo.cairo_copy_path(context)
    assert path.contents.status == 0
    commands, index = [], 0
    while index < path.contents.num_data:
        header = path.contents.data[index].header
        points = [path.contents.data[index + n].point for n in range(1, header.length)]
        if header.type == 3:
            commands.append('Z')
        else:
            prefix = {0: 'M', 1: 'L', 2: 'C'}[header.type]
            commands.append(prefix + ' '.join(f'{p.x:.3f},{p.y:.3f}' for p in points))
        index += header.length
    cairo.cairo_path_destroy(path)
    cairo.cairo_destroy(context)
    cairo.cairo_surface_destroy(surface)
    return ' '.join(commands)


for role, body in [('lancast', HOST), ('lancast-viewer', VIEWER)]:
    source = svg(body)
    (OUT / f'{role}.svg').write_text(source)
    images = []
    for size in [16, 24, 32, 48, 64, 128, 256, 512]:
        file = OUT / f'{role}-{size}.png'
        render(source, file, size, size)
        image = Image.open(file).convert('RGBA')
        if size <= 256:
            images.append(image)
        if size == 128:
            (OUT / f'{role}-128.rgba').write_bytes(image.tobytes())
    images[-1].save(OUT / f'{role}.ico', format='ICO', bitmap_format='bmp',
                    sizes=[im.size for im in images], append_images=images[:-1])
    for dark, ink in [(False, '#11243A'), (True, '#F4F7FF')]:
        suffix = '-dark' if dark else ''
        wordmark = outlined_text('LANCast', 388, 224, 170)
        caption = outlined_text('VIEWER' if role.endswith('viewer') else 'LOCAL SCREEN SHARING',
                                397, 287, 34, False)
        artwork = svg(f'<g transform="translate(30 30) scale(.586)">{body}</g>'
                      f'<path fill="{ink}" d="{wordmark}"/>'
                      f'<path fill="{ink}" opacity=".7" d="{caption}"/>', 1240, 360)
        (OUT / f'{role}-logo{suffix}.svg').write_text(artwork)
        render(artwork, OUT / f'{role}-logo{suffix}.png', 1240, 360, 1240, 360)

# Preserve the original source path for downstream references.
shutil.copyfile(OUT / 'lancast.svg', ROOT / 'assets/lancast.svg')
notice = Path('/usr/share/doc/fonts-dejavu-core/copyright')
if notice.exists():
    (OUT / 'TYPEFACE-NOTICE.txt').write_text(
        '\n'.join(line.rstrip() for line in notice.read_text().splitlines()) + '\n')

preview = Image.new('RGB', (1440, 920), '#EEF3F8')
draw = ImageDraw.Draw(preview)
font = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 28)
small = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf', 19)
for row, role, label in [(0, 'lancast', 'LANCast · Host & viewer'),
                          (1, 'lancast-viewer', 'LANCast Viewer · View only')]:
    y = row * 460
    draw.text((54, y + 30), label, fill='#20344D', font=font)
    logo = Image.open(OUT / f'{role}-logo.png').convert('RGBA')
    logo.thumbnail((1060, 308), Image.Resampling.LANCZOS)
    preview.paste(logo, (30, y + 80), logo)
    for x, size in [(1080, 128), (1250, 64), (1350, 32)]:
        im = Image.open(OUT / f'{role}-{size}.png').convert('RGBA')
        preview.paste(im, (x, y + 170 + (128-size)//2), im)
        draw.text((x, y + 320), str(size), fill='#53667C', font=small)
    draw.rounded_rectangle((50, y + 365, 1390, y + 430), 18, fill='#101828')
    draw.text((77, y + 387), 'SVG master  /  PNG 16–512  /  Windows ICO  /  Embedded window icon',
              fill='#C2D1E4', font=small)
preview.save(OUT / 'branding-preview.png')
print(f'Generated SVG logos, PNG sizes, native ICO and RGBA icons in {OUT}')
