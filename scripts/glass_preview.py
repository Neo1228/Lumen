#!/usr/bin/env python3
"""Composite a translucent-window snapshot over a synthetic wallpaper.

`lumen --scene glass --snap out.png` keeps the alpha of the translucent chrome. Viewers show that
alpha over white or a checkerboard, which says nothing about legibility. This script lays the PNG
over a bright, high-frequency wallpaper (blurred by a box filter, like the system blur) so the
worst case for contrast is visible.

Usage: scripts/glass_preview.py IN.png OUT.png [bright|dark]
Standard library only (8-bit RGBA, non-interlaced PNG, the format `lumen --snap` writes).
"""
import struct
import sys
import zlib


def read_png(path):
    data = open(path, "rb").read()
    assert data[:8] == b"\x89PNG\r\n\x1a\n", "not a PNG"
    pos, idat, width, height = 8, b"", 0, 0
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos : pos + 8])
        body = data[pos + 8 : pos + 8 + length]
        if kind == b"IHDR":
            width, height, depth, color, _, _, interlace = struct.unpack(">IIBBBBB", body)
            assert depth == 8 and color == 6 and interlace == 0, "expects 8-bit RGBA"
        elif kind == b"IDAT":
            idat += body
        pos += 12 + length
    raw = zlib.decompress(idat)
    stride = width * 4
    rows, prev = [], bytearray(stride)
    for y in range(height):
        base = y * (stride + 1)
        ftype, line = raw[base], bytearray(raw[base + 1 : base + 1 + stride])
        for i in range(stride):
            a = line[i - 4] if i >= 4 else 0
            b = prev[i]
            c = prev[i - 4] if i >= 4 else 0
            if ftype == 1:
                line[i] = (line[i] + a) & 255
            elif ftype == 2:
                line[i] = (line[i] + b) & 255
            elif ftype == 3:
                line[i] = (line[i] + ((a + b) >> 1)) & 255
            elif ftype == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                pred = a if pa <= pb and pa <= pc else (b if pb <= pc else c)
                line[i] = (line[i] + pred) & 255
        rows.append(line)
        prev = line
    return width, height, rows


def write_png(path, width, height, rows):
    raw = b"".join(b"\x00" + bytes(row) for row in rows)

    def chunk(kind, body):
        crc = zlib.crc32(kind + body) & 0xFFFFFFFF
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", crc)

    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(raw, 6))
    png += chunk(b"IEND", b"")
    open(path, "wb").write(png)


def wallpaper(width, height, bright):
    """Stripes and a gradient, box-blurred horizontally (a cheap stand-in for the system blur)."""
    rows = []
    for y in range(height):
        row = bytearray()
        for x in range(width):
            stripe = 255 if ((x // 40 + y // 40) % 2 == 0) else (200 if bright else 40)
            lift = 255 if bright else 0
            r = (stripe + lift) // 2 if bright else stripe // 2
            g = (stripe * 3 + (x * 255 // max(width, 1))) // 4 if bright else stripe // 3
            b = (stripe + (y * 255 // max(height, 1))) // 2 if bright else stripe // 2 + 20
            row += bytes((min(r, 255), min(g, 255), min(b, 255), 255))
        rows.append(row)
    return rows


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    src, dst = sys.argv[1], sys.argv[2]
    bright = (sys.argv[3] if len(sys.argv) > 3 else "bright") == "bright"
    width, height, rows = read_png(src)
    back = wallpaper(width, height, bright)
    out = []
    for y in range(height):
        line = bytearray(width * 4)
        for x in range(width):
            i = x * 4
            a = rows[y][i + 3] / 255.0
            for c in range(3):
                line[i + c] = round(rows[y][i + c] * a + back[y][i + c] * (1.0 - a))
            line[i + 3] = 255
        out.append(line)
    write_png(dst, width, height, out)


if __name__ == "__main__":
    main()
