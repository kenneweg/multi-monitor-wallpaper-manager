"""Deterministic SVG rasterizer/ICO packer; Python standard library only.
All sizes are antialiased; integer-aligned frame edges remain crisp.
Tray polygons use individually drawn size-specific coordinates.
Run after editing the original SVG sources; no dependency enters the executable.
"""
import struct
import zlib
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ICONS = ROOT / 'assets/icons'
MAIN_SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]
TRAY_SIZES = [16, 20, 24, 32]


def raster(path, size, samples=1):
    svg = ET.parse(path).getroot()
    view = float(svg.attrib['viewBox'].split()[2])
    factor = size/view
    def tag(node):
        return node.tag.split('}')[-1]
    def primitive(node):
        kind = tag(node)
        if kind == 'polygon':
            return kind, [(float(x)*factor, float(y)*factor)
                          for x,y in (p.split(',') for p in node.attrib['points'].split())]
        return kind, {k:float(v)*factor for k,v in node.attrib.items() if k in ['x','y','width','height','rx','cx','cy','r']}
    clips = {node.attrib['id']: primitive(list(node)[0]) for node in svg.iter() if tag(node) == 'clipPath'}
    shapes = []
    def gather(node, clip=None):
        if tag(node) == 'defs':
            return
        if 'clip-path' in node.attrib:
            clip = clips[node.attrib['clip-path'][5:-1]]
        if tag(node) in ['polygon','circle','rect']:
            shapes.append((primitive(node),bytes.fromhex(node.attrib['fill'].removeprefix('#')),clip))
        else:
            for child in node:
                gather(child,clip)
    gather(svg)
    def inside(x, y, shape):
        kind, values = shape
        if kind == 'polygon':
            result = False
            for (ax, ay), (bx, by) in zip(values, values[1:] + values[:1]):
                if (ay > y) != (by > y) and x < (bx-ax)*(y-ay)/(by-ay)+ax:
                    result = not result
            return result
        if kind == 'circle':
            return (x-values['cx'])**2 + (y-values['cy'])**2 <= values['r']**2
        left,top = values.get('x',0),values.get('y',0)
        w,h,r = values['width'],values['height'],values.get('rx',0)
        if not (left <= x < left+w and top <= y < top+h):
            return False
        dx = max(left+r-x,0,x-(left+w-r))
        dy = max(top+r-y,0,y-(top+h-r))
        return dx*dx+dy*dy <= r*r
    pixels = bytearray()
    for y in range(size):
        for x in range(size):
            colors = []
            for sy in range(samples):
                for sx in range(samples):
                    color = (0, 0, 0, 0)
                    for shape, fill, clip in shapes:
                        px,py = x+(sx+.5)/samples,y+(sy+.5)/samples
                        if inside(px,py,shape) and (clip is None or inside(px,py,clip)):
                            color = (*fill, 255)
                    colors.append(color)
            alpha = sum(c[3] for c in colors)
            rgb = [round(sum(c[i]*c[3] for c in colors)/alpha) if alpha else 0 for i in range(3)]
            pixels.extend([*rgb, round(alpha/len(colors))])
    return bytes(pixels)


def png(size, pixels, height=None):
    height = height or size
    def chunk(name, data):
        return struct.pack('>I', len(data)) + name + data + struct.pack('>I', zlib.crc32(name+data))
    rows = b''.join(b'\0'+pixels[y*size*4:(y+1)*size*4] for y in range(height))
    return (b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR', struct.pack('>IIBBBBB', size, height, 8, 6, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(rows, 9)) + chunk(b'IEND', b''))


def ico(name, sizes, sources, samples):
    images = [png(n, raster(source, n, samples)) for n, source in zip(sizes, sources)]
    offset = 6+16*len(sizes)
    result = bytearray(struct.pack('<HHH', 0, 1, len(sizes)))
    for size, data in zip(sizes, images):
        result.extend(struct.pack('<BBBBHHII', size % 256, size % 256, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    (ICONS/name).write_bytes(result+b''.join(images))


def preview(path):
    # Each row: main / light-taskbar tray / dark-taskbar tray, at 100, 150, 200%.
    width, height = 960, 360
    pixels = bytearray([239, 243, 246, 255] * width * height)
    for row, size in enumerate([16, 24, 32]):
        for col, kind in enumerate(['main', 'tray-light', 'tray-dark']):
            bg = (24, 28, 34) if kind == 'tray-dark' else (246, 247, 249)
            for y in range(row*120, (row+1)*120):
                for x in range(col*212, min(width, (col+1)*212)):
                    offset = (y*width+x)*4
                    pixels[offset:offset+4] = bytes([*bg, 255])
            source = ICONS/('main.svg' if kind == 'main' else f'{kind}-{size}.svg')
            image = raster(source, size, 4)
            for zoom, origin in [(1, (col*212+18, row*120+40)), (3, (col*212+72, row*120+10))]:
                for y in range(size*zoom):
                    for x in range(size*zoom):
                        src = ((y//zoom)*size+x//zoom)*4
                        rgb, alpha = image[src:src+3], image[src+3]/255
                        dst = ((origin[1]+y)*width+origin[0]+x)*4
                        pixels[dst:dst+4] = bytes([*(round(c*alpha+b*(1-alpha)) for c,b in zip(rgb,bg)), 255])
    large = raster(ICONS/'main.svg', 256, 4)
    for y in range(256):
        for x in range(256):
            src = (y*256+x)*4
            alpha = large[src+3]/255
            dst = ((52+y)*width+672+x)*4
            pixels[dst:dst+4] = bytes([*(round(c*alpha+bg*(1-alpha)) for c,bg in zip(large[src:src+3], (239,243,246))),255])
    path.write_bytes(png(width, pixels, height))


if __name__ == '__main__':
    ico('main.ico', MAIN_SIZES, [ICONS/'main.svg']*len(MAIN_SIZES), 4)
    for theme in ['light', 'dark']:
        ico(f'tray-{theme}.ico', TRAY_SIZES, [ICONS/f'tray-{theme}-{n}.svg' for n in TRAY_SIZES], 4)
    import sys
    if len(sys.argv) > 1:
        preview(Path(sys.argv[1]))
