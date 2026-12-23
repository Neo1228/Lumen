# Lumen logo

One mark: four rounded petals around a four-point spark. Source of truth: `assets/lumen-logo.svg`
(240×240, single `currentColor` shape, so the app can tint it).

The mark is dark (`#303030`) and always sits on a light tile (`#FAFAFA`) so it reads on dark and
light backgrounds.

| File | Size | Use |
| --- | --- | --- |
| `assets/lumen-logo.svg` | 240 viewBox | Master shapes. In-app home screen. |
| `assets/lumen-mark.svg` | 64 viewBox | Tiled mark for docs. |
| `assets/lumen-mark-64.png`, `-256.png` | 64 / 256 RGBA | README, small and large UI. |
| `assets/lumen-app-icon.svg` | 512 viewBox | Padded app icon source. |
| `assets/lumen-app-icon-512.png`, `-1024.png` | 512 / 1024 RGBA | macOS and Linux packaging. |
| `assets/lumen.ico` | 16–256 | Windows executable icon. |
| `crates/lumen-companion/assets/icon*.{svg,png}` | 192 / 512 | Companion web app (PNGs are full-bleed for maskable icons). |

Regenerate the PNGs with `rsvg-convert -w N -h N <source>.svg -o <out>.png`.
