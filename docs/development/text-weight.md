# Text weight

Glyph coverage is blended over sRGB bytes, which draws light strokes on dark thinner than the
same strokes dark on light. The glyph shader (`vendor/glyphon/src/shader.wgsl`) corrects a
coverage `a` to `a(k+1)/(ak+1)`, with `k = C * (0.25 + 0.75 * b)` and `b` the brightness of the
text colour (0 to 1). `C` is `TEXT_CONTRAST` in `crates/render/src/renderer/new.rs`.

## macOS: 3.0, fitted to CoreText

`scripts/perf/text_weight_coretext.swift` draws the probe paragraphs with CoreText into
offscreen bitmaps. It is not a capture of another application's window. `C` was chosen so that
the coverage of Lumen's paragraphs is close to CoreText's at 11 to 14 px, 1x and 2x.

## Other systems: 0.75, derived

Nothing was measured on Windows or Linux, and no monitor of either was looked at. Linux has no
text stack of its own to fit here; it takes the Windows value.

The value comes from a calculation: DirectWrite's grayscale formula at its defaults (gamma 1.8,
enhanced contrast 1.0; `dwrite.hlsl` of Windows Terminal at 1283c0f) is applied to the coverage
of Lumen's own glyphs, and the `k` is searched that gives the same summed coverage:

| theme | `b` | `k` | `C = k / (0.25 + 0.75 b)` |
| --- | --- | --- | --- |
| dark (light text) | 0.855 | 0.74 | 0.83 |
| light (dark text) | 0.180 | 0.18 | 0.47 |

One constant cannot give both. 0.75 lies between them, nearer the dark theme, where thin strokes
are the complaint: over the eight paragraphs of each theme the dark coverage is then 0.6% to 1.5%
below the formula, and the light one 1.4% to 3.2% above it.

To repeat: set `TEXT_CONTRAST` to `0.0`, then

```sh
LUMEN_TEXT_PROBE=DIR cargo test -p lumen-render --lib text_weight -- --ignored
python3 scripts/perf/text_weight.py fit DIR
```

## Check

`light_text_is_thickened_more_than_dark_text` fails when both themes cover the same again. On
a machine with `LUMEN_REQUIRE_GPU=1` (the Linux test jobs) it also fails without a GPU adapter.
