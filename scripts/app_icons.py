#!/usr/bin/env python3
"""Write every Lumen app icon from the four paths of assets/lumen-logo.svg.

Usage: scripts/app_icons.py           write the files
       scripts/app_icons.py --check   fail when a committed file differs

Standard library only, so the same pixels come out on every system.

Tile: ground #17171a, mark #e6e6e6, on a 1024 canvas with a 100 margin (824 body),
corner radius 185, mark 60 percent of the body. "Full bleed" is the same design as
an unrounded square filling the canvas, for systems that mask icons themselves.
"Compact" drops the margin, for sizes where the margin would starve the mark.

Small cut rule, used whenever the mark is under 24 px (from 24 px the four paths are
drawn as they are). Each channel between two neighbouring petals is bounded by a pair
of facing edges of the drawing, and its centre line runs midway between them. The
channel is widened to 1.25 px at the target size (one pixel plus a quarter, because a
diagonal channel of exactly one pixel renders as a grey smear): both petals are
clipped to half that width on their side of the centre line. Nothing else moves. The
vector small cut uses a 12 px target (21 units), so it holds from 12 px up.
"""

import math
import pathlib
import re
import struct
import sys
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
LOGO = ROOT / "assets/lumen-logo.svg"
OUT = "assets/app-icon"

GROUND = (0x17, 0x17, 0x1A)
INK = (0xE6, 0xE6, 0xE6)
SYMBOLIC_INK = "#2e3436"

# The viewBox of the logo file: the mark's square.
BOX_X, BOX_Y, SIDE = 19.0, 19.5, 203.5

CANVAS = 1024.0
MARGIN = 100.0
BODY = CANVAS - 2 * MARGIN
RADIUS = 185.0
MARK_SHARE = 0.60
SMALL_SHARE = 0.75
SMALLEST_TARGET = 12
FULL_FROM = 24
CHANNEL_PIXELS = 1.25

# The facing edges of each channel, as ((petal, segment), (petal, segment)).
# Petals are in file order: top, right, left, bottom. A segment is the index of its
# path command; its last leg (a curve's end tangent, a line itself) is the edge.
CHANNELS = (
    ((2, 2), (0, 6)),  # left and top
    ((0, 5), (1, 6)),  # top and right
    ((1, 4), (3, 3)),  # right and bottom
    ((3, 1), (2, 4)),  # bottom and left
)

ICNS = (  # type, pixels
    (b"icp4", 16),
    (b"ic11", 32),
    (b"icp5", 32),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic13", 256),
    (b"ic08", 256),
    (b"ic14", 512),
    (b"ic09", 512),
    (b"ic10", 1024),
)
ICO_SIZES = (16, 20, 24, 30, 32, 36, 40, 48, 64, 256)
LINUX_SIZES = (16, 24, 32, 48, 64, 128, 256, 512)


def read_logo():
    """The path data of the four petals."""
    paths = re.findall(r'<path d="([^"]+)"', LOGO.read_text())
    if len(paths) != 4:
        raise SystemExit(f"{LOGO}: expected four paths, found {len(paths)}")
    return paths


def segments(data):
    """Commands of a path as (kind, points); the first point is where it starts."""
    tokens = re.findall(r"[A-Za-z]|-?\d+(?:\.\d+)?", data)
    sizes = {"M": 2, "L": 2, "H": 1, "V": 1, "Q": 4, "C": 6, "Z": 0}
    out, at, start, i = [], (0.0, 0.0), (0.0, 0.0), 0
    while i < len(tokens):
        kind = tokens[i]
        if kind not in sizes:
            raise SystemExit(f"unsupported path command {kind!r}")
        i += 1
        values = [float(v) for v in tokens[i : i + sizes[kind]]]
        i += sizes[kind]
        if kind == "H":
            points = [(values[0], at[1])]
        elif kind == "V":
            points = [(at[0], values[0])]
        elif kind == "Z":
            points = [start]
        else:
            points = list(zip(values[::2], values[1::2]))
        out.append((kind, [at] + points))
        at = points[-1]
        if kind == "M":
            start = at
    return out


def flatten(data, steps=32):
    """A path as a polygon."""
    poly = []
    for kind, pts in segments(data):
        if kind == "M":
            poly.append(pts[1])
        elif kind in "QC":
            for n in range(1, steps + 1):
                t = n / steps
                row = pts
                while len(row) > 1:
                    row = [
                        (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t)
                        for a, b in zip(row, row[1:])
                    ]
                poly.append(row[0])
        else:
            poly.append(pts[-1])
    return poly


def channel_lines(paths):
    """For each channel: width, centre point, unit normal, the two petals.

    The normal points from the first petal's side to the second's.
    """
    parsed = [segments(p) for p in paths]
    lines = []
    for (pa, sa), (pb, sb) in CHANNELS:
        a0, a1 = parsed[pa][sa][1][-2:]
        b0, b1 = parsed[pb][sb][1][-2:]
        da = (a1[0] - a0[0], a1[1] - a0[1])
        db = (b1[0] - b0[0], b1[1] - b0[1])
        if da[0] * db[0] + da[1] * db[1] < 0:
            db = (-db[0], -db[1])
        la, lb = math.sqrt(da[0] ** 2 + da[1] ** 2), math.sqrt(db[0] ** 2 + db[1] ** 2)
        d = (da[0] / la + db[0] / lb, da[1] / la + db[1] / lb)
        length = math.sqrt(d[0] ** 2 + d[1] ** 2)
        normal = (-d[1] / length, d[0] / length)
        mid_a = ((a0[0] + a1[0]) / 2, (a0[1] + a1[1]) / 2)
        mid_b = ((b0[0] + b1[0]) / 2, (b0[1] + b1[1]) / 2)
        width = (mid_b[0] - mid_a[0]) * normal[0] + (mid_b[1] - mid_a[1]) * normal[1]
        if width < 0:
            normal, width = (-normal[0], -normal[1]), -width
        centre = ((mid_a[0] + mid_b[0]) / 2, (mid_a[1] + mid_b[1]) / 2)
        # The drawing measures 7.6 to 10.7; anything else means a wrong segment.
        if not 6 < width < 13:
            raise SystemExit(f"channel between petals {pa} and {pb} measures {width:.1f}")
        lines.append((width, centre, normal, pa, pb))
    return lines


def clip(poly, centre, normal, keep):
    """The part of a polygon with (p - centre) . normal >= keep."""
    out = []
    for p, q in zip(poly, poly[1:] + poly[:1]):
        dp = (p[0] - centre[0]) * normal[0] + (p[1] - centre[1]) * normal[1] - keep
        dq = (q[0] - centre[0]) * normal[0] + (q[1] - centre[1]) * normal[1] - keep
        if dp >= 0:
            out.append(p)
        if (dp >= 0) != (dq >= 0):
            t = dp / (dp - dq)
            out.append((p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t))
    return out


def petals(paths, gap):
    """The four petals in logo units, every channel at least `gap` wide."""
    polys = [flatten(p) for p in paths]
    for width, centre, normal, first, second in channel_lines(paths):
        if width >= gap:
            continue
        polys[first] = clip(polys[first], centre, (-normal[0], -normal[1]), gap / 2)
        polys[second] = clip(polys[second], centre, normal, gap / 2)
    return polys


def coverage(polys, size):
    """Per-pixel covered area of non-overlapping polygons, as floats 0 to 1."""
    stride = size + 2
    acc = [0.0] * (stride * size)
    for poly in polys:
        for (x0, y0), (x1, y1) in zip(poly, poly[1:] + poly[:1]):
            if y0 == y1:
                continue
            direction = 1.0
            if y0 > y1:
                x0, y0, x1, y1, direction = x1, y1, x0, y0, -1.0
            slope = (x1 - x0) / (y1 - y0)
            for row in range(max(int(y0), 0), min(int(math.ceil(y1)), size)):
                top, bottom = max(y0, row), min(y1, row + 1)
                if bottom <= top:
                    continue
                a = x0 + (top - y0) * slope
                b = x0 + (bottom - y0) * slope
                left = min(max(min(a, b), 0.0), size)
                right = min(max(max(a, b), 0.0), size)
                per = (bottom - top) * direction
                base = row * stride
                for column in range(int(left), max(int(math.ceil(right)), int(left) + 1)):
                    lo, hi = max(left, column), min(right, column + 1)
                    height = per * (hi - lo) / (right - left) if right > left else per
                    area = height * (column + 1 - (lo + hi) / 2)
                    acc[base + column] += area
                    acc[base + column + 1] += height - area
    out = [0.0] * (size * size)
    for row in range(size):
        running = 0.0
        for column in range(size):
            running += acc[row * stride + column]
            value = abs(running)
            out[row * size + column] = 1.0 if value > 1.0 else value
    return out


def rounded_square(origin, side, radius, steps=64):
    """A rounded square as a polygon; corners are circular Bezier arcs."""
    if radius <= 0:
        end = origin + side
        return [(origin, origin), (end, origin), (end, end), (origin, end)]
    k = radius * 0.5522847498
    a, b = origin, origin + side
    r = radius
    data = (
        f"M{a + r} {a} L{b - r} {a} C{b - r + k} {a} {b} {a + r - k} {b} {a + r} "
        f"L{b} {b - r} C{b} {b - r + k} {b - r + k} {b} {b - r} {b} "
        f"L{a + r} {b} C{a + r - k} {b} {a} {b - r + k} {a} {b - r} "
        f"L{a} {a + r} C{a} {a + r - k} {a + r - k} {a} {a + r} {a}Z"
    )
    return flatten(data, steps)


def layout(kind, size):
    """(tile origin, tile side, radius, mark side) in pixels."""
    if kind == "full":
        return 0.0, float(size), 0.0, size * MARK_SHARE
    if kind == "compact":
        share = SMALL_SHARE if size <= 24 else MARK_SHARE
        return 0.0, float(size), size * RADIUS / BODY, size * share
    # The margined tile; at 16 px a one pixel margin is all that can be spared.
    if size <= 16:
        origin, body = 1.0, size - 2.0
        return origin, body, body * RADIUS / BODY, body * SMALL_SHARE
    scale = size / CANVAS
    return MARGIN * scale, BODY * scale, RADIUS * scale, BODY * MARK_SHARE * scale


def small_gap(mark):
    """The channel width in logo units for a mark of `mark` pixels."""
    return CHANNEL_PIXELS * SIDE / mark if mark < FULL_FROM else 0.0


def render(paths, kind, size):
    """RGBA bytes of one icon."""
    origin, side, radius, mark = layout(kind, size)
    scale = mark / SIDE
    offset = (size - mark) / 2
    placed = [
        [(offset + (x - BOX_X) * scale, offset + (y - BOX_Y) * scale) for x, y in poly]
        for poly in petals(paths, small_gap(mark))
    ]
    tile = coverage([rounded_square(origin, side, radius)], size)
    ink = coverage(placed, size)
    out = bytearray(size * size * 4)
    for i, (t, m) in enumerate(zip(tile, ink)):
        if t <= 0:
            continue
        m = min(m / t, 1.0)
        for c in range(3):
            out[4 * i + c] = int(GROUND[c] + (INK[c] - GROUND[c]) * m + 0.5)
        out[4 * i + 3] = int(t * 255 + 0.5)
    return bytes(out)


def png(rgba, size):
    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    stride = size * 4
    rows = b"".join(b"\0" + rgba[y * stride : (y + 1) * stride] for y in range(size))
    head = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", head)
        + chunk(b"IDAT", zlib.compress(rows, 9))
        + chunk(b"IEND", b"")
    )


def ico(images):
    """A Windows icon of PNG entries, from (size, png) pairs."""
    offset = 6 + 16 * len(images)
    directory, body = b"", b""
    for size, data in images:
        side = size % 256
        directory += struct.pack(
            "<BBBBHHII", side, side, 0, 0, 1, 32, len(data), offset + len(body)
        )
        body += data
    return struct.pack("<HHH", 0, 1, len(images)) + directory + body


def icns(images):
    """A macOS icon of PNG entries, from (type, png) pairs."""
    body = b"".join(t + struct.pack(">I", len(d) + 8) + d for t, d in images)
    return b"icns" + struct.pack(">I", len(body) + 8) + body


def number(value):
    text = f"{value:.2f}".rstrip("0").rstrip(".")
    return "0" if text == "-0" else text


def polygon_path(poly):
    points = []
    for x, y in poly:
        point = f"{number(x)} {number(y)}"
        if not points or points[-1] != point:
            points.append(point)
    return "M" + " L".join(points) + "Z"


def mark_svg(paths, fill, size):
    """The small cut alone."""
    body = "".join(
        f'  <path d="{polygon_path(p)}"/>\n'
        for p in petals(paths, small_gap(SMALLEST_TARGET))
    )
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="19 19.5 203.5 203.5" '
        f'width="{size}" height="{size}" fill="{fill}" role="img" aria-label="Lumen">\n'
        f"  <title>Lumen</title>\n{body}</svg>\n"
    ).encode()


def tile_svg(paths, full_bleed):
    """The tile as a vector: the four paths of the logo, untouched."""
    mark = (CANVAS if full_bleed else BODY) * MARK_SHARE
    scale = mark / SIDE
    offset = (CANVAS - mark) / 2
    if full_bleed:
        ground = '<rect width="1024" height="1024" fill="#17171a"/>'
    else:
        ground = '<rect x="100" y="100" width="824" height="824" rx="185" fill="#17171a"/>'
    body = "".join(f'    <path d="{p}"/>\n' for p in paths)
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" '
        'height="1024" role="img" aria-label="Lumen">\n'
        f"  <title>Lumen</title>\n  {ground}\n"
        f'  <g fill="#e6e6e6" transform="translate({offset - BOX_X * scale:.4f} '
        f'{offset - BOX_Y * scale:.4f}) scale({scale:.6f})">\n{body}  </g>\n</svg>\n'
    ).encode()


def build():
    """Every generated file, by repository path."""
    paths = read_logo()
    cache = {}

    def image(kind, size):
        if (kind, size) not in cache:
            cache[kind, size] = png(render(paths, kind, size), size)
        return cache[kind, size]

    files = {
        "assets/lumen-mark-small.svg": mark_svg(paths, "currentColor", 16),
        f"{OUT}/lumen.svg": tile_svg(paths, False),
        f"{OUT}/lumen-symbolic.svg": mark_svg(paths, SYMBOLIC_INK, 16),
        f"{OUT}/lumen.icns": icns([(t, image("tile", s)) for t, s in ICNS]),
        f"{OUT}/lumen.ico": ico([(s, image("compact", s)) for s in ICO_SIZES]),
        "crates/lumen-companion/assets/icon.svg": tile_svg(paths, True),
        "crates/lumen-companion/assets/icon-192.png": image("full", 192),
        "crates/lumen-companion/assets/icon-512.png": image("full", 512),
    }
    for size in LINUX_SIZES:
        # Up to 48 px the margin costs too much of the mark.
        files[f"{OUT}/png/{size}.png"] = image("compact" if size <= 48 else "tile", size)
    files[f"{OUT}/png/1024.png"] = image("tile", 1024)
    return files


def pixels(data):
    """A file with its PNG streams inflated: zlib builds compress differently."""
    if data[:8] == b"\x89PNG\r\n\x1a\n":
        head, stream, at = b"", b"", 8
        while at < len(data):
            length = struct.unpack(">I", data[at : at + 4])[0]
            tag, body = data[at + 4 : at + 8], data[at + 8 : at + 8 + length]
            if tag == b"IDAT":
                stream += body
            else:
                head += tag + body
            at += 12 + length
        return head + zlib.decompress(stream)
    if data[:4] == b"icns":
        out, at = b"", 8
        while at < len(data):
            length = struct.unpack(">I", data[at + 4 : at + 8])[0]
            out += data[at : at + 4] + pixels(data[at + 8 : at + length])
            at += length
        return out
    if data[:4] == b"\0\0\1\0":
        out = b""
        for n in range(struct.unpack("<H", data[4:6])[0]):
            entry = data[6 + 16 * n : 22 + 16 * n]
            length, offset = struct.unpack("<II", entry[8:])
            out += entry[:8] + pixels(data[offset : offset + length])
        return out
    return data.replace(b"\r\n", b"\n")


def stale(files):
    """The generated paths whose committed content differs."""
    return [
        name
        for name, data in files.items()
        if not (ROOT / name).is_file() or pixels((ROOT / name).read_bytes()) != pixels(data)
    ]


def main(argv):
    files = build()
    if argv == ["--check"]:
        bad = stale(files)
        for name in bad:
            print(f"app_icons: {name} differs; run scripts/app_icons.py", file=sys.stderr)
        return 1 if bad else 0
    if argv:
        print(__doc__, file=sys.stderr)
        return 2
    for name, data in files.items():
        path = ROOT / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
