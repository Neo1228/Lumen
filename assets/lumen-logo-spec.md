# Lumen logo

One mark: four rounded petals around a four-point spark. Source of truth: `assets/lumen-logo.svg`
(240×240, single `currentColor` shape, so the app can tint it).

The mark stands alone on a transparent background: no tile and no padding. It is `#303030` on
light backgrounds and `#E6E6E6` (or the theme's foreground) on dark ones.

| File | Size | Use |
| --- | --- | --- |
| `assets/lumen-logo.svg` | 240 viewBox | Master shapes. In-app home screen. |
| `assets/lumen-mark.svg`, `-dark.svg` | 64 px | Docs, on light and dark backgrounds. |
| `assets/lumen-mark-64.png`, `-256.png` | 64 / 256 RGBA | README, small and large UI. |
| `assets/lumen-app-icon.svg` | 512 viewBox | App icon source. |
| `assets/lumen-app-icon-512.png`, `-1024.png` | 512 / 1024 RGBA | macOS and Linux packaging. |
| `assets/lumen.ico` | 16–256 | Windows executable icon. |
| `crates/lumen-companion/assets/icon*.{svg,png}` | 192 / 512 | Companion web app (PNGs are full-bleed for maskable icons). |

Regenerate the PNGs with `rsvg-convert -w N -h N <source>.svg -o <out>.png`.
