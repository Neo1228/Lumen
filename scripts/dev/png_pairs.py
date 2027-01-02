#!/usr/bin/env python3
"""Put two folders of pictures side by side, one picture for each name both hold.

  png_pairs.py BEFORE AFTER OUT

Reads and writes 8-bit RGB or RGBA PNG without interlacing, which is what `lumen --snap`
writes, with the standard library only.
"""

import struct
import sys
import zlib
from pathlib import Path

GAP = 16
MARK = bytes((255, 0, 200, 255))
MAGIC = b"\x89PNG\r\n\x1a\n"


def unfilter(raw, width, channels):
    """The rows of a decompressed image stream, each without its filter."""
    stride = width * channels
    before = bytearray(stride)
    for start in range(0, len(raw), stride + 1):
        kind, row = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
        if kind == 1:
            for i in range(channels, stride):
                row[i] = (row[i] + row[i - channels]) & 255
        elif kind == 2:
            row = bytearray((a + b) & 255 for a, b in zip(row, before))
        elif kind == 3:
            for i in range(stride):
                left = row[i - channels] if i >= channels else 0
                row[i] = (row[i] + (left + before[i]) // 2) & 255
        elif kind == 4:
            for i in range(stride):
                a = row[i - channels] if i >= channels else 0
                b = before[i]
                c = before[i - channels] if i >= channels else 0
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                row[i] = (row[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        before = row
        yield row


def read(path):
    """(width, height, RGBA rows) of a PNG file."""
    data = path.read_bytes()
    if not data.startswith(MAGIC):
        raise ValueError(f"{path}: not a PNG")
    at, stream = len(MAGIC), b""
    while at < len(data):
        length, kind = struct.unpack(">I4s", data[at : at + 8])
        body = data[at + 8 : at + 8 + length]
        if kind == b"IHDR":
            width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            stream += body
        at += 12 + length
    if depth != 8 or colour not in (2, 6) or interlace:
        raise ValueError(f"{path}: only 8-bit RGB or RGBA without interlacing")
    channels = 4 if colour == 6 else 3
    rows = list(unfilter(zlib.decompress(stream), width, channels))
    if channels == 3:
        rows = [b"".join(row[i : i + 3] + b"\xff" for i in range(0, len(row), 3)) for row in rows]
    return width, height, rows


def write(path, width, rows):
    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    header = struct.pack(">IIBBBBB", width, len(rows), 8, 6, 0, 0, 0)
    stream = zlib.compress(b"".join(b"\x00" + bytes(row) for row in rows), 6)
    path.write_bytes(MAGIC + chunk(b"IHDR", header) + chunk(b"IDAT", stream) + chunk(b"IEND", b""))


def join(before, after):
    """(width, rows) with `before` left of `after`; the shorter one is filled with the mark."""
    (lw, lh, left), (rw, rh, right) = before, after
    rows = []
    for y in range(max(lh, rh)):
        a = bytes(left[y]) if y < lh else MARK * lw
        b = bytes(right[y]) if y < rh else MARK * rw
        rows.append(a + MARK * GAP + b)
    return lw + GAP + rw, rows


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    before, after, out = map(Path, sys.argv[1:])
    names = [{p.name for p in folder.glob("*.png")} for folder in (before, after)]
    for name in sorted(names[0] ^ names[1]):
        print(f"only in {before if name in names[0] else after}: {name}", file=sys.stderr)
    if not names[0] & names[1]:
        sys.exit("no name is in both folders")
    out.mkdir(parents=True, exist_ok=True)
    for name in sorted(names[0] & names[1]):
        write(out / name, *join(read(before / name), read(after / name)))
        print(f"wrote {out / name}")


if __name__ == "__main__":
    main()
