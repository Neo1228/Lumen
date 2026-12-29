# Design tokens

The app draws from one token set, so every surface matches in dark and light appearance. Use a token or a shared widget, never a raw colour or number.

## Where things live

| What | File |
| --- | --- |
| Colours, radii | `apps/lumen/src/theme_tokens.rs` |
| Spacing, control heights, elevation, materials, state colours | `apps/lumen/src/theme_tokens_scale.rs` |
| Accessors, type roles, icon sizes, layout constants | `apps/lumen/src/view/theme.rs` |
| Shared widgets and enter/exit motion | `apps/lumen/src/view/widgets/` |
| Durations, easing curves, named transitions | `crates/ui/src/runtime/animate_spec.rs` |
| Icons | `apps/lumen/src/icons.rs`, `assets/icons/` |

Custom themes (`themes/*.json`) override colours by token name. See [Themes](../guide/themes.md).

## Core colours

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| `background` | `#0a0a0a` | `#ffffff` | Canvas |
| `foreground` | `#f0f0f0` | `#0a0a0a` | Text and icons |
| `card` | `#171717` | `#ffffff` | Raised surfaces and popovers |
| `muted_foreground` | `#acacac` | `#636363` | Secondary text |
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
| Spacing (`SPACE_*`) | `2XS` 2, `XS` 4, `SM` 6, `MD` 8, `LG` 10, `XL` 12, `2XL` 16, `3XL` 20, `4XL` 24 |
| Section rhythm | `SECTION_GAP` 24, `GROUP_GAP` 12, `ITEM_GAP` 8 |
| Control height (`CONTROL_*`) | `XS` 20, `SM` 24, `MD` 28, `LG` 32, `XL` 36 |
| List row | `ROW_H` 28 (compact 24), with a detail line 44 (38) |
| Radius | `XS` 4, `SM` 6, `MD` 8, `LG` 10, `XL` 14, `2XL` 18, `PILL` 999 |
| Font size | `3XS` 10, `TINY` 11, `CAPTION` 11.5, `SMALL` 12, `LABEL` 12.5, `BODY` 13, `MD` 14, `LG` 16, `XL` 18, `2XL` 22 |
| Type role (`TextRole`) | `PageTitle`, `SectionTitle`, `GroupTitle`, `Body`, `Label`, `Caption` |
| Elevation | `Card`, `Raised`, `Popover`, `Floating`, `Dialog` |
| Material | scrims `ModalScrim`, `SheetScrim`, `MenuScrim`; opaque `Popover`, `Sheet` |
| Duration | fast 100 ms, base 150 ms, medium 200 ms, slow 300 ms |

States: `state_hover()`, `state_selected()`, `disabled(color)` (half opacity) and `focus_ring()` (opaque under high contrast). The runtime paints the press tint itself.

## Widgets and patterns

| Need | Use |
| --- | --- |
| Action | `controls::Button` (sizes, busy, disabled, danger, selected), `IconButtonSpec`, `DialogButton` |
| Destructive action | Reversible or one item: `controls::ConfirmButton` (press twice). Data loss: a dialog with a `Danger` button. |
| List row | `list_row::ListRow` (icon, detail, trailing actions, selected, disabled, destructive) |
| Status label, filter toggle | `chip::Chip` (`ChipTone::Tint`, `Chip::filter`) |
| Labelled field | `forms::Field` (hint or error); `input_frame` for the focus ring |
| Rename in place | `inline_edit::InlineEdit`: Enter commits, Escape cancels |
| Nothing to show | Pane: `empty_state`. Inside a list or narrow panel: `inline_empty`. |
| Loading | Pane: `loading_pane`. Line: `loading_row`. Button: `busy`. |
| Error | Field: `Field::error`. Block: `surfaces::Banner` (with `action` for retry), `error_box`. Transient: toast. |
| Popover | `popover_surface`, or `popover_surface_on` with the side it opens on |

## Motion and material

- Enter and exit helpers live in `widgets/enter.rs`: `popover`, `dialog`, `drawer`, `panel`, `toast`, `list_insert`, `state_swap`. A removed list row leaves at once. Key `list_insert` rows only where the list is not virtualised.
- Reduce Motion settles every transition. The first frame is settled, so headless scenes are deterministic.
- The renderer blurs the window backdrop only, so popovers and sheets stay opaque. The translucent window chrome turns solid for high contrast, Reduce effects and Reduce Transparency.

## Rules

- Build controls from `view/widgets`, not from private copies.
- Focus rings show for keyboard focus only.

## Guard

`apps/lumen/src/view/tests/token_guard.rs` counts raw colours, radii, font and icon sizes, spacing, motion and shadow literals and private widget copies. The counts in `token_ratchet.txt` may only fall. Mark a justified exception with `// token-ignore: <reason>`. After a cleanup, lower the baseline:

```sh
UPDATE_TOKEN_RATCHET=1 cargo test -p lumen token_guard
```

`scripts/ci/ui_guards.sh` runs the guard in strict mode.
