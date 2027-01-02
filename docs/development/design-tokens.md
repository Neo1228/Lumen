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

The method, every value and every contrast pair are in [Colour](../design/colour.md).

| Token | Use |
| --- | --- |
| `surface`, `surface_raised`, `surface_side`, `surface_frame` | Canvas; cards, popovers and dialogs; side panels; the frame around the work |
| `fill`, `selected`, `hover`, `wash` | Quiet solid fill; selected row; tint under the pointer; tint of a field or pill |
| `text`, `text_body`, `text_muted`, `text_subtle` | Text and icons, running text, secondary and faint text |
| `border`, `border_raised`, `border_strong` | Separators; popover and outline button edges; field, checkbox and off switch edges (3:1) |
| `ring`, `accent`, `on_accent` | Focus ring; primary action and the ink on it |
| `danger`, `on_danger`, `success`, `warning`, `info`, `important` | States |
| `diff_added`, `diff_removed`, `code_*` | Diff washes and syntax colours |

When the system asks for high contrast, a derived high-contrast set replaces the palette and custom themes (`theme_tokens_contrast.rs`).

## Scales

Sizes come from `crates/ui/src/scale.rs`; `docs/design/scale.md` has the sources, the guard and its exceptions.

| Scale | Values |
| --- | --- |
| Spacing (`SPACE_*`) | `2XS` 2, `XS` 4, `SM` 6, `MD` 8, `LG` 12, `XL` 16, `2XL` 20, `3XL` 24, `4XL` 32; `HAIRLINE` 1 |
| Control height | `CONTROL_INNER` 20 (only inside a control), `CONTROL_COMPACT` 24, `CONTROL` 28, `CONTROL_LARGE` 32 |
| List row | `ROW_H` 28 (24 and 32 where the list says so), with a detail line `ROW_DETAIL_H` 44 |
| Radius | `XS` 4, `SM` 6, `MD` 8, `LG` 12, `PILL` 999 |
| Font size | `CAPTION` 11, `SMALL` 12, `BODY` 13, `EMPHASIS` 14, `TITLE` 18, `DISPLAY` 24 |
| Type role (`TextRole`) | `GroupTitle`, `Label`, `Caption` |
| Elevation | `Card`, `Raised`, `Popover`, `Floating`, `Dialog` |
| Material | scrims `ModalScrim`, `SheetScrim`, `MenuScrim`; opaque `Popover`, `Sheet` |
| Duration | fast 100 ms, base 150 ms, medium 200 ms, slow 300 ms |

States: `state_hover()`, `state_selected()`, `disabled(color)` (half opacity) and `focus_ring()` (opaque under high contrast). The runtime paints the press tint itself.

## Widgets and patterns

| Need | Use |
| --- | --- |
| Action | `controls::Button` (sizes, busy, disabled, danger), `IconButtonSpec`, `DialogButton` |
| Destructive action | Reversible or one item: `controls::ConfirmButton` (press twice). Data loss: a dialog with a `Danger` button. |
| List row | `list_row::ListRow` (icon, detail, selected, spoken label) |
| Status label, filter toggle | `chip::Chip` (`ChipTone::Tint`, icon, `Chip::filter`) |
| Labelled field | `forms::Field`; `input_frame` for the focus ring |
| Rename in place | `inline_edit::InlineEdit`: Enter commits, Escape cancels |
| Nothing to show | Pane: `empty_state`. Inside a list or narrow panel: `inline_empty`. |
| Loading | Pane: `loading_pane`. Line: `loading_row`. Button: `busy`. |
| Error | Block: `surfaces::Banner` (with `action` for retry), `error_box`. Transient: toast. |
| Popover | `popover_surface`, or `popover_surface_on` with the side it opens on |

## Motion and material

- Enter and exit helpers live in `widgets/enter.rs`: `popover`, `dialog`, `drawer`, `panel`, `toast`, `list_insert`, `state_swap`. A removed list row leaves at once. Key `list_insert` rows only where the list is not virtualised.
- Reduce Motion settles every transition. The first frame is settled, so headless scenes are deterministic.
- The renderer blurs the window backdrop only, so popovers and sheets stay opaque. The translucent window chrome turns solid for high contrast, Reduce effects and Reduce Transparency.

## Rules

- Build controls from `view/widgets`, not from private copies.
- Focus rings show for keyboard focus only.

## Guard

`apps/lumen/src/view/tests/token_guard.rs` counts raw colours, radii, font and icon sizes, spacing, motion and shadow literals and private widget copies. `token_sizes.rs` beside it checks the value of every size against the scale and has no baseline. The counts in `token_ratchet.txt` may only fall. Mark a justified exception with `// token-ignore: <reason>`. After a cleanup, lower the baseline:

```sh
UPDATE_TOKEN_RATCHET=1 cargo test -p lumen token_guard
```

`scripts/ci/ui_guards.sh` runs the guard in strict mode.
