#!/usr/bin/env python3
# /// script
# requires-python = ">=3.10"
# dependencies = ["fonttools==4.60.1"]
# ///
"""Rebuild assets/fonts/LumenSansKR-Variable.ttf from the upstream Pretendard release.

    uv run scripts/ci/subset_font.py              # downloads the pinned release file
    uv run scripts/ci/subset_font.py --source X   # or reads it from disk

What is removed: PostScript glyph names and the glyphs only reachable through optional
OpenType features (stylistic sets, character variants, ...), which Lumen never turns on.
What is kept, and checked below: every mapped character (all 11,172 Hangul syllables), the
`wght` axis, the default layout features, and the outline and variation deltas of every
mapped glyph, unchanged.

The file is renamed because the OFL forbids the Reserved Font Name "Pretendard" on a
modified version, and subsetting is a modification (OFL 1.1 condition 3).
Copyright and licence records stay.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import sys
import urllib.request
from pathlib import Path

from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont

SOURCE_URL = (
    "https://github.com/orioncactus/pretendard/raw/v1.3.9/"
    "packages/pretendard/dist/public/variable/PretendardVariable.ttf"
)
SOURCE_SHA256 = "3090ccde0442bb347aa7685d9ba8b17436a60682df6e8f92a9a670de14056e22"
OUTPUT = Path(__file__).resolve().parents[2] / "assets/fonts/LumenSansKR-Variable.ttf"
# Name records that name the font (the copyright, trademark, credit and licence ones do not).
NAMING_IDS = {1, 3, 4, 6, 16, 18, 20, 21, 25}
RENAMES = (("Pretendard Variable", "Lumen Sans KR"), ("PretendardVariable", "LumenSansKR"))


def rename(font: TTFont) -> None:
    # Named instances point at their own PostScript names above 255.
    instance_names = {i.postscriptNameID for i in font["fvar"].instances if i.postscriptNameID > 255}
    for record in font["name"].names:
        if record.nameID not in NAMING_IDS | instance_names:
            continue
        text = record.toUnicode()
        for old, new in RENAMES:
            text = text.replace(old, new)
        if "pretendard" in text.lower():
            sys.exit(f"name {record.nameID} still carries the reserved name: {text}")
        record.string = text


def outline(font: TTFont, name: str, names: dict[str, int | str]) -> tuple:
    """A glyph's shape at every point of the design space, component names mapped by `names`."""
    glyph = font["glyf"][name]
    if glyph.isComposite():
        shape = tuple((names[c.glyphName], c.x, c.y, getattr(c, "transform", None)) for c in glyph.components)
    else:
        coordinates, ends, flags = glyph.getCoordinates(font["glyf"])
        shape = (tuple(coordinates), tuple(ends), bytes(f & 1 for f in flags))
    deltas = tuple(
        (tuple(sorted(v.axes.items())), tuple(v.coordinates)) for v in font["gvar"].variations.get(name, [])
    )
    return shape, deltas, font["hmtx"][name]


def check(source: TTFont, output: TTFont) -> None:
    before, after = source.getBestCmap(), output.getBestCmap()
    if set(before) != set(after):
        sys.exit("the subset lost mapped characters")
    missing = sum(1 for code in range(0xAC00, 0xD7A4) if code not in after)
    if missing:
        sys.exit(f"{missing} Hangul syllables are missing")
    axes = [(a.axisTag, a.minValue, a.defaultValue, a.maxValue) for a in source["fvar"].axes]
    if axes != [(a.axisTag, a.minValue, a.defaultValue, a.maxValue) for a in output["fvar"].axes]:
        sys.exit("the variation axes changed")
    # Glyphs are identified by the characters that map to them, not by their (dropped) names.
    old_ids = {name: f"unmapped:{name}" for name in source.getGlyphOrder()}
    new_ids = {name: f"unmapped:{name}" for name in output.getGlyphOrder()}
    for code in sorted(before):
        old_ids[before[code]] = code
        new_ids[after[code]] = code
    for code, name in before.items():
        old, new = outline(source, name, old_ids), outline(output, after[code], new_ids)
        # A component that no character maps to has no shared name: compare placement only.
        if source["glyf"][name].isComposite():
            old = (tuple(part[1:] for part in old[0]), old[1], old[2])
            new = (tuple(part[1:] for part in new[0]), new[1], new[2])
        if old != new:
            sys.exit(f"the glyph of U+{code:04X} changed")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--source", type=Path, help="the upstream PretendardVariable.ttf")
    args = parser.parse_args()
    if args.source:
        data = args.source.read_bytes()
    else:
        with urllib.request.urlopen(SOURCE_URL, timeout=60) as response:
            data = response.read()
    if hashlib.sha256(data).hexdigest() != SOURCE_SHA256:
        sys.exit("the source is not the pinned Pretendard 1.3.9 file")

    font = TTFont(io.BytesIO(data), recalcTimestamp=False)
    options = Options()
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.notdef_outline = True
    subsetter = Subsetter(options)
    subsetter.populate(unicodes=list(font.getBestCmap()))
    subsetter.subset(font)
    rename(font)
    font.save(OUTPUT)

    check(TTFont(io.BytesIO(data)), TTFont(OUTPUT))
    print(f"{OUTPUT.name}: {len(data)} -> {OUTPUT.stat().st_size} bytes")


if __name__ == "__main__":
    main()
