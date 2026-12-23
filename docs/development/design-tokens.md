# Design tokens

The app draws from one token set, so every surface matches in dark and light appearance. Use a token or a shared widget, never a raw colour or number.

## Where things live

| What | File |
| --- | --- |
| Colours, radii, type, spacing | `apps/lumen/src/theme_tokens.rs` |
| Accessors, icon sizes, layout constants | `apps/lumen/src/view/theme.rs` |
| Shared widgets | `apps/lumen/src/view/widgets/` |
| Icons | `apps/lumen/src/icons.rs`, `assets/icons/` |
| Motion | `crates/ui/src/runtime/animate_spec.rs` |

Custom themes (`themes/*.json`) override colours by token name. See [Themes](../guide/themes.md).

## Core colours

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| `background` | `#0a0a0a` | `#ffffff` | Canvas |
| `foreground` | `#f0f0f0` | `#0a0a0a` | Text and icons |
| `card` | `#171717` | `#ffffff` | Raised surfaces and popovers |
| `muted_foreground` | `#acacac` | `#696969` | Secondary text |
| `primary` | `#e5e5e5` | `#171717` | Primary buttons |
| `secondary` | `#262626` | `#f5f5f5` | Secondary fills |
| `destructive` | `#ff6568` | `#dc0013` | Delete and error |
| `success` | `#86efac` | `#147638` | Completed |
| `ring` | `#737373` | `#a1a1a1` | Focus ring |
| `editor_surface` | `#1e1e1e` | `#ffffff` | Editor background |

When the system asks for high contrast, a derived high-contrast set replaces the palette and custom themes (`theme_tokens_contrast.rs`).

## Scales

| Scale | Values |
| --- | --- |
| Radius | `XS` 4, `SM` 6, `MD` 8, `LG` 10, `XL` 14, `2XL` 18, `PILL` 999 |
| Font size | `3XS` 10, `TINY` 11, `CAPTION` 11.5, `SMALL` 12, `LABEL` 12.5, `BODY` 13, `MD` 14, `LG` 16, `XL` 18, `2XL` 22 |
| Spacing | 4px steps, with 2px and 6px half steps for dense chrome |
| Duration | fast 100 ms, base 150 ms, medium 200 ms, slow 300 ms |

## Rules

- Build controls from `view/widgets`: buttons, pressable rows, menus, key caps, chips, and empty, loading and error states.
- Focus rings show for keyboard focus only.
- Respect Reduce Motion: transitions land at once and loops stop.
- Settled scenes must be deterministic, so headless frames never depend on animation time.

## Guard

`apps/lumen/src/view/tests/token_guard.rs` counts raw colours, radii, font and icon sizes and duplicated widgets. The counts in `token_ratchet.txt` may only fall. Mark a justified exception with `// token-ignore: <reason>`. After a cleanup, lower the baseline:

```sh
UPDATE_TOKEN_RATCHET=1 cargo test -p lumen token_guard
```

`scripts/ci/ui_guards.sh` runs the guard in strict mode.
