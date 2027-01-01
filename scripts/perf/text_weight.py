#!/usr/bin/env python3
"""Measure how heavy text looks in the dark and the light theme, and enlarge it.

    LUMEN_TEXT_PROBE=DIR cargo test -p lumen-render --lib text_weight -- --ignored
    python3 scripts/perf/text_weight.py measure DIR
    python3 scripts/perf/text_weight.py picture OUT.png DIR [DIR ...]
    python3 scripts/perf/text_weight.py fit DIR

`fit` derives the constant of the platforms without a reference (see
`docs/development/text-weight.md`); DIR must be rendered with `TEXT_CONTRAST` set to 0.

`coverage` is how far a pixel is from the background towards the text colour in the values
written to the screen; `light` is the same share in linear light, what a display emits.
Each is summed along the row through the lower-case stems of the first line, and over each
line. `dark/light` near 1 means the two themes look equally heavy.
"""
import struct
import sys
import zlib
from pathlib import Path

LINES = 4
STEM_LINE, LATIN_LINE, KOREAN_LINE = 0, 1, 2


def linear(value):
    c = value / 255
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


LINEAR = [linear(v) for v in range(256)]


def load(folder):
    folder = Path(folder)
    for row in (folder / "index.txt").read_text().split("\n"):
        if row:
            name, width, height, bg, fg = row.split()
            pixels = (folder / f"{name}.gray").read_bytes()
            yield name, int(width), int(height), int(bg), int(fg), pixels


def shares(bg, fg):
    coverage = [min(1.0, max(0.0, (v - bg) / (fg - bg))) for v in range(256)]
    light = [min(1.0, max(0.0, (LINEAR[v] - LINEAR[bg]) / (LINEAR[fg] - LINEAR[bg]))) for v in range(256)]
    return coverage, light


def weigh(width, height, bg, fg, pixels):
    """Per line: (coverage sum, light sum, inked pixels); and the stem row's two sums."""
    coverage, light = shares(bg, fg)
    band = height // LINES
    rows = [pixels[y * width : (y + 1) * width] for y in range(height)]
    lines = []
    for i in range(LINES):
        values = b"".join(rows[i * band : (i + 1) * band])
        inked = [v for v in values if coverage[v] > 0.02]
        lines.append((sum(coverage[v] for v in inked), sum(light[v] for v in inked), len(inked)))
    first = rows[STEM_LINE * band : (STEM_LINE + 1) * band]
    inked_rows = [y for y, row in enumerate(first) if any(coverage[v] > 0.25 for v in row)]
    # Two thirds of the way down the ink is inside the x-height, below the ascenders.
    stem = first[inked_rows[len(inked_rows) * 2 // 3]]
    return lines, (sum(coverage[v] for v in stem), sum(light[v] for v in stem))


def measure(folder):
    table = {}
    for name, width, height, bg, fg, pixels in load(folder):
        theme, size, scale = name.split("-")
        table[(int(scale), int(size), theme)] = weigh(width, height, bg, fg, pixels)
    print("scale size | stem row coverage dark light ratio | stem row light dark light ratio"
          " | paragraph light ratio | Korean/Latin light per inked px dark light")
    for scale, size in sorted({(s, p) for s, p, _ in table}):
        dark, light = table[(scale, size, "dark")], table[(scale, size, "light")]
        cells = [f"{scale}x {size}px"]
        for at in (0, 1):
            cells.append(f"{dark[1][at]:.2f} {light[1][at]:.2f} {dark[1][at] / light[1][at]:.3f}")
        cells.append(f"{sum(l[1] for l in dark[0]) / sum(l[1] for l in light[0]):.3f}")
        balance = []
        for lines, _ in (dark, light):
            per = [lines[i][1] / lines[i][2] for i in (KOREAN_LINE, LATIN_LINE)]
            balance.append(f"{per[0] / per[1]:.3f}")
        cells.append(" ".join(balance))
        print(" | ".join(cells))


# DirectWrite's gamma ratios for gamma 1.8 (Windows Terminal, `dwrite.cpp` and `dwrite.hlsl`).
GAMMA_18 = (0.148054421, -0.894594550, 1.47590804, -0.324668258)


def directwrite(coverage, brightness):
    """DirectWrite's grayscale coverage at its defaults: enhanced contrast 1.0, gamma 1.8."""
    k = min(1.0, max(0.0, 4 * (0.75 - brightness)))
    a = coverage * (k + 1) / (coverage * k + 1)
    g = GAMMA_18
    return a + a * (1 - a) * ((g[0] * brightness + g[1]) * a + (g[2] * brightness + g[3]))


def covered(image, curve):
    """Summed coverage of a raw image after `curve`, rounded to bytes as the target stores it."""
    _, _, bg, fg, pixels = image
    after = []
    for v in range(256):
        a = min(1.0, max(0.0, (v - bg) / (fg - bg)))
        stored = round(bg + (fg - bg) * curve(a))
        after.append((stored - bg) / (fg - bg))
    return sum(pixels.count(v) * after[v] for v in range(256) if after[v] > 0)


def fit(folder):
    """The `k` that gives DirectWrite's total coverage in each theme, and the `C` it means."""
    images = {name: rest for name, *rest in load(folder)}
    for theme in ("dark", "light"):
        names = [n for n in images if n.startswith(theme)]
        brightness = images[names[0]][3] / 255
        target = {n: covered(images[n], lambda a: directwrite(a, brightness)) for n in names}

        def error(k):
            curve = lambda a: a * (k + 1) / (a * k + 1)
            return sum((covered(images[n], curve) / target[n] - 1) ** 2 for n in names)

        k = min((step / 50 for step in range(101)), key=error)
        print(f"{theme}: text brightness {brightness:.3f}, k {k:.2f}, "
              f"C {k / (0.25 + 0.75 * brightness):.2f}, rms error {(error(k) / len(names)) ** 0.5:.4f}")


def png(path, width, height, grey):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    raw = b"".join(b"\x00" + grey[y * width : (y + 1) * width] for y in range(height))
    Path(path).write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def picture(out, folders, size="12", scale="1", zoom=8, crop=110):
    """One column per folder, dark above light: the stem line and the mixed line, enlarged."""
    columns = []
    for folder in folders:
        images = {name: rest for name, *rest in load(folder)}
        tiles = []
        for theme in ("dark", "light"):
            width, height, _, _, pixels = images[f"{theme}-{size}-{scale}"]
            band = height // LINES
            for line in (0, 3):
                for y in range(line * band, (line + 1) * band):
                    row = pixels[y * width : y * width + crop]
                    tiles.extend([bytes(v for v in row for _ in range(zoom))] * zoom)
        columns.append(tiles)
    gap = bytes([128]) * zoom
    rows = [gap.join(parts) for parts in zip(*columns)]
    png(out, len(rows[0]), len(rows), b"".join(rows))


if __name__ == "__main__":
    if sys.argv[1:2] == ["measure"]:
        measure(sys.argv[2])
    elif sys.argv[1:2] == ["fit"]:
        fit(sys.argv[2])
    elif sys.argv[1:2] == ["picture"]:
        picture(sys.argv[2], sys.argv[3:])
    else:
        sys.exit(__doc__)
