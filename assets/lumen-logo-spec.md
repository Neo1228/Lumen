# Lumen logo spec

Original mark for Lumen. No third-party logo references.

## Concept

**Refraction L.** A white vertical light column falls, hits an elbow, and refracts into a horizontal cyan beam. A detached cyan tile past the beam is the escaping photon. The L is the initial; the split is the focused beam. Geometry stays readable down to 24 px and survives as a 512 px app icon.

## Files

| File | Size | Use |
| --- | --- | --- |
| `assets/lumen-mark.svg` | 64×64 viewBox | Master mark. Use in UI, docs, README. |
| `assets/lumen-mark-256.png` | 256×256 RGBA | Large UI, store listings. |
| `assets/lumen-mark-64.png` | 64×64 RGBA | Small UI, favicons. |
| `assets/lumen-app-icon.svg` | 512×512 viewBox | Padded app icon source. |
| `assets/lumen-app-icon-512.png` / `-1024.png` | 512 / 1024 RGBA | OS app icon export. |

Preview:

```sh
rsvg-convert -w 512 -h 512 assets/lumen-mark.svg | open -a Preview -f -
open assets/lumen-app-icon-512.png
```

## Geometry (64 unit grid)

All shapes are solid rounded rects except the glow and specular ellipse. No strokes on the motif.

| Layer | Shape | x | y | w | h | rx | Fill |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Base | rounded rect | 0 | 0 | 64 | 64 | 15.5 | `base` gradient vertical: `#251A52` @0, `#161030` @55%, `#0C091C` @100% |
| Depth | rounded rect | 0 | 0 | 64 | 64 | 15.5 | `shade` vertical: `#000000` α0 @0 → `#05030D` α0.55 @1 |
| Glow | circle | cx 27 | cy 38 | r 25 | — | — | radial `#59DBFF` α0.30 → `#3F8CFF` α0.10 @55% → α0 |
| Vertical beam | rounded rect | 13 | 17 | 9 | 30 | 4.5 | `beamV` vertical: `#FFFFFF` → `#DDF7FF` |
| Horizontal beam | rounded rect | 13 | 38 | 26 | 9 | 4.5 | `beamH` horizontal: `#FFFFFF` @0 → `#9DEBFF` @50% → `#46CFFF` @100% |
| Photon spark | rounded rect rotated 45° about (46.45, 42.25) | 43.15 | 38.95 | 6.6 | 6.6 | 1.5 | `spark` diagonal: `#C9F6FF` → `#2FC2F5` |
| Top rim | rounded rect stroke | 0.75 | 0.75 | 62.5 | 62.5 | 14.9 | `rim` vertical stroke w 1.5: `#FFFFFF` α0.42 → `#B9AEFF` α0.10 → `#8F82E8` α0.14 → α0.05 |
| Specular | ellipse | cx 32 | cy 5.2 | rx 14 | ry 1.1 | — | `#FFFFFF` α0.11 |

### Key facts

- Base corner radius: 15.5 / 64 = 24.2% (squircle feel, plain rounded rect).
- Beam stroke width: 9 / 64 = 14.1%. Safe at 24 px (≈3.4 px).
- Elbow overlap: 9×9 at (13, 38). Draw vertical first, horizontal second. `beamH` starts white, so the elbow reads as a smooth white→cyan transition with no seam.
- Spark: bbox x 41.78–51.12, y 37.58–46.92. Gap to beam end (x 39) = 2.78 units.
- Safe area: 12 unit margin. Content bbox x 13–51.12, y 17–47. Optical center x 32.05, y 32.
- Clear space: 12 units (0.19 × mark width) on all sides. Minimum size: 20 px; below 24 px drop nothing — shapes hold.

### App icon

`lumen-app-icon.svg` wraps the full mark group in `translate(40 40) scale(6.75)`: mark square 432×432, centered in 512×512, 40 px (7.8%) transparent padding. Base radius 104.6 px. No extra plates or shadows.

### Small-size fallback (≤20 px)

Skip glow, rim, and specular ellipse. Keep base, both beams, spark.

## Color tokens

| Token | Hex |
| --- | --- |
| `lumen-violet-900` | `#0C091C` |
| `lumen-violet-800` | `#161030` |
| `lumen-violet-700` | `#251A52` |
| `lumen-beam-white` | `#FFFFFF` |
| `lumen-beam-ice` | `#DDF7FF` |
| `lumen-beam-cyan` | `#9DEBFF` |
| `lumen-beam-cyan-strong` | `#46CFFF` |
| `lumen-spark` | `#2FC2F5` |
| `lumen-spark-light` | `#C9F6FF` |
| `lumen-spark-soft` | `#7FE3FF` |

## Lumen primitives composition (30×30, rounded rects only)

Lumen has `RectPrimitive { rect, radius, fill, border_width, border_color, clip }` and no SVG renderer. This reproduces the mark in a 30×30 box with solid rounded rects only. Scale `k = size / 30`. Draw in order. Spark is an upright rounded square, not a rotated tile; gradients collapse to solid fills.

| # | Element | x | y | w | h | r | Fill | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | Base | 0 | 0 | 30 | 30 | 7.27 | `#181143` | clip to this |
| 2 | Vertical beam | 6.09 | 7.97 | 4.22 | 14.06 | 2.11 | `#F2FCFF` | draw before horizontal |
| 3 | Horizontal beam | 6.09 | 17.81 | 12.19 | 4.22 | 2.11 | `#5FD9FF` | beam end x 18.28 |
| 4 | Elbow core | 6.09 | 17.81 | 4.22 | 4.22 | 2.11 | `#E2F9FF` | smooths white→cyan join |
| 5 | Spark | 20.23 | 18.26 | 3.09 | 3.09 | 0.70 | `#7FE3FF` | upright square; gap 1.95 |
| 6 | Rim (optional) | 0.35 | 0.35 | 29.30 | 29.30 | 7.0 | transparent | `border_width 0.7`, `border_color` white α0.22, `clip` = base |
| 7 | Specular (optional) | 8.44 | 1.25 | 13.13 | 0.90 | 0.45 | white α0.14 | top hairline |
| 8 | Glow (optional) | 5.86 | 11.01 | 13.60 | 13.60 | 6.80 | `#59DBFF` α0.10 | circle via r = w/2, behind beams |

Reference values in 30-space: base r 7.27 (24.2%), beam stroke 4.22, glide gap 1.95, spark 3.09. For a 24 px mark, multiply every value by 0.8; for 28 px, by 0.933.
