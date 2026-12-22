# Design tokens

Lumen's native UI draws from one token set so that the shell, chat, editor chrome, overlays and
shared widgets stay consistent in dark and light appearance.

| Layer | File | Responsibility |
| --- | --- | --- |
| Colour and radius tokens | `apps/lumen/src/theme_tokens.rs` | Dark/light palettes, derived mixes, custom-theme overrides, radius steps |
| View wrappers and geometry | `apps/lumen/src/view/theme.rs` | Named accessors, type scale, icon sizes, line heights, alpha steps, layout constants |
| Shared widgets | `apps/lumen/src/view/widgets/**` | Buttons, segmented controls, switches, scrollbar thumbs, overlays, row labels |
| Icons | `apps/lumen/src/icons.rs`, `assets/icons/` | Icon registry and SVG assets |
| Runtime overlays | `crates/ui/src/theme.rs` | Focus rings, hover/press tints and scrollbar thumb colours painted by the runtime |

Custom colour themes (`themes/*.json`) replace token keys by their CSS-style name with `-` changed
to `_` (`--primary-foreground` becomes `primary_foreground`). Every key in the tables below can be
overridden in a custom theme.

## Colour palette

### Surfaces and structure

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| `background` | `#0a0a0a` | `#ffffff` | App canvas, settings panes, pane cards |
| `foreground` | `#f0f0f0` | `#0a0a0a` | Primary text and icon ink |
| `card` | `#171717` | `#ffffff` | Raised cards |
| `popover`, `popover_foreground` | `#171717`, `#f0f0f0` | `#ffffff`, `#0a0a0a` | Menus and popovers |
| `panel_surface` | `#1f1f23` | `#ffffff` | Rich panels and inline cards |
| `panel_border` | `rgba(255,255,255,0.22)` | `rgba(0,0,0,0.22)` | Panel outlines |
| `floating_border` | `rgba(255,255,255,0.14)` | `rgba(0,0,0,0.14)` | Dialog and floating outlines |
| `menu_border` | `rgba(255,255,255,0.09)` | `rgba(0,0,0,0.07)` | Menu and popover outlines |
| `menu_separator` | `rgba(255,255,255,0.10)` | `rgba(0,0,0,0.07)` | Lines between menu groups |
| `dialog_surface` | `rgba(23,23,23,0.96)` | `rgba(255,255,255,0.96)` | Centred dialog fill |
| `editor_surface` | `#1e1e1e` | `#ffffff` | Editor and code viewer background |
| `shell_frame` | `#2a2a2a` | `#f5f5f5` | Shell frame behind pane cards |
| `border` | `rgba(255,255,255,0.07)` | `#e5e5e5` | Hairline dividers |
| `input` | `rgba(255,255,255,0.15)` | `#e5e5e5` | Control outlines |
| `split_divider`, `split_divider_hover` | `#71717a`, `#a1a1aa` | `#868690`, `#71717a` | Pane seams (3:1 against the pane surface) |
| `ring` | `#737373` | `#a1a1a1` | Focus ring ink |

### Interactive and semantic colours

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| `primary`, `primary_foreground` | `#e5e5e5`, `#171717` | `#171717`, `#fafafa` | Default filled button, checked switch track |
| `secondary`, `secondary_foreground` | `#262626`, `#f0f0f0` | `#f5f5f5`, `#171717` | Secondary fills |
| `accent`, `accent_foreground` | `#404040`, `#f0f0f0` | `#f5f5f5`, `#171717` | Hover and selected row fills, segmented active option |
| `muted_foreground` | `#acacac` | `#696969` | Secondary text, placeholder ink, muted icons |
| `destructive`, `destructive_foreground` | `#ff6568`, `#450a0a` | `#dc0013`, `#ffffff` | Errors, delete actions, destructive text |
| `success` | `#86efac` | `#147638` | Completed status |
| `warning_text` | `#eab308` | `#906406` | Warning and attention text |
| `callout_note` | `#4493f8` | `#0969da` | Links, note callouts, info status |
| `callout_important` | `#ab7df8` | `#8250df` | Important callouts |
| `sidebar`, `sidebar_foreground`, `sidebar_border` | `#171717`, `#f0f0f0`, `0.07` white | `#fafafa`, `#0a0a0a`, `#e5e5e5` | Inspector and right sidebar |
| `sidebar_accent` | `#262626` | `#f5f5f5` | Sidebar hover fill |
| `sidebar_ring` | `#525252` | `#a1a1a1` | Sidebar focus ring |
| `worktree_sidebar`, `worktree_sidebar_foreground` | `#2a2a2a`, `#f0f0f0` | `#f5f5f5`, `#0a0a0a` | Left sidebar |
| `worktree_sidebar_accent`, `worktree_sidebar_accent_foreground` | `#353535`, `#f0f0f0` | `#eaeaea`, `#171717` | Selected sidebar row |
| `worktree_sidebar_border` | `rgba(255,255,255,0.07)` | `#e5e5e5` | Sidebar edge |
| `worktree_sidebar_ring` | `#737373` | `#a1a1a1` | Sidebar focus ring |
| `worktree_sidebar_section_divider` | `rgba(255,255,255,0.14)` | `#d4d4d8` | Section seams |
| `tab_hover` | `rgba(240,240,240,0.06)` | `rgba(10,10,10,0.05)` | Inactive tab hover pill |
| `tab_inactive_foreground` | `#acacac` | `#696969` | Inactive tab label |
| `tab_active_foreground` | `#f0f0f0` | `#0a0a0a` | Active tab label |
| `tab_strip_divider` | `rgba(255,255,255,0.16)` | `#e5e5e5` | Short rule between inactive tabs |
| `explorer_selected`, `explorer_hover` | `color-mix(accent 70%/80%)` | `foreground 8%/10% over accent` | File tree rows |

The active tab pill mixes 20% foreground into the strip surface in dark mode and 14% in light mode
(`tab_active_over(base)`). Text on the pill uses `tab_active_foreground`.

### Chat and transcript

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| `chat_canvas` | `#151515` | `#ffffff` | Transcript canvas |
| `chat_sheet` | `#1c1c1c` | `#ffffff` | Sheet/subagent surface over the canvas |
| `chat_foreground` | `#d6d6d6` | `#272727` | Message body text |
| `chat_foreground_strong` | `#ececec` | `#0f0f0f` | Headings and strong emphasis |
| `chat_foreground_faint` | `#929292` | `#696969` | Metadata, timestamps, faint icons |
| `chat_hint` | `#696969` | `#939393` | Composer idle hint (3:1 floor) |
| `chat_selection` | `#284770` | `#b5d2f4` | Transcript selection highlight |
| `chat_user_surface`, `chat_user_border` | `#242424`, `6%` white | `#f5f5f5`, `7%` black | User message bubble |
| `chat_code_surface`, `chat_code_foreground`, `chat_code_border` | `#1d1d1d`, `#cfcfcf`, `7%` white | `#fafafa`, `#2f2f2f`, `7%` black | Code block |
| `chat_inline_code_surface`, `chat_inline_code_border` | `#222222`, `#323232` | `#f5f5f5`, `#e0e0e0` | Inline code chip; the border is flattened over the chip fill |
| `chat_composer_surface`, `chat_composer_border` | `#1e1e1e`, `9%` white | `#ffffff`, `11%` black | Composer card |
| `chat_focus_ring` | `#828282` | `#848484` | Focus ring inside the transcript |
| `chat_unread` | `#78aff6` | `#094c9c` | "New" marker and unread divider |

Chat mixes: foreground 88% (`chat_foreground`), 98% (strong), faint 83% dark / 100% light, hint 67%
dark / 72% light, user surface 7%/4%, code surface 3.5%/2%, inline surface 6%/4%, composer 4%/0%,
selection 40%/30%, unread 70% toward foreground.

### Diff, search and syntax

| Token | Dark | Light |
| --- | --- | --- |
| `diff_added_background`, `diff_added_gutter`, `diff_added_emphasis` | `#81b88b` at 16%/30%/20% | `#587c0c` at 13%/26%/15% |
| `diff_removed_background`, `diff_removed_gutter`, `diff_removed_emphasis` | `#c74e39` at 18%/32%/20% | `#ad0707` at 11%/22%/15% |
| `search_match`, `search_match_active` | `#facc15`, `#fb923c` | `#facc15`, `#fb923c` |
| `code_keyword` | `#569cd6` | `#0000ff` |
| `code_string` | `#ce9178` | `#a31515` |
| `code_number` | `#b5cea8` | `#098658` |
| `code_comment` | `#6a9955` | `#008000` |
| `code_function` | `#dcdcaa` | `#795e26` |

Terminal defaults: `terminal_background` `#282c34` / `#ffffff`, `terminal_foreground` `#ffffff` /
`#2e3434` (replaced by the active terminal colour scheme at frame time).

### Focus ring and selection

- **Focus ring:** `3px` `ring` at 50% alpha on buttons, inputs, switches, radios, options and
  checkboxes; `1px` solid `ring` on tab pills; `2px` `muted_foreground` on resize separators. Rings
  paint only after keyboard focus (`focus-visible`); pointer focus hides the ring and keeps
  activation. The runtime reads the same palette as `crates/ui/src/theme.rs`.
- **Selection:** `chat_selection` for transcript text; `explorer_selected` for file rows; text field
  selection uses the accessible `chat_selection` token (the composer's inline selection constant is
  tracked for migration to that token). Ctrl/Cmd+A and drag selection reuse the same fill.

## Radii, borders and elevation

| Token | Value | Use |
| --- | --- | --- |
| `RADIUS_XS` | `4px` | Tiny chips, status segments, tab close |
| `RADIUS_SM` | `6px` | Small icon buttons, segment options, explorer rows |
| `RADIUS_MD` / `SHELL_CARD_RADIUS` | `8px` | Icon buttons, tabs, row cards, segmented group, menu rows |
| `RADIUS_LG` | `10px` | Dialogs, larger cards |
| `RADIUS_XL` / `COMPOSER_FIELD_RADIUS` | `14px` | Composer card |
| `RADIUS_2XL` | `18px` | Floating sheets |
| Popover radius | `12px` | Menus and popovers (fixed step between `lg` and `xl`) |
| Pills, switches, avatars | `height / 2` | Switch `10px`, `20px` track; dots `3px` on `6px` |

Borders are `1px` hairlines over the parent surface. Translucent border tokens are composited over
the box's own fill before painting (`view::theme::over`), because Lumen strokes borders over the
parent instead of over an element background. Text input borders: `1px` `input`; focused inputs use
the focus ring, not a colour swap.

Elevation tokens: floating shadow `0 10px 24px rgb(0 0 0 / 0.18)`, dialog shadow
`0 20px 60px rgb(0 0 0 / 0.28)` (dark `0 24px 72px rgb(0 0 0 / 0.55)`), menu shadow
`0 1px 2px rgb(0 0 0 / 0.04), 0 8px 24px rgb(0 0 0 / 0.08)` (dark `0 12px 32px rgb(0 0 0 / 0.45)`),
notice shadow `--notice-shadow`, and `shadow-xs` `0 1px 2px 0 rgb(0 0 0 / 0.05)`.

Shadows paint through `El::shadow(Shadow)` (`crates/ui/src/shadow.rs`): a stack of up to
`MAX_SHADOW_LAYERS` CSS-style layers (`offset_x`, `offset_y`, `blur`, `spread`, `color`, `inset`).
The token constructors are `Shadow::xs()`, `Shadow::floating()`, `Shadow::menu(dark)`,
`Shadow::dialog(dark)` and `Shadow::notice(dark)`. The layout pass emits each blurred layer as six
stacked translucent rounded rectangles (the SDF renderer has no blur stage for point shapes),
matching the reference's reach; inset layers paint as strips clipped to the box's rounded outline.
Scrims are `rgba(0,0,0,140)` for modals, `96` for sheets and `12` for click-away menus.

## Typography

| Token | Size | Line height | Weight | Use |
| --- | --- | --- | --- | --- |
| `FS_3XS` | `10px` | `14px` | medium | Keycaps, dense chips |
| `FS_MICRO` | `10px` (alias of `FS_3XS`) | `14px` (`LINE_H_MICRO`) | regular, semibold | Diff/menu chips, badges |
| `FS_TINY` | `11px` | `16px` | regular, semibold | Metadata, section counts |
| `FS_CAPTION` | `11.5px` | `17px` | regular | Notes beside labels |
| `FS_SMALL` | `12px` | `16px` (`LINE_H_SMALL`) | regular, medium | Small controls, segmented `sm`, chips |
| `FS_LABEL` | `12.5px` | `18px` | medium | Settings labels, detail text |
| `FS_BODY` | `13px` | `18px` (`LINE_H_BODY`) | regular, medium | Body text, rows, menus |
| `FS_MD` / `FS_LG` / `FS_XL` / `FS_2XL` | `14` / `16` / `18` / `22px` | per call site | medium, semibold | Dialog and page titles, large controls |
| `FS_HEADING` (views) | `15px` | `21px` | medium | Settings headings, working label |
| `FS_TITLE` (views) | `16px` / `18px` / `20px` | `22`–`28px` | semibold | Dialog and page titles |

Weights: `400` regular, `500` medium, `600` semibold. Mono text uses the UI mono stack with `12px`
code in chat blocks. Single-line labels are measured with `text_width` and sized with 1px slack;
wrapped prose uses line heights above rather than the default `1.35 × size` ratio.

Typography audit (round 26):

- Shared widgets use tokens only (`FS_3XS`, `FS_TINY`, `FS_SMALL`, `FS_CAPTION`, `FS_BODY`).
- View modules outside widgets contain **24** literal font sizes in **14** files: eight `10.0`, four
  `13.0`, three `14.0`, three `11.0`, two `18.0`, two `12.0`, one `15.0`, one `16.0` (plus title
  sizes 17/20/22/24 passed to label helpers). These are queued for replacement by `FS_*` tokens by
  the view owners; widgets introduced no new literals.
- Token usage outside widgets: `FS_SMALL` 79, `FS_TINY` 67, `FS_CAPTION` 40, `FS_LABEL` 25,
  `FS_BODY` 21, `FS_MICRO` 15.

## Spacing and layout scale

The spacing scale is a 4px step: `1=4`, `2=8`, `3=12`, `4=16`, `5=20`, `6=24`, with 2px and 6px
half-steps for dense chrome. Constants: `SP_0_5=2`, `SP_1=4`, `SP_1_5=6`, `SP_2=8`, `SP_2_5=10`,
`SP_3=12`, `SP_4=16`, `SP_6=24`; control heights `CONTROL_H_XS/SM/MD/LG/XL` = `20/24/28/32/36`;
`RADIUS_PILL=999` for fully rounded ends; `DISABLED_ALPHA=0.5` for disabled ink; `wash(base, alpha)`
for a translucent token colour; `readable_ink(fill, candidates)` picks the highest-contrast ink on a
state fill (never hard-code white or black on a status or danger fill). Shared measurements:

| Constant | Value |
| --- | --- |
| `APP_HEADER_H` / `TOP_BAR` | `36px` |
| `TAB_STRIP_H` | `36px` |
| `PILL_H` | `26px` |
| `STATUS_H` | `23px` |
| `RAIL_W` | app rail width |
| `CHAT_MAX_WIDTH` | `736px` (`46rem`) |
| `COMPOSER_H` | `120px` (96px card + 8px top, 16px bottom gutter) |
| Composer inner | 7px padding + 1px border, 32px control row, 8px gaps |
| Picker rows | 30px high, 2px gap, 49px chrome above the list |
| Section header | 36px (4px top padding + 32px row) |
| Meta toggle row | 25px |
| Tab strip | 88px min, 220px max, 6px gap, 26px actions |
| Segmented group | 3px effective padding (1px border + 2px), 2px group gap; options `24×20` `sm`, `px-3` `28px` `md` |
| Switch | `36×20` track, 3px inset (1px transparent border + 2px padding), `14×14` thumb |

## Shared widget states

| Control | Rest | Hover | Pressed | Disabled |
| --- | --- | --- | --- | --- |
| Ghost/icon button | transparent fill, muted ink | foreground-alpha wash (`ALPHA_HOVER=18`; accent fill for menu action buttons), `foreground` ink | runtime 20/255 tint over the pressable | caller supplies inert control and `AccessInfo::with_disabled(true)`; 50% dim |
| Small text button | muted ink | wash + `foreground` | runtime tint | same |
| Segmented option | `muted_foreground` | `foreground` | runtime tint | `muted_foreground` at 50% (views) |
| Segmented group | `background` at 50% fill, `border` outline, 8px radius | — | — | — |
| Switch | off: `muted_foreground` at 30%; on: `foreground`; thumb `background` | off track rises to `muted_foreground` at 35% | runtime 20/255 tint | 50% dim, not focusable |
| Menu row | transparent | `foreground` at 20/255 light, 36/255 dark | runtime tint | 40% dim (`context_menu` opacity) |
| Select/trigger | transparent, muted ink + 12px chevron | `foreground`-alpha wash (`ALPHA_NEUTRAL=16`) | runtime tint | 50% dim |
| Primary button | `primary` fill, `primary_foreground` ink | 90% primary (view-controlled) | runtime tint | neutral grey fill, `muted_foreground` ink |

Runtime hover tint is 8/255 white (dark) or black (light) over pressables without a widget-drawn
fill; pressed tint is 20/255 and stays while the pointer is held after leaving the target.

## Shared components

Build controls from `view/widgets`, not from raw rows.

| Need | Use |
| --- | --- |
| Text button | `controls::Button` (`busy`, `enabled`, `invalid`) |
| Icon button | `controls::icon_button` with `IconButtonSpec` (`busy`, `enabled`, `active`; `chip` paints a small glyph inside a 24px target) |
| Pressable row, card or tile | `press::Pressable` |
| Menu entry and separator | `menu::MenuItem`, `menu::menu_separator` |
| Key cap | `keys::key_cap` with a `KeyStyle` |
| Chip, text badge | `chip::Chip`, `badge_pill` |
| Failure, empty, loading | `feedback::error_box`, `empty_state`, `loading_row`, `loading_pane` |

Brand, status and other colours that are not theme tokens live in `view/brand.rs`. A tone that
differs between themes is a `ThemedColor`.

## Token ratchet

`view/tests/token_guard.rs` counts raw `Color::rgb(a)` literals, numeric `.radius(..)`,
`El::text(_, <n>)`, `El::icon(_, <n>)`, `fg_u8(<n>)`, `.button(` and duplicate kit function names
(`dialog_button*`, `keycap*`, `checkbox*`, `menu_row*`, `empty_state*`, `separator*`) in non-test
view code outside `view/widgets`, `theme.rs`, `brand.rs` and `shell/window_controls.rs`. The
per-file counts live in `view/tests/token_ratchet.txt` and may only fall. Migrate a call site to a
token or shared widget, then run `UPDATE_TOKEN_RATCHET=1 cargo test -p lumen token_guard` to lower
the baseline. A line with `// token-ignore: <reason>` is not counted. `scripts/ci/ui_guards.sh`
runs the guard with `TOKEN_RATCHET_STRICT=1`, which also fails a count that fell without the
baseline being lowered. Its static section runs `scripts/ci/token_guard.sh`, a shell twin of the
rise check that needs no cargo build.

## Scrollbars

- Slim lane: 12px lane, 3px transparent inset, 6px square thumb (`ScrollThumb::Sleek`), minimum
  thumb 28px, `muted_foreground` at 28% (71/255) at rest, 48% (122/255) on hover/container hover,
  `foreground` at 36% (92/255) while dragging.
- Rounded lane: 12px lane, 9px rounded thumb (4.5px radius) at 40% (102/255) for list panes that
  sit on cards.
- Dense tables: 16px lane with a 36px minimum thumb.
- Horizontal scroll containers use the runtime `ScrollbarStyle` defaults, matching the slim lane.

## Cursors

| Target | Cursor |
| --- | --- |
| Buttons, rows, switches, options, segmented buttons | pointer |
| Text inputs, search boxes, textareas | text |
| Pane separators and split handles (`resize.*`, role `separator`) | horizontal or vertical resize per axis |
| Canvas-marked annotation targets | crosshair |
| Anything else | default |

Disabled controls keep the default cursor.

## Icons

- 55 SVG assets under `assets/icons/` (Lucide 0.577.0, ISC) plus inline `brain`, unread marker and
  the two sidebar toggles.
- Grid: 24×24 viewBox, `fill="none"`, `stroke="currentColor"`, `stroke-width="2"`,
  `stroke-linecap="round"`, `stroke-linejoin="round"`. The 16px sidebar toggles use a `1.4px`
  stroke, matching the 2px weight of the 24px set when scaled.
- Sizes: `ICON_XS` 10, `ICON_SM` 12, `ICON_MD` 14, `ICON_LG` 16, `ICON_XL` 20. Current view usages
  cluster at 12 (29), 14 (22), 13 (15), 16 (8), 11 (5), 10 (4), 15 (3), 20 (3); 13/11/15 are
  off-scale literals owned by view files and are queued for normalisation.
- Widgets use 12px (select chevron, button glyph) and 14px (row action, meta toggle, menu check).
- Assets registered in the enum all exist; seven assets in the folder are reserved for source
  control and diff actions and are not yet exposed through `AppIcon` (`arrow-down-up`,
  `cloud-upload`, `columns-2`, `rows-2`, `trash`, `triangle-alert`, `undo-2`).

## Motion

The motion spec lives in `crates/ui/src/runtime/animate_spec.rs` and is exported as
`lumen_framework::{DURATION_*, Easing, Transition, transitions}`. App code reads the same
numbers from `theme_tokens::motion` (`FAST_MS`, `BASE_MS`, `MEDIUM_MS`, `SLOW_MS`).

| Duration | Value | Used for |
| --- | --- | --- |
| `DURATION_FAST` | 100 ms | quick feedback (the reference's one `duration-100`) |
| `DURATION_BASE` | 150 ms | hover and press tint, focus ring, scrollbar thumb, popover and tooltip enter and exit, fill fades |
| `DURATION_MEDIUM` | 200 ms | dialog enter and exit, chevron turn, accordion and collapsible, tab switch, smooth scroll to an anchor |
| `DURATION_SLOW` | 300 ms | sheet open, determinate progress changes |

| Easing | Curve | Used for |
| --- | --- | --- |
| `Linear` | none | spinner, shimmer |
| `Ease` | `cubic-bezier(0.25, 0.1, 0.25, 1)` | popover, tooltip and dialog enter and exit (the CSS keyword) |
| `EaseOut` | `cubic-bezier(0, 0, 0.2, 1)` | things entering |
| `EaseIn` | `cubic-bezier(0.4, 0, 1, 1)` | things leaving |
| `EaseInOut` | `cubic-bezier(0.4, 0, 0.2, 1)` | state changes in place (hover, press, focus, sheets) |
| `Emphasized` | `cubic-bezier(0.22, 1, 0.36, 1)` | toast stack, large surfaces |

`transitions::*` names one `Transition` (duration plus easing) per interaction, so a duration is
never picked ad hoc. `Transition::progress(elapsed, reduce_motion)` returns 1 at once under
reduced motion.

| Effect | Mechanism | Timing |
| --- | --- | --- |
| Hover tint (8 % alpha) and press tint (20 %) over pressables | runtime fade, retargets from the value on screen | 150 ms ease-in-out, both ways |
| Focus ring | runtime fade | 150 ms ease-in-out |
| View-driven hover, selected and pressed fills | `El::fade_fill()` (keyed element) eases old fill to new | 150 ms |
| Scrollbar thumb rest, hover and drag colours | runtime fade | 150 ms |
| Scrollbar auto-hide (macOS windows) | thumb fades out after 1.2 s without scroll, hover or drag; any activity wakes it | 150 ms |
| Skeleton rows | `El::pulse(phase)`: fill opacity 100 % to 50 % on a 2 s loop, patched into the retained scene | smooth loop, every frame |
| Working dot | `El::pulse_stepped(phase)`: the same triangle in six steps a second | wakes the host 6 times a second |
| Spinners (`widgets::loading_spinner`, `widgets::working_spinner`) | `El::spin()`: the icon quad turns once per second in 12 steps on one shared clock, so every spinner shows the same angle | wakes the host 12 times a second; reduced motion: hourglass / whole ring |
| Disclosure chevrons | `El::rotate_eased(angle)` (keyed): ChevronRight turns 90 degrees | 200 ms ease-in-out |
| Popovers, menus, tooltips | `El::enter(Enter)` fade + scale from 95 % + 8 px slide from the trigger side; exit fades and scales back | 150 ms ease, both ways |
| Dialogs and scrims | `El::enter(Enter)` panel fade + scale from 95 %; scrim and shadow fade | 200 ms ease, both ways |
| Toast cards | `El::enter(Enter)` fade + 24 px rise; sinks away | 400 ms emphasized in, 200 ms out |
| "Working…" label | `El::shimmer(highlight)`: a three-band highlight sweeps left to right | 2 s linear, every frame |
| Switch thumb | keyed absolute child with `motion::SWITCH` (critically damped spring, 16 px travel) | settles in about 150 ms |
| Determinate progress fill | `widgets::progress_fill` slides a full-width bar under a clipped track, `motion::PROGRESS` | settles in about 300 ms |
| Caret blink | 530 ms half-period, restarts solid on edit, focus and click | paint-only |
| Positional motion (`motion::SNAPPY` 700/46, `motion::GENTLE` 220/28) | spring | critically damped |

How the loops stay cheap:

- Every loop above patches the retained scene between rebuilds: the view and the layout do not
  run, and the render hash tells the host to skip a frame that changed nothing.
- `Runtime::animating()` is true only while something needs every frame (smooth loops, fades,
  enters). Stepped loops report `Runtime::next_step_in()` instead, and the window host sleeps
  until that moment (`window/schedule.rs`); with nothing moving the host schedules no wake-up at
  all (the idle poll aside).
- An occluded window schedules no step wake-ups.

Rules:

- A zero-length frame (`Runtime::frame(0.0)`, used by headless sessions and captures) lands every
  fade and enter at once, so settled scenes are deterministic. The first scene a runtime builds
  never animates its elements in.
- A retarget in flight continues from the value on screen; a dropped long frame finishes a fade.
- The first appearance of a keyed element never fades (`fade_fill`, `rotate_eased`).
- `El::enter` tracks an element by `Enter::id` (a hash of its key). A new id plays the enter; an id
  that disappears plays the exit on a copy of what was last painted (a ghost above the scene,
  never a hit target). The scale moves rects and clips; text and icons keep their size.
- Reduced motion (Settings, or the host setting under `System`): every fade lands at once,
  enters and exits show or remove at once, scrollbar auto-hide hides without easing, springs
  snap, the caret stays solid, loading pulses hold at full opacity, spinners stop (the loader
  becomes an hourglass, the working ring a whole ring) and the shimmer shows plain text.

Not animated, because the reference does not animate them either: sidebar and inspector
collapse and resize (the columns change width at once; only the hover and focus tints fade).

## High contrast

When the host reports High Contrast (`State::system_high_contrast`: macOS Increase Contrast,
GNOME `high-contrast`, Windows High Contrast), `theme_tokens::tokens()` returns a derived set
(`theme_tokens_contrast.rs`) for the active appearance and ignores custom theme files:

- text and surfaces are pure foreground on pure background (21:1);
- every border, divider and outline is the foreground colour (at least 7:1);
- secondary and hint text mixes 88 % foreground into the background (at least 7:1);
- hover and selection fills are a solid blue (dark `#003c78`, light `#b4d7ff`) with foreground
  text at 7:1 or better;
- the focus ring is `#ffd60a` on dark and `#0000cc` on light (at least 7:1 on the background);
- diff, success and destructive fills keep their hue.

Tests assert the ratios for both appearances.
